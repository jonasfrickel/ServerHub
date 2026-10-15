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
use serverhub_lib::ssh::auth::{AuthMethod, KeyAuth, PasswordAuth, load_private_key};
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
        .err()
        .expect("first connect must require host key confirmation");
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
    let a = pool.get("pw", target(&e, "pwuser"), false, make).await.unwrap();
    let b = pool.get("pw", target(&e, "pwuser"), false, make).await.unwrap();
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
    let err = pool.get("bad", target(&e, "pwuser"), false, bad).await.unwrap_err();
    assert!(matches!(err, AppError::AuthFailed));
    // automatic retries are blocked (no new login attempt → fail2ban safe)
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let counting = || -> Result<Box<dyn AuthMethod>, AppError> {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        bad()
    };
    let err = pool.get("bad", target(&e, "pwuser"), false, counting).await.unwrap_err();
    assert!(matches!(err, AppError::AuthFailed));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    pool.shutdown().await;
}
