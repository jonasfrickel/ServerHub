//! Integration tests against the local test sshd container.
//!
//! Start the container with `scripts/test-sshd.sh up`, then run
//! `cargo test --test integration_ssh -- --ignored --test-threads=1`
//! (or simply `scripts/test-sshd.sh test`). Tests skip if `.test-sshd/env` is missing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serverhub_lib::error::AppError;
use serverhub_lib::secrets::SecretString;
use serverhub_lib::ssh::auth::{AgentAuth, AuthMethod, KeyAuth, PasswordAuth, load_private_key};
use serverhub_lib::ssh::connection::{Connection, Target};
use serverhub_lib::ssh::host_keys::HostKeyStore;
use serverhub_lib::ssh::pool::Pool;

struct Env {
    host: String,
    port: u16,
    password: String,
    passphrase: String,
    key_dir: PathBuf,
}

fn env() -> Option<Env> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.test-sshd/env");
    let text = std::fs::read_to_string(path).ok()?;
    let map: HashMap<String, String> = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Some(Env {
        host: map.get("TEST_SSHD_HOST")?.clone(),
        port: map.get("TEST_SSHD_PORT")?.parse().ok()?,
        password: map.get("TEST_PASSWORD")?.clone(),
        passphrase: map.get("TEST_PASSPHRASE")?.clone(),
        key_dir: PathBuf::from(map.get("TEST_KEY_DIR")?),
    })
}

macro_rules! require_env {
    () => {
        match env() {
            Some(e) => e,
            None => {
                eprintln!("skipping: .test-sshd/env not found (run scripts/test-sshd.sh up)");
                return;
            }
        }
    };
}

fn target(e: &Env, user: &str) -> Target {
    Target {
        host: e.host.clone(),
        port: e.port,
        user: user.into(),
    }
}

/// A host key store that already trusts the test server (via one TOFU round).
async fn trusted_store(e: &Env) -> (tempfile::TempDir, Arc<HostKeyStore>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(HostKeyStore::new(dir.path().join("known_hosts"), None));
    let auth = PasswordAuth {
        password: SecretString::new(e.password.clone()),
    };
    let err = Connection::connect(target(e, "pwuser"), store.clone(), &auth)
        .await
        .expect_err("first connect must require host key confirmation");
    let key = err.1.expect("presented key");
    store.trust(&e.host, e.port, &key).unwrap();
    (dir, store)
}

fn key_auth(e: &Env, name: &str, passphrase: Option<&str>) -> Result<KeyAuth, AppError> {
    let pp = passphrase.map(|p| SecretString::new(p.into()));
    load_private_key(&e.key_dir.join(name), pp.as_ref()).map(KeyAuth::new)
}

#[tokio::test]
#[ignore]
async fn host_key_tofu_then_mismatch_block() {
    let e = require_env!();
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");
    let store = Arc::new(HostKeyStore::new(kh.clone(), None));
    let auth = PasswordAuth {
        password: SecretString::new(e.password.clone()),
    };

    // 1) unknown key → explicit confirmation needed
    let (err, key) = Connection::connect(target(&e, "pwuser"), store.clone(), &auth)
        .await
        .err()
        .unwrap();
    let AppError::HostKeyUnknown { fingerprint, .. } = &err else {
        panic!("expected HostKeyUnknown, got {err:?}");
    };
    assert!(fingerprint.starts_with("SHA256:"));

    // 2) after trusting, connect works
    store.trust(&e.host, e.port, &key.unwrap()).unwrap();
    let conn = Connection::connect(target(&e, "pwuser"), store.clone(), &auth)
        .await
        .map_err(|e| e.0)
        .unwrap();
    let out = conn.exec("echo ok", Duration::from_secs(5)).await.unwrap();
    assert_eq!(out.stdout.trim(), "ok");
    assert_eq!(out.exit_status, Some(0));
    conn.close().await;

    // 3) stored key replaced by a different one → hard block
    std::fs::write(
        &kh,
        format!(
            "[{}]:{} ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ\n",
            e.host, e.port
        ),
    )
    .unwrap();
    let (err, _) = Connection::connect(target(&e, "pwuser"), store.clone(), &auth)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::HostKeyMismatch { .. }), "{err:?}");

    // 4) only after explicitly removing the old key is TOFU offered again
    assert_eq!(store.remove(&e.host, e.port).unwrap(), 1);
    let (err, _) = Connection::connect(target(&e, "pwuser"), store, &auth)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::HostKeyUnknown { .. }), "{err:?}");
}

