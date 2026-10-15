//! Watches `~/.ssh/config` and keeps linked servers in sync.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tauri::{AppHandle, Manager};

use super::ssh_config;
use crate::state::{AppState, emit_config};

/// Apply ssh config changes to all linked servers. Returns true if the config changed.
pub fn sync_linked_servers(state: &AppState, path: &std::path::Path) -> bool {
    let entries = ssh_config::read_hosts(path);
    let current = state.config();
    let needs = current.servers.iter().any(|s| {
        let mut c = s.clone();
        ssh_config::sync_linked(&mut c, &entries)
    });
    if !needs {
        return false;
    }
    match state.update_config(|c| {
        for s in c.servers.iter_mut() {
            ssh_config::sync_linked(s, &entries);
        }
        Ok(())
    }) {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!("could not apply ~/.ssh/config changes: {e}");
            false
        }
    }
}

pub fn spawn(app: AppHandle) {
    let Some(path) = ssh_config::default_path() else {
        return;
    };
    let Some(dir) = path.parent().map(PathBuf::from) else {
        return;
    };
    std::thread::Builder::new()
        .name("ssh-config-watcher".into())
        .spawn(move || {
            let (tx, rx) = mpsc::channel();
            let mut watcher = match notify::recommended_watcher(tx) {
                Ok(w) => w,
                Err(e) => {
                    tracing::warn!("ssh config watcher unavailable: {e}");
                    return;
                }
            };
            if !dir.exists() || watcher.watch(&dir, RecursiveMode::NonRecursive).is_err() {
                tracing::info!("~/.ssh not present – ssh config watcher disabled");
                return;
            }
            let initial_sync = |app: &AppHandle| {
                if let Some(state) = app.try_state::<AppState>()
                    && sync_linked_servers(&state, &path)
                {
                    emit_config(app);
                }
            };
            initial_sync(&app);
            while let Ok(event) = rx.recv() {
                let relevant = |e: &notify::Result<notify::Event>| {
                    e.as_ref()
                        .map(|ev| ev.paths.iter().any(|p| p.file_name() == path.file_name()))
                        .unwrap_or(false)
                };
                if !relevant(&event) {
                    continue;
                }
                // debounce bursts of editor writes
                std::thread::sleep(Duration::from_millis(500));
                while rx.try_recv().is_ok() {}
                tracing::info!("~/.ssh/config changed – syncing linked servers");
                initial_sync(&app);
            }
        })
        .ok();
}
