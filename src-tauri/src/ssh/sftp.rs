//! SFTP browser backend: one SFTP session per server on the pooled connection,
//! directory listing, mkdir/rename/delete, uploads and downloads with progress
//! and cancellation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ts_rs::TS;

use super::connection::Connection;
use crate::error::{AppError, AppResult};

const CHUNK: usize = 64 * 1024;
const MAX_DELETE_ENTRIES: usize = 10_000;
const MAX_DOWNLOAD_ENTRIES: usize = 10_000;
const MAX_DOWNLOAD_DEPTH: usize = 64;

#[derive(Debug, Clone, Serialize, TS, PartialEq)]
#[ts(export)]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: f64,
    #[ts(type = "number | null")]
    pub mtime: Option<i64>,
    /// `drwxr-xr-x` style
    pub permissions: String,
    pub owner: String,
    pub group: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum TransferEvent {
    Progress { bytes: f64, total: f64 },
    Done { bytes: f64 },
    Error { message: String },
    Cancelled,
}

/// `ls -l` style mode string from POSIX mode bits.
pub fn mode_string(mode: u32) -> String {
    let kind = match mode & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        0o020000 => 'c',
        0o060000 => 'b',
        0o010000 => 'p',
        0o140000 => 's',
        _ => '-',
    };
    let mut s = String::with_capacity(10);
    s.push(kind);
    for shift in [6u32, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

/// Join a remote directory and a name with `/`.
pub fn join_remote(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Reject names that would escape the target directory.
pub fn validate_name(name: &str) -> AppResult<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\0')
        || name.len() > 255
    {
        return Err(AppError::InvalidInput(format!(
            "Invalid file name: {name:?}"
        )));
    }
    Ok(())
}

/// Local file name for a download, made unique (`name (1).ext`) if it exists.
pub fn unique_local_path(dir: &Path, name: &str) -> AppResult<PathBuf> {
    validate_name(name)?;
    let candidate = dir.join(name);
    if !candidate.exists() {
        return Ok(candidate);
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 1..1000 {
        let p = dir.join(format!("{stem} ({i}){ext}"));
        if !p.exists() {
            return Ok(p);
        }
    }
    Err(AppError::InvalidInput(
        "Could not find a free file name.".into(),
    ))
}

fn entry(dir: &str, name: String, attrs: &FileAttributes) -> SftpEntry {
    let ft = attrs.file_type();
    SftpEntry {
        path: join_remote(dir, &name),
        name,
        is_dir: ft.is_dir(),
        is_symlink: ft.is_symlink(),
        size: attrs.size.unwrap_or(0) as f64,
        mtime: attrs.mtime.map(i64::from),
        permissions: attrs.permissions.map(mode_string).unwrap_or_default(),
        owner: attrs
            .user
            .clone()
            .or_else(|| attrs.uid.map(|u| u.to_string()))
            .unwrap_or_default(),
        group: attrs
            .group
            .clone()
            .or_else(|| attrs.gid.map(|g| g.to_string()))
            .unwrap_or_default(),
    }
}

#[derive(Default)]
pub struct SftpManager {
    sessions: tokio::sync::Mutex<HashMap<String, Arc<SftpSession>>>,
    transfers: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl SftpManager {
    /// SFTP session for a server; reopened if the underlying connection changed.
    pub async fn session(&self, server_id: &str, conn: &Connection) -> AppResult<Arc<SftpSession>> {
        let mut map = self.sessions.lock().await;
        if let Some(s) = map.get(server_id) {
            // cheap liveness probe
            if tokio::time::timeout(Duration::from_secs(5), s.canonicalize("."))
                .await
                .is_ok_and(|r| r.is_ok())
            {
                return Ok(s.clone());
            }
            map.remove(server_id);
        }
        let channel = conn.open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        let session = Arc::new(SftpSession::new(channel.into_stream()).await?);
        map.insert(server_id.to_string(), session.clone());
        Ok(session)
    }

    pub async fn drop_session(&self, server_id: &str) {
        if let Some(s) = self.sessions.lock().await.remove(server_id) {
            let _ = s.close().await;
        }
    }

    pub fn register_transfer(&self) -> (String, Arc<AtomicBool>) {
        let id = uuid::Uuid::new_v4().to_string();
        let flag = Arc::new(AtomicBool::new(false));
        self.transfers.lock().insert(id.clone(), flag.clone());
        (id, flag)
    }

    pub fn finish_transfer(&self, id: &str) {
        self.transfers.lock().remove(id);
    }

    pub fn cancel(&self, id: &str) -> bool {
        match self.transfers.lock().get(id) {
            Some(f) => {
                f.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }
}

pub async fn home(s: &SftpSession) -> AppResult<String> {
    Ok(s.canonicalize(".").await?)
}

pub async fn list(s: &SftpSession, dir: &str) -> AppResult<(String, Vec<SftpEntry>)> {
    let dir = s.canonicalize(dir).await?;
    let mut out: Vec<SftpEntry> = s
        .read_dir(dir.as_str())
        .await?
        .map(|e| entry(&dir, e.file_name(), &e.metadata()))
        .filter(|e| e.name != "." && e.name != "..")
        .collect();
    // resolve symlinked directories so they can be browsed
    for e in out.iter_mut().filter(|e| e.is_symlink) {
        if let Ok(m) = s.metadata(e.path.as_str()).await {
            e.is_dir = m.file_type().is_dir();
        }
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    Ok((dir, out))
}

pub async fn exists(s: &SftpSession, path: &str) -> AppResult<bool> {
    Ok(s.try_exists(path).await?)
}

pub async fn mkdir(s: &SftpSession, dir: &str, name: &str) -> AppResult<String> {
    validate_name(name)?;
    let p = join_remote(dir, name);
    s.create_dir(p.as_str()).await?;
    Ok(p)
}

pub async fn rename(s: &SftpSession, from: &str, new_name: &str) -> AppResult<String> {
    validate_name(new_name)?;
    let parent = from.rsplit_once('/').map(|(p, _)| p).unwrap_or(".");
    let parent = if parent.is_empty() { "/" } else { parent };
    let to = join_remote(parent, new_name);
    if s.try_exists(to.as_str()).await? {
        return Err(AppError::InvalidInput(format!(
            "'{new_name}' already exists."
        )));
    }
    s.rename(from, to.as_str()).await?;
    Ok(to)
}

/// Delete a file, symlink or directory (recursively). Returns the number of removed entries.
pub async fn delete(s: &SftpSession, path: &str) -> AppResult<usize> {
    if path == "/" || path.is_empty() {
        return Err(AppError::InvalidInput("Refusing to delete '/'.".into()));
    }
    let meta = s.symlink_metadata(path).await?;
    if !meta.file_type().is_dir() {
        s.remove_file(path).await?;
        return Ok(1);
    }
    // iterative post-order traversal
    let mut stack = vec![(path.to_string(), false)];
    let mut removed = 0usize;
    while let Some((p, visited)) = stack.pop() {
        if visited {
            s.remove_dir(p.as_str()).await?;
            removed += 1;
            continue;
        }
        stack.push((p.clone(), true));
        for e in s.read_dir(p.as_str()).await? {
            let name = e.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let child = join_remote(&p, &name);
            if e.file_type().is_dir() {
                stack.push((child, false));
            } else {
                s.remove_file(child.as_str()).await?;
                removed += 1;
            }
            if removed + stack.len() > MAX_DELETE_ENTRIES {
                return Err(AppError::InvalidInput(
                    "Directory is too large to delete from ServerHub.".into(),
                ));
            }
        }
    }
    Ok(removed)
}

fn progress_due(last: &mut Instant) -> bool {
    if last.elapsed() >= Duration::from_millis(150) {
        *last = Instant::now();
        true
    } else {
        false
    }
}

/// Stage bytes alongside the destination; only replace the destination once
/// the upload completes. A cancellation or write failure never touches it.
pub async fn upload(
    s: &SftpSession,
    local: &Path,
    remote_path: &str,
    overwrite: bool,
    cancel: &AtomicBool,
    progress: &(dyn Fn(TransferEvent) + Sync),
) -> AppResult<u64> {
    let mut src = tokio::fs::File::open(local).await?;
    let total = src.metadata().await?.len();
    let staging = format!("{remote_path}.serverhub-{}.part", uuid::Uuid::new_v4());
    let mut dst = s
        .open_with_flags(
            staging.as_str(),
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
        )
        .await?;
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    let mut last = Instant::now();
    let result: AppResult<()> = async {
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(AppError::Cancelled);
            }
            let n = src.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])
                .await
                .map_err(|e| AppError::Sftp(e.to_string()))?;
            done += n as u64;
            if progress_due(&mut last) {
                progress(TransferEvent::Progress {
                    bytes: done as f64,
                    total: total as f64,
                });
            }
        }
        dst.shutdown()
            .await
            .map_err(|e| AppError::Sftp(e.to_string()))?;
        if cancel.load(Ordering::SeqCst) {
            return Err(AppError::Cancelled);
        }
        if s.try_exists(remote_path).await? {
            if !overwrite {
                return Err(AppError::FileExists(remote_path.into()));
            }
            let backup = format!("{remote_path}.serverhub-{}.backup", uuid::Uuid::new_v4());
            s.rename(remote_path, backup.as_str()).await?;
            if let Err(e) = s.rename(staging.as_str(), remote_path).await {
                if let Err(restore_error) = s.rename(backup.as_str(), remote_path).await {
                    tracing::error!("SFTP restore after failed overwrite failed: {restore_error}");
                }
                return Err(e.into());
            }
            if let Err(e) = s.remove_file(backup.as_str()).await {
                tracing::warn!("SFTP backup cleanup failed: {e}");
            }
        } else {
            s.rename(staging.as_str(), remote_path).await?;
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = s.remove_file(staging.as_str()).await;
    }
    result?;
    Ok(done)
}

struct DownloadEntry {
    remote: String,
    relative: PathBuf,
    directory: bool,
}

pub async fn download(
    s: &SftpSession,
    remote_path: &str,
    local: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(TransferEvent) + Sync),
) -> AppResult<u64> {
    if cancel.load(Ordering::SeqCst) {
        return Err(AppError::Cancelled);
    }
    let metadata = s.symlink_metadata(remote_path).await?;
    if metadata.file_type().is_dir() {
        return download_directory(s, remote_path, local, cancel, progress).await;
    }
    if metadata.file_type().is_symlink() && s.metadata(remote_path).await?.file_type().is_dir() {
        return Err(AppError::InvalidInput(
            "Symbolic-link directories cannot be downloaded recursively.".into(),
        ));
    }
    download_file(s, remote_path, local, cancel, progress).await
}

async fn download_directory(
    s: &SftpSession,
    remote: &str,
    local: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(TransferEvent) + Sync),
) -> AppResult<u64> {
    let mut pending = vec![(remote.to_string(), PathBuf::new(), 0usize)];
    let mut entries = Vec::new();
    let mut total = 0u64;
    while let Some((parent, relative, depth)) = pending.pop() {
        if cancel.load(Ordering::SeqCst) {
            return Err(AppError::Cancelled);
        }
        for entry in s.read_dir(parent.as_str()).await? {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            validate_name(&name)?;
            let metadata = entry.metadata();
            let kind = metadata.file_type();
            if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                return Err(AppError::InvalidInput(
                    "Folder downloads do not follow symbolic links or special files.".into(),
                ));
            }
            if entries.len() >= MAX_DOWNLOAD_ENTRIES || depth >= MAX_DOWNLOAD_DEPTH {
                return Err(AppError::InvalidInput(
                    "The folder exceeds the download limit (10,000 entries or 64 levels).".into(),
                ));
            }
            let child = DownloadEntry {
                remote: join_remote(&parent, &name),
                relative: relative.join(name),
                directory: kind.is_dir(),
            };
            if child.directory {
                pending.push((child.remote.clone(), child.relative.clone(), depth + 1));
            } else {
                total = total
                    .checked_add(metadata.size.unwrap_or(0))
                    .ok_or_else(|| {
                        AppError::InvalidInput("The download size is too large.".into())
                    })?;
            }
            entries.push(child);
        }
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(AppError::Cancelled);
    }
    tokio::fs::create_dir(local).await?;
    let result = async {
        let mut bytes = 0u64;
        for entry in entries {
            if cancel.load(Ordering::SeqCst) {
                return Err(AppError::Cancelled);
            }
            let destination = local.join(&entry.relative);
            if entry.directory {
                tokio::fs::create_dir(&destination).await?;
            } else {
                let file_progress = |event| {
                    if let TransferEvent::Progress { bytes: current, .. } = event {
                        progress(TransferEvent::Progress {
                            bytes: bytes as f64 + current,
                            total: total as f64,
                        });
                    }
                };
                bytes +=
                    download_file(s, &entry.remote, &destination, cancel, &file_progress).await?;
                progress(TransferEvent::Progress {
                    bytes: bytes as f64,
                    total: total as f64,
                });
            }
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(AppError::Cancelled);
        }
        Ok(bytes)
    }
    .await;
    if result.is_err()
        && let Err(error) = tokio::fs::remove_dir_all(local).await
    {
        tracing::warn!("Could not clean up cancelled folder download: {error}");
    }
    result
}