#[tokio::test]
#[ignore]
async fn password_auth_ok_and_wrong_password() {
    let e = require_env!();
    let (_d, store) = trusted_store(&e).await;
    let good = PasswordAuth {
        password: SecretString::new(e.password.clone()),
    };
    let conn = Connection::connect(target(&e, "pwuser"), store.clone(), &good)
        .await
        .map_err(|e| e.0)
        .unwrap();
    let out = conn.exec("id -un", Duration::from_secs(5)).await.unwrap();
    assert_eq!(out.stdout.trim(), "pwuser");
    conn.close().await;

    let bad = PasswordAuth {
        password: SecretString::new("definitely-wrong".into()),
    };
    let (err, _) = Connection::connect(target(&e, "pwuser"), store, &bad)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::AuthFailed), "{err:?}");
}

#[tokio::test]
#[ignore]
async fn key_auth_all_algorithms() {
    let e = require_env!();
    let (_d, store) = trusted_store(&e).await;
    for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let auth = key_auth(&e, name, None).unwrap();
        let conn = Connection::connect(target(&e, "keyuser"), store.clone(), &auth)
            .await
            .map_err(|e| e.0)
            .unwrap_or_else(|err| panic!("{name}: {err:?}"));
        let out = conn.exec("id -un", Duration::from_secs(5)).await.unwrap();
        assert_eq!(out.stdout.trim(), "keyuser", "{name}");
        conn.close().await;
    }
    // wrong user for key → auth failed
    let auth = key_auth(&e, "id_ed25519", None).unwrap();
    let (err, _) = Connection::connect(target(&e, "ppuser"), store, &auth)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::AuthFailed), "{err:?}");
}

#[tokio::test]
#[ignore]
async fn isolated_agent_authentication_and_identity_selection() {
    let e = require_env!();
    let (_store_dir, store) = trusted_store(&e).await;
    let agent_dir = tempfile::tempdir().unwrap();
    let socket = agent_dir.path().join("agent.sock");
    let mut daemon = tokio::process::Command::new("/usr/bin/ssh-agent")
        .args(["-D", "-a"])
        .arg(&socket)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut agent = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(agent) = russh::keys::agent::client::AgentClient::connect_uds(&socket).await {
                break agent;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("isolated SSH agent must start");
    let mut auth = AgentAuth {
        public_key: None,
        socket_path: Some(socket),
    };
    let (error, _) = Connection::connect(target(&e, "keyuser"), store.clone(), &auth)
        .await
        .unwrap_err();
    assert!(matches!(error, AppError::InvalidInput(_)), "{error:?}");

    for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let key = load_private_key(&e.key_dir.join(name), None).unwrap();
        agent.add_identity(&key, &[]).await.unwrap();
        auth.public_key = Some(key.public_key().clone());
        let conn = Connection::connect(target(&e, "keyuser"), store.clone(), &auth)
            .await
            .map_err(|error| error.0)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let output = conn.exec("id -un", Duration::from_secs(5)).await.unwrap();
        assert_eq!(output.stdout.trim(), "keyuser");
        conn.close().await;
    }
    auth.public_key = None;
    let (error, _) = Connection::connect(target(&e, "keyuser"), store, &auth)
        .await
        .unwrap_err();
    assert!(matches!(error, AppError::InvalidInput(_)), "{error:?}");
    daemon.kill().await.unwrap();
    daemon.wait().await.unwrap();
}

