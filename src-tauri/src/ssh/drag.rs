use crate::error::{AppError, AppResult};

fn file_name(remote_path: &str) -> AppResult<&str> {
    if !remote_path.starts_with('/') || remote_path.contains('\0') {
        return Err(AppError::InvalidInput("Invalid remote file path.".into()));
    }
    let name = remote_path.rsplit('/').next().unwrap_or("");
    super::sftp::validate_name(name)?;
    Ok(name)
}

pub async fn start(
    window: tauri::WebviewWindow,
    server_id: String,
    remote_path: String,
    is_directory: bool,
    on_event: tauri::ipc::Channel<super::sftp::TransferEvent>,
) -> AppResult<String> {
    let name = file_name(&remote_path)?.to_string();
    #[cfg(target_os = "macos")]
    {
        macos::start(window, server_id, remote_path, name, is_directory, on_event).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, server_id, remote_path, name, is_directory, on_event);
        Err(AppError::Platform(
            "Dragging remote files to Finder requires macOS.".into(),
        ))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use tauri::Manager;

    use super::*;
    use crate::error::UserError;
    use crate::ssh::sftp::{self, TransferEvent};
    use crate::state::AppState;
    use crate::storage::audit::AuditAction;

    unsafe extern "C" {
        fn serverhub_begin_file_drag(
            window: *mut c_void,
            name: *const c_char,
            directory: i32,
            context: *mut c_void,
            write: extern "C" fn(*mut c_void, *const c_char, *mut c_void),
            release: extern "C" fn(*mut c_void),
            cancel: extern "C" fn(*mut c_void),
        ) -> i32;
        fn serverhub_complete_file_promise(completion: *mut c_void, message: *const c_char);
    }

    struct Promise {
        app: tauri::AppHandle,
        server_id: String,
        remote_path: String,
        directory: bool,
        transfer_id: String,
        cancel: Arc<AtomicBool>,
        started: AtomicBool,
        finished: AtomicBool,
        on_event: tauri::ipc::Channel<TransferEvent>,
    }

    impl Promise {
        fn finish(&self, event: TransferEvent) {
            if !self.finished.swap(true, Ordering::SeqCst) {
                self.app
                    .state::<AppState>()
                    .sftp
                    .finish_transfer(&self.transfer_id);
                let _ = self.on_event.send(event);
            }
        }
    }

    impl Drop for Promise {
        fn drop(&mut self) {
            self.finish(TransferEvent::Cancelled);
        }
    }

    struct Completion(usize);

    impl Completion {
        fn finish(self, result: &AppResult<u64>) {
            let error = result.as_ref().err().map(|error| {
                CString::new(UserError::from(error).message.replace('\0', " ")).unwrap()
            });
            unsafe {
                serverhub_complete_file_promise(
                    self.0 as *mut c_void,
                    error
                        .as_ref()
                        .map_or(std::ptr::null(), |text| text.as_ptr()),
                );
            }
        }
    }

    extern "C" fn release(context: *mut c_void) {
        unsafe { drop(Arc::from_raw(context.cast::<Promise>())) };
    }

    extern "C" fn cancel_drag(context: *mut c_void) {
        let promise = unsafe { &*context.cast::<Promise>() };
        promise.cancel.store(true, Ordering::SeqCst);
        if !promise.started.load(Ordering::SeqCst) {
            promise.finish(TransferEvent::Cancelled);
        }
    }

    extern "C" fn write(context: *mut c_void, destination: *const c_char, completion: *mut c_void) {
        let promise = unsafe {
            Arc::increment_strong_count(context.cast::<Promise>());
            Arc::from_raw(context.cast::<Promise>())
        };
        let completion = Completion(completion as usize);
        if promise.started.swap(true, Ordering::SeqCst) {
            completion.finish(&Err(AppError::InvalidInput(
                "Transfer already started.".into(),
            )));
            return;
        }
        let local = unsafe {
            PathBuf::from(std::ffi::OsStr::from_bytes(
                CStr::from_ptr(destination).to_bytes(),
            ))
        };
        tauri::async_runtime::spawn(async move {
            let state = promise.app.state::<AppState>();
            let progress = |event| {
                let _ = promise.on_event.send(event);
            };
            let result = async {
                if promise.cancel.load(Ordering::SeqCst) {
                    return Err(AppError::Cancelled);
                }
                if !local.is_absolute() || !local.parent().is_some_and(|dir| dir.is_dir()) {
                    return Err(AppError::InvalidInput("Invalid Finder destination.".into()));
                }
                let conn = state.connect(&promise.server_id, false).await?;
                let session = state.sftp.session(&promise.server_id, &conn).await?;
                let kind = session
                    .metadata(promise.remote_path.as_str())
                    .await?
                    .file_type();
                if (promise.directory && !kind.is_dir()) || (!promise.directory && !kind.is_file())
                {
                    return Err(AppError::InvalidInput(
                        "The remote entry changed type. Refresh the listing and drag it again."
                            .into(),
                    ));
                }
                sftp::download(
                    &session,
                    &promise.remote_path,
                    &local,
                    &promise.cancel,
                    &progress,
                )
                .await
            }
            .await;
            let (status, event) = match &result {
                Ok(bytes) => (
                    "ok".into(),
                    TransferEvent::Done {
                        bytes: *bytes as f64,
                    },
                ),
                Err(AppError::Cancelled) => ("cancelled".into(), TransferEvent::Cancelled),
                Err(error) => (
                    format!("error: {error}"),
                    TransferEvent::Error {
                        message: UserError::from(error).message,
                    },
                ),
            };
            state.db.audit(
                Some(&promise.server_id),
                AuditAction::SftpDownload,
                Some(&format!(
                    "{} -> {} (Finder)",
                    promise.remote_path,
                    local.display()
                )),
                &status,
                None,
            );
            promise.finish(event);
            completion.finish(&result);
        });
    }

    pub(super) async fn start(
        window: tauri::WebviewWindow,
        server_id: String,
        remote_path: String,
        name: String,
        is_directory: bool,
        on_event: tauri::ipc::Channel<TransferEvent>,
    ) -> AppResult<String> {
        let app = window.app_handle().clone();
        let state = app.state::<AppState>();
        state.server(&server_id)?;
        let name =
            CString::new(name).map_err(|_| AppError::InvalidInput("Invalid file name.".into()))?;
        let (transfer_id, cancel) = state.sftp.register_transfer();
        let promise = Arc::new(Promise {
            app: app.clone(),
            server_id,
            remote_path,
            directory: is_directory,
            transfer_id: transfer_id.clone(),
            cancel,
            started: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            on_event,
        });
        let (sender, receiver) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let result = window.ns_window().map_err(|error| AppError::Platform(error.to_string()))
                .and_then(|native_window| {
                    let context = Arc::into_raw(promise) as *mut c_void;
                    let started = unsafe {
                        serverhub_begin_file_drag(native_window, name.as_ptr(), i32::from(is_directory), context, write, release, cancel_drag)
                    };
                    if started == 0 {
                        Err(AppError::Platform("The drag ended before Finder could receive it. Please drag the file again.".into()))
                    } else {
                        Ok(())
                    }
                });
            let _ = sender.send(result);
        }).map_err(|error| AppError::Platform(error.to_string()))?;
        receiver.await.map_err(|_| AppError::Cancelled)??;
        Ok(transfer_id)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[derive(Default)]
        struct Probe {
            released: AtomicBool,
            requested_download: AtomicBool,
            cancelled: AtomicBool,
        }

        extern "C" fn release_probe(context: *mut c_void) {
            let probe = unsafe { Arc::from_raw(context.cast::<Probe>()) };
            probe.released.store(true, Ordering::SeqCst);
        }

        extern "C" fn write_probe(context: *mut c_void, _path: *const c_char, _done: *mut c_void) {
            let probe = unsafe { &*context.cast::<Probe>() };
            probe.requested_download.store(true, Ordering::SeqCst);
        }

        extern "C" fn cancel_probe(context: *mut c_void) {
            let probe = unsafe { &*context.cast::<Probe>() };
            probe.cancelled.store(true, Ordering::SeqCst);
        }

        #[test]
        fn finder_can_request_a_file_after_the_accepted_drag_ends() {
            unsafe extern "C" {
                fn serverhub_test_accepted_drag_retains_source(
                    accepted: i32,
                    context: *mut c_void,
                    write: extern "C" fn(*mut c_void, *const c_char, *mut c_void),
                    release: extern "C" fn(*mut c_void),
                    cancel: extern "C" fn(*mut c_void),
                ) -> i32;
            }
            let probe = Arc::new(Probe::default());
            let context = Arc::into_raw(probe.clone()) as *mut c_void;
            let retained = unsafe {
                serverhub_test_accepted_drag_retains_source(
                    1,
                    context,
                    write_probe,
                    release_probe,
                    cancel_probe,
                )
            };
            assert_eq!(
                retained, 1,
                "a successful drop must retain its provider until Finder requests the file"
            );
            assert!(!probe.requested_download.load(Ordering::SeqCst));
            assert!(!probe.cancelled.load(Ordering::SeqCst));
            assert!(probe.released.load(Ordering::SeqCst));

            let cancelled = Arc::new(Probe::default());
            let context = Arc::into_raw(cancelled.clone()) as *mut c_void;
            let retained = unsafe {
                serverhub_test_accepted_drag_retains_source(
                    0,
                    context,
                    write_probe,
                    release_probe,
                    cancel_probe,
                )
            };
            assert_eq!(retained, 0);
            assert!(cancelled.cancelled.load(Ordering::SeqCst));
            assert!(cancelled.released.load(Ordering::SeqCst));
            assert!(!cancelled.requested_download.load(Ordering::SeqCst));
        }

        #[test]
        fn failed_native_drag_releases_context_without_downloading() {
            let probe = Arc::new(Probe::default());
            let context = Arc::into_raw(probe.clone()) as *mut c_void;
            let name = CString::new("report.txt").unwrap();
            let started = unsafe {
                serverhub_begin_file_drag(
                    std::ptr::null_mut(),
                    name.as_ptr(),
                    0,
                    context,
                    write_probe,
                    release_probe,
                    cancel_probe,
                )
            };
            assert_eq!(started, 0);
            assert!(probe.released.load(Ordering::SeqCst));
            assert!(!probe.requested_download.load(Ordering::SeqCst));
            assert_eq!(Arc::strong_count(&probe), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promise_names_reject_invalid_paths() {
        assert_eq!(file_name("/home/test/report.txt").unwrap(), "report.txt");
        for path in [
            "",
            "/",
            "relative.txt",
            "/home/test/..",
            "/bad\0/path.txt",
            "/dir/",
        ] {
            assert!(file_name(path).is_err(), "{path:?}");
        }
    }
}