async fn download_file(
    s: &SftpSession,
    remote_path: &str,
    local: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(TransferEvent) + Sync),
) -> AppResult<u64> {
    let total = s.metadata(remote_path).await?.size.unwrap_or(0);
    let mut src = s.open(remote_path).await?;
    let file_name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = local.with_file_name(format!(
        "{file_name}.serverhub-{}.part",
        uuid::Uuid::new_v4()
    ));
    let mut dst = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .await?;
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    let mut last = Instant::now();
    let res: AppResult<()> = async {
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(AppError::Cancelled);
            }
            let n = src
                .read(&mut buf)
                .await
                .map_err(|e| AppError::Sftp(e.to_string()))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).await?;
            done += n as u64;
            if progress_due(&mut last) {
                progress(TransferEvent::Progress {
                    bytes: done as f64,
                    total: total as f64,
                });
            }
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(AppError::Cancelled);
        }
        dst.flush().await?;
        Ok(())
    }
    .await;
    drop(dst);
    match res {
        Ok(()) => {
            // A hard link fails if the destination appeared during the transfer;
            // unlike rename it can never overwrite an unrelated local file.
            let installed = tokio::fs::hard_link(&tmp, local).await;
            let _ = tokio::fs::remove_file(&tmp).await;
            installed?;
            Ok(done)
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(mode_string(0o040755), "drwxr-xr-x");
        assert_eq!(mode_string(0o100644), "-rw-r--r--");
        assert_eq!(mode_string(0o120777), "lrwxrwxrwx");
        assert_eq!(mode_string(0o100600), "-rw-------");
    }

    #[test]
    fn names_and_paths() {
        assert!(validate_name("ok.txt").is_ok());
        for bad in ["", ".", "..", "a/b", "x\0"] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(join_remote("/home/jo", "a"), "/home/jo/a");
        assert_eq!(join_remote("/", "a"), "/a");
    }

    #[test]
    fn unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let p = unique_local_path(dir.path(), "a.txt").unwrap();
        assert_eq!(p.file_name().unwrap(), "a.txt");
        std::fs::write(&p, "x").unwrap();
        let p2 = unique_local_path(dir.path(), "a.txt").unwrap();
        assert_eq!(p2.file_name().unwrap(), "a (1).txt");
        std::fs::write(dir.path().join("noext"), "x").unwrap();
        assert_eq!(
            unique_local_path(dir.path(), "noext")
                .unwrap()
                .file_name()
                .unwrap(),
            "noext (1)"
        );
        assert!(unique_local_path(dir.path(), "../evil").is_err());
    }
}