#[tokio::test]
#[ignore]
async fn passphrase_protected_key() {
    let e = require_env!();
    let (_d, store) = trusted_store(&e).await;
    assert!(matches!(
        key_auth(&e, "id_ed25519_pp", None),
        Err(AppError::PassphraseRequired)
    ));
    assert!(matches!(
        key_auth(&e, "id_ed25519_pp", Some("wrong-passphrase")),
        Err(AppError::PassphraseRequired)
    ));
    let auth = key_auth(&e, "id_ed25519_pp", Some(&e.passphrase)).unwrap();
    let conn = Connection::connect(target(&e, "ppuser"), store, &auth)
        .await
        .map_err(|e| e.0)
        .unwrap();
    let out = conn.exec("id -un", Duration::from_secs(5)).await.unwrap();
    assert_eq!(out.stdout.trim(), "ppuser");
    conn.close().await;
}

#[tokio::test]
#[ignore]
async fn pool_reuses_connection_and_blocks_after_auth_failure() {
    let e = require_env!();
    let (_d, store) = trusted_store(&e).await;
    let pool = Pool::new(store);
    let pw = e.password.clone();
    let make = || -> Result<Box<dyn AuthMethod>, AppError> {
        Ok(Box::new(PasswordAuth {
            password: SecretString::new(pw.clone()),
        }))
    };
    let a = pool
        .get("pw", target(&e, "pwuser"), false, make)
        .await
        .unwrap();
    let b = pool
        .get("pw", target(&e, "pwuser"), false, make)
        .await
        .unwrap();
    assert!(Arc::ptr_eq(&a, &b), "connection must be reused");

    // many exec channels over one connection
    let mut handles = vec![];
    for i in 0..5 {
        let c = a.clone();
        handles.push(tokio::spawn(async move {
            c.exec(&format!("echo {i}"), Duration::from_secs(5)).await
        }));
    }
    for (i, h) in handles.into_iter().enumerate() {
        assert_eq!(h.await.unwrap().unwrap().stdout.trim(), i.to_string());
    }

    let bad = || -> Result<Box<dyn AuthMethod>, AppError> {
        Ok(Box::new(PasswordAuth {
            password: SecretString::new("wrong".into()),
        }))
    };
    let err = pool
        .get("bad", target(&e, "pwuser"), false, bad)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::AuthFailed));
    // automatic retries are blocked (no new login attempt → fail2ban safe)
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let counting = || -> Result<Box<dyn AuthMethod>, AppError> {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        bad()
    };
    for force in [false, true] {
        let err = pool
            .get("bad", target(&e, "pwuser"), force, counting)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::AuthFailed));
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    pool.shutdown().await;
}

#[tokio::test]
#[ignore]
async fn pool_blocks_interrupted_auth_until_explicit_reset() {
    struct InterruptedAuth;

    #[async_trait::async_trait]
    impl AuthMethod for InterruptedAuth {
        fn kind(&self) -> &'static str {
            "password"
        }

        async fn authenticate(
            &self,
            _handle: &mut russh::client::Handle<serverhub_lib::ssh::client::ClientHandler>,
            _user: &str,
        ) -> Result<(), AppError> {
            Err(AppError::Timeout)
        }
    }

    let env = require_env!();
    let (_dir, store) = trusted_store(&env).await;
    let pool = Pool::new(store);
    let error = pool
        .get("interrupted", target(&env, "pwuser"), false, || {
            Ok(Box::new(InterruptedAuth))
        })
        .await
        .unwrap_err();
    assert!(matches!(error, AppError::AuthInterrupted));
    for force in [false, true] {
        let error = pool
            .get("interrupted", target(&env, "pwuser"), force, || {
                panic!("interrupted authentication must stay blocked")
            })
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::AuthInterrupted));
    }
    pool.reset("interrupted").await;
    let conn = pool
        .get("interrupted", target(&env, "pwuser"), true, || {
            Ok(Box::new(PasswordAuth {
                password: SecretString::new(env.password.clone()),
            }))
        })
        .await
        .unwrap();
    let output = conn.exec("id -un", Duration::from_secs(5)).await.unwrap();
    assert_eq!(output.stdout.trim(), "pwuser");
    pool.shutdown().await;
}

