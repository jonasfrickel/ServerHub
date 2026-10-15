//! Interactive PTY sessions (integrated terminal). Each session is a channel
//! on the server's pooled connection; output is streamed to the frontend via a
//! Tauri IPC channel (base64-encoded bytes).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use base64::Engine;
use parking_lot::Mutex;
use russh::ChannelMsg;
use serde::Serialize;
use tokio::sync::mpsc;
use ts_rs::TS;

use super::connection::Connection;
use crate::error::{AppError, AppResult};

pub const TERM: &str = "xterm-256color";

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum TerminalEvent {
    /// Base64-encoded output bytes.
    Data { data: String },
    /// Remote shell exited / channel closed.
    Exit { code: Option<u32> },
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct TerminalInfo {
    pub session_id: String,
    pub server_id: String,
    /// Per-server session number for the tab title.
    pub number: u32,
    pub target: String,
}

enum Input {
    Data(Vec<u8>),
    Resize(u32, u32),
    Close,
}

struct Session {
    server_id: String,
    tx: mpsc::UnboundedSender<Input>,
}

#[derive(Default)]
pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Session>>,
    counters: Mutex<HashMap<String, Arc<AtomicU32>>>,
}

/// Exit callback: (server_id, session label, exit code).
pub type OnExit = Box<dyn FnOnce(Option<u32>) + Send>;

impl TerminalManager {
    /// Open a PTY + shell. `emit` receives output/exit events.
    pub async fn open<E>(
        self: &Arc<Self>,
        server_id: &str,
        conn: Arc<Connection>,
        cols: u32,
        rows: u32,
        emit: E,
        on_exit: OnExit,
    ) -> AppResult<TerminalInfo>
    where
        E: Fn(TerminalEvent) + Send + 'static,
    {
        let mut channel = conn.open_session().await?;
        channel
            .request_pty(true, TERM, cols.max(1), rows.max(1), 0, 0, &[])
            .await?;
        channel.request_shell(true).await?;

        let number = self
            .counters
            .lock()
            .entry(server_id.to_string())
            .or_default()
            .fetch_add(1, Ordering::SeqCst)
            + 1;
        let session_id = uuid::Uuid::new_v4().to_string();
        let (tx, mut rx) = mpsc::unbounded_channel::<Input>();
        self.sessions.lock().insert(
            session_id.clone(),
            Session {
                server_id: server_id.to_string(),
                tx,
            },
        );

        let mgr = self.clone();
        let sid = session_id.clone();
        tauri::async_runtime::spawn(async move {
            let b64 = base64::engine::general_purpose::STANDARD;
            let mut code = None;
            loop {
                tokio::select! {
                    input = rx.recv() => match input {
                        Some(Input::Data(d)) => {
                            if channel.data(&d[..]).await.is_err() { break; }
                        }
                        Some(Input::Resize(c, r)) => {
                            let _ = channel.window_change(c.max(1), r.max(1), 0, 0).await;
                        }
                        Some(Input::Close) | None => {
                            let _ = channel.eof().await;
                            let _ = channel.close().await;
                            break;
                        }
                    },
                    msg = channel.wait() => match msg {
                        Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                            emit(TerminalEvent::Data { data: b64.encode(&data[..]) });
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                        Some(ChannelMsg::Eof) => {}
                        Some(ChannelMsg::Close) | None => break,
                        _ => {}
                    },
                }
            }
            mgr.sessions.lock().remove(&sid);
            emit(TerminalEvent::Exit { code });
            on_exit(code);
        });

        Ok(TerminalInfo {
            session_id,
            server_id: server_id.to_string(),
            number,
            target: format!(
                "{}@{}:{}",
                conn.target.user, conn.target.host, conn.target.port
            ),
        })
    }

    fn send(&self, session_id: &str, input: Input) -> AppResult<()> {
        let sessions = self.sessions.lock();
        let s = sessions
            .get(session_id)
            .ok_or_else(|| AppError::NotFound("terminal session".into()))?;
        s.tx.send(input)
            .map_err(|_| AppError::Ssh("terminal session closed".into()))
    }

    pub fn write(&self, session_id: &str, data: &[u8]) -> AppResult<()> {
        self.send(session_id, Input::Data(data.to_vec()))
    }

    pub fn resize(&self, session_id: &str, cols: u32, rows: u32) -> AppResult<()> {
        self.send(session_id, Input::Resize(cols, rows))
    }

    pub fn close(&self, session_id: &str) -> AppResult<()> {
        self.send(session_id, Input::Close)
    }

    pub fn server_of(&self, session_id: &str) -> Option<String> {
        self.sessions
            .lock()
            .get(session_id)
            .map(|s| s.server_id.clone())
    }

    pub fn count(&self) -> usize {
        self.sessions.lock().len()
    }
}