#[tokio::test]
#[ignore]
async fn metrics_script_end_to_end_with_fake_tools() {
    use serverhub_lib::collectors::{self, CollectorState, ParseCtx, capabilities};
    use serverhub_lib::storage::config::{CollectorKind, default_network_exclude};

    let e = require_env!();
    let (_d, store) = trusted_store(&e).await;
    let auth = key_auth(&e, "id_ed25519", None).unwrap();
    let conn = Connection::connect(target(&e, "keyuser"), store.clone(), &auth)
        .await
        .map_err(|e| e.0)
        .unwrap();

    let cfg =
        serverhub_lib::storage::config::parse(include_str!("../../config.example.yaml")).unwrap();
    let pi = &cfg.servers[0];
    let script = collectors::build_script(pi, &CollectorKind::ALL);
    let excl = default_network_exclude();
    let mut state = CollectorState::default();
    let mut last = None;
    for _ in 0..2 {
        let out = conn.exec(&script, Duration::from_secs(20)).await.unwrap();
        assert!(
            out.stdout.contains("@@END@@"),
            "script must always complete"
        );
        let ctx = ParseCtx {
            now: std::time::Instant::now(),
            unix_now: chrono::Utc::now().timestamp(),
            network_exclude: &excl,
        };
        last = Some(collectors::parse_output(
            &out.stdout,
            &CollectorKind::ALL,
            &mut state,
            &ctx,
        ));
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
    let m = last.unwrap();
    assert!(m.cpu_pct.is_some(), "cpu delta after 2 polls");
    assert!(m.cores.unwrap() >= 1);
    assert!(m.memory.is_some());
    assert!(m.uptime_s.is_some_and(|uptime| uptime > 0.0));
    assert!(m.load_average.is_some());
    assert!(
        m.security_updates.is_none(),
        "test sshd has no update-notifier report"
    );
    assert_eq!(m.temperature_c, Some(47.2), "fake vcgencmd");
    assert!(m.root_disk().is_some());
    assert!(m.network.is_some());
    assert!(m.throttling.as_ref().unwrap().under_voltage_now);
    let d = m.docker.as_ref().unwrap();
    assert_eq!((d.running, d.stopped, d.unhealthy), (5, 2, 1));
    let wg = m.wireguard.as_ref().unwrap();
    assert_eq!(wg.peers.len(), 3);
    assert_eq!(wg.active, 1);

    // capabilities: keyuser has docker, wg-easy present
    let caps = capabilities::parse(
        &conn
            .exec(
                &capabilities::script(collectors::DEFAULT_WG_CMD),
                Duration::from_secs(20),
            )
            .await
            .unwrap()
            .stdout,
    );
    assert_eq!(caps.user, "keyuser");
    assert!(caps.vcgencmd);
    assert_eq!(caps.docker, capabilities::Access::Yes);
    assert!(caps.wg_easy);
    conn.close().await;

    // pwuser is not in the docker group → error section + hint
    let pw = PasswordAuth {
        password: SecretString::new(e.password.clone()),
    };
    let conn = Connection::connect(target(&e, "pwuser"), store, &pw)
        .await
        .map_err(|e| e.0)
        .unwrap();
    let out = conn.exec(&script, Duration::from_secs(20)).await.unwrap();
    let ctx = ParseCtx {
        now: std::time::Instant::now(),
        unix_now: 0,
        network_exclude: &excl,
    };
    let m = collectors::parse_output(
        &out.stdout,
        &CollectorKind::ALL,
        &mut CollectorState::default(),
        &ctx,
    );
    assert!(m.docker.unwrap().error.is_some());
    assert!(m.wireguard.unwrap().error.is_some());
    let caps = capabilities::parse(
        &conn
            .exec(
                &capabilities::script(collectors::DEFAULT_WG_CMD),
                Duration::from_secs(20),
            )
            .await
            .unwrap()
            .stdout,
    );
    assert_eq!(caps.docker, capabilities::Access::No);
    let hints = capabilities::hints(&caps, &CollectorKind::ALL);
    assert!(
        hints
            .iter()
            .any(|h| h.command.as_deref() == Some("sudo usermod -aG docker pwuser"))
    );
    conn.close().await;
}

#[tokio::test]
#[ignore]
async fn pty_shell_roundtrip_and_resize() {
    use base64::Engine;
    use serverhub_lib::ssh::pty::{TerminalEvent, TerminalManager};
    let e = require_env!();
    let (_dir, store) = trusted_store(&e).await;
    let auth = key_auth(&e, "id_ed25519", None).unwrap();
    let conn = Arc::new(
        Connection::connect(target(&e, "keyuser"), store, &auth)
            .await
            .map_err(|e| e.0)
            .unwrap(),
    );
    let mgr = Arc::new(TerminalManager::default());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let info = mgr
        .open(
            "keyuser",
            conn.clone(),
            80,
            24,
            move |event| {
                let _ = tx.send(event);
            },
            Box::new(|_| {}),
        )
        .await
        .unwrap();
    assert_eq!(info.number, 1);
    mgr.resize(&info.session_id, 120, 40).unwrap();
    mgr.write(&info.session_id, b"echo SERVERHUB_PTY_OK\n")
        .unwrap();
    let output = tokio::time::timeout(Duration::from_secs(10), async {
        let mut output = String::new();
        while let Some(event) = rx.recv().await {
            if let TerminalEvent::Data { data } = event {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .unwrap();
                output.push_str(&String::from_utf8_lossy(&bytes));
                if output.contains("SERVERHUB_PTY_OK\r\n") {
                    return output;
                }
            }
        }
        output
    })
    .await
    .expect("shell did not echo");
    assert!(output.contains("SERVERHUB_PTY_OK"));
    mgr.close(&info.session_id).unwrap();
    conn.close().await;
}

#[tokio::test]
#[ignore]
async fn sftp_recursive_download_preserves_structure_and_destinations() {
    use serverhub_lib::ssh::sftp::{self, SftpManager};
    use std::sync::atomic::AtomicBool;

    let env = require_env!();
    let (_store_dir, store) = trusted_store(&env).await;
    let auth = key_auth(&env, "id_ed25519", None).unwrap();
    let conn = Connection::connect(target(&env, "keyuser"), store, &auth)
        .await
        .map_err(|error| error.0)
        .unwrap();
    let manager = SftpManager::default();
    let session = manager.session("recursive", &conn).await.unwrap();
    let home = sftp::home(&session).await.unwrap();
    let remote = sftp::mkdir(&session, &home, &format!("tree-{}", uuid::Uuid::new_v4()))
        .await
        .unwrap();
    let nested = sftp::mkdir(&session, &remote, "nested").await.unwrap();
    sftp::mkdir(&session, &remote, "empty").await.unwrap();
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("source.txt");
    std::fs::write(&source, b"recursive SFTP").unwrap();
    let cancel = AtomicBool::new(false);
    for dir in [&remote, &nested] {
        sftp::upload(
            &session,
            &source,
            &sftp::join_remote(dir, "report.txt"),
            false,
            &cancel,
            &|_| {},
        )
        .await
        .unwrap();
    }
    let destination = local.path().join("download");
    assert_eq!(
        sftp::download(&session, &remote, &destination, &cancel, &|_| {})
            .await
            .unwrap(),
        28
    );
    assert_eq!(
        std::fs::read(destination.join("report.txt")).unwrap(),
        b"recursive SFTP"
    );
    assert_eq!(
        std::fs::read(destination.join("nested/report.txt")).unwrap(),
        b"recursive SFTP"
    );
    assert!(destination.join("empty").is_dir());
    assert!(
        sftp::download(&session, &remote, &destination, &cancel, &|_| {})
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read(destination.join("report.txt")).unwrap(),
        b"recursive SFTP"
    );
    let cancelled = local.path().join("cancelled");
    assert!(matches!(
        sftp::download(
            &session,
            &remote,
            &cancelled,
            &AtomicBool::new(true),
            &|_| {}
        )
        .await,
        Err(AppError::Cancelled)
    ));
    assert!(!cancelled.exists());
    let partial = local.path().join("partial");
    let interrupt = AtomicBool::new(false);
    let stop_after_data = |event| {
        if matches!(event, sftp::TransferEvent::Progress { bytes, .. } if bytes > 0.0) {
            interrupt.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    };
    assert!(matches!(
        sftp::download(&session, &remote, &partial, &interrupt, &stop_after_data).await,
        Err(AppError::Cancelled)
    ));
    assert!(
        !partial.exists(),
        "cancelled folder contents must be removed"
    );
    session
        .symlink("/etc/passwd", format!("{remote}/outside"))
        .await
        .unwrap();
    let blocked = local.path().join("blocked");
    assert!(matches!(
        sftp::download(&session, &remote, &blocked, &cancel, &|_| {}).await,
        Err(AppError::InvalidInput(_))
    ));
    assert!(
        !blocked.exists(),
        "symlinks must be rejected before creating the local folder"
    );
    sftp::delete(&session, &remote).await.unwrap();
    manager.drop_session("recursive").await;
    conn.close().await;
}

#[tokio::test]
#[ignore]
async fn sftp_browse_upload_rename_download_delete_and_cancel() {
    use serverhub_lib::ssh::sftp::{self, SftpManager};
    use std::sync::atomic::AtomicBool;
    let e = require_env!();
    let (_dir, store) = trusted_store(&e).await;
    let auth = key_auth(&e, "id_ed25519", None).unwrap();
    let conn = Connection::connect(target(&e, "keyuser"), store, &auth)
        .await
        .map_err(|e| e.0)
        .unwrap();
    let mgr = SftpManager::default();
    let session = mgr.session("keyuser", &conn).await.unwrap();
    let home = sftp::home(&session).await.unwrap();
    assert!(home.ends_with("/keyuser"), "{home}");
    let testdir = format!("serverhub-test-{}", uuid::Uuid::new_v4());
    let remote_dir = sftp::mkdir(&session, &home, &testdir).await.unwrap();
    let local_dir = tempfile::tempdir().unwrap();
    let local = local_dir.path().join("sample.txt");
    std::fs::write(&local, b"hello SFTP test").unwrap();
    let remote = sftp::join_remote(&remote_dir, "sample.txt");
    let cancel = AtomicBool::new(false);
    let progress = |_| {};
    assert_eq!(
        sftp::upload(&session, &local, &remote, false, &cancel, &progress)
            .await
            .unwrap(),
        15
    );
    let (_, list) = sftp::list(&session, &remote_dir).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "sample.txt");
    assert_eq!(list[0].permissions.len(), 10);
    let renamed = sftp::rename(&session, &remote, "renamed.txt")
        .await
        .unwrap();
    let downloaded = local_dir.path().join("downloaded.txt");
    assert_eq!(
        sftp::download(&session, &renamed, &downloaded, &cancel, &progress)
            .await
            .unwrap(),
        15
    );
    assert_eq!(std::fs::read(&downloaded).unwrap(), b"hello SFTP test");
    let duplicate = sftp::download(&session, &renamed, &downloaded, &cancel, &progress).await;
    assert!(
        duplicate.is_err(),
        "download must not overwrite existing local files"
    );
    assert_eq!(std::fs::read(&downloaded).unwrap(), b"hello SFTP test");

    // Cancellation of an overwrite must preserve the ORIGINAL remote bytes.
    std::fs::write(&local, b"replacement").unwrap();
    let cancelled = AtomicBool::new(true);
    assert!(matches!(
        sftp::upload(&session, &local, &renamed, true, &cancelled, &progress).await,
        Err(AppError::Cancelled)
    ));
    assert_eq!(
        session.read(renamed.as_str()).await.unwrap(),
        b"hello SFTP test"
    );
    assert!(matches!(
        sftp::upload(&session, &local, &renamed, false, &cancel, &progress).await,
        Err(AppError::FileExists(_))
    ));
    sftp::upload(&session, &local, &renamed, true, &cancel, &progress)
        .await
        .unwrap();
    assert_eq!(
        session.read(renamed.as_str()).await.unwrap(),
        b"replacement"
    );
    let (_, list) = sftp::list(&session, &remote_dir).await.unwrap();
    assert_eq!(list.len(), 1, "no staging/backup files may remain");
    assert_eq!(sftp::delete(&session, &remote_dir).await.unwrap(), 2);
    assert!(!sftp::exists(&session, &remote_dir).await.unwrap());
    mgr.drop_session("keyuser").await;
    conn.close().await;
}
