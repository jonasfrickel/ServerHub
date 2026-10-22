//! russh client handler: host key verification hook.

use std::sync::Arc;

use parking_lot::Mutex;
use russh::client;
use russh::keys::{PublicKey, PublicKeyOrCertificate};

use super::host_keys::{HostKeyStore, Verdict};

/// What happened during host key verification (read after a failed connect).
#[derive(Debug, Clone)]
pub enum HostKeyOutcome {
    Trusted,
    Unknown(PublicKey),
    Mismatch(PublicKey),
    CertificateRejected(String),
    Error(String),
}

pub struct ClientHandler {
    pub host: String,
    pub port: u16,
    pub store: Arc<HostKeyStore>,
    pub outcome: Arc<Mutex<Option<HostKeyOutcome>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(certificate) => {
                let (accepted, outcome) =
                    match self
                        .store
                        .check_certificate(&self.host, self.port, certificate)
                    {
                        Ok(()) => (true, HostKeyOutcome::Trusted),
                        Err(error) => (
                            false,
                            HostKeyOutcome::CertificateRejected(
                                crate::error::UserError::from(&error).message,
                            ),
                        ),
                    };
                *self.outcome.lock() = Some(outcome);
                return Ok(accepted);
            }
        };
        let outcome = match self.store.check(&self.host, self.port, &key) {
            Ok(Verdict::Trusted) => HostKeyOutcome::Trusted,
            Ok(Verdict::Unknown) => HostKeyOutcome::Unknown(key),
            Ok(Verdict::Mismatch) => HostKeyOutcome::Mismatch(key),
            Err(e) => HostKeyOutcome::Error(e.to_string()),
        };
        let ok = matches!(outcome, HostKeyOutcome::Trusted);
        *self.outcome.lock() = Some(outcome);
        Ok(ok)
    }
}

#[cfg(test)]
mod tests {
    use russh::client::Handler;
    use russh::keys::PrivateKey;
    use russh::keys::ssh_key::{certificate, private::Ed25519Keypair};

    use super::*;

    #[tokio::test]
    async fn host_certificate_requires_matching_trusted_ca_and_principal() {
        let dir = tempfile::tempdir().unwrap();
        let authority = PrivateKey::from(Ed25519Keypair::from_seed(&[8; 32]));
        let host_key = PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]));
        let system = dir.path().join("system_known_hosts");
        std::fs::write(
            &system,
            format!(
                "@cert-authority *.example.test {}\n",
                authority.public_key().to_openssh().unwrap()
            ),
        )
        .unwrap();
        let store = Arc::new(HostKeyStore::new(
            dir.path().join("app_known_hosts"),
            Some(system),
        ));
        let outcome = Arc::new(Mutex::new(None));
        let mut handler = ClientHandler {
            host: "node.example.test".into(),
            port: 22,
            store: store.clone(),
            outcome: outcome.clone(),
        };
        for (principal, expected) in [("node.example.test", true), ("other.example.test", false)] {
            let mut builder = certificate::Builder::new(
                vec![2; 32],
                host_key.public_key().key_data().clone(),
                0,
                u64::MAX,
            )
            .unwrap();
            builder.cert_type(certificate::CertType::Host).unwrap();
            builder.valid_principal(principal).unwrap();
            let cert = builder.sign(&authority).unwrap();
            assert_eq!(
                handler
                    .check_server_key(&PublicKeyOrCertificate::Certificate(cert))
                    .await
                    .unwrap(),
                expected
            );
        }
        assert!(
            store.list().unwrap().is_empty(),
            "certificates must never enter TOFU"
        );
    }

    #[tokio::test]
    async fn host_certificates_reject_invalid_time_signature_options_and_revocation() {
        use russh::keys::ssh_key::Certificate;
        let dir = tempfile::tempdir().unwrap();
        let authority = PrivateKey::from(Ed25519Keypair::from_seed(&[8; 32]));
        let untrusted = PrivateKey::from(Ed25519Keypair::from_seed(&[10; 32]));
        let host_key = PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]));
        let system = dir.path().join("system_known_hosts");
        let authority_line = format!(
            "@cert-authority *.example.test {}\n",
            authority.public_key().to_openssh().unwrap()
        );
        std::fs::write(&system, &authority_line).unwrap();
        let store = Arc::new(HostKeyStore::new(
            dir.path().join("app_known_hosts"),
            Some(system.clone()),
        ));
        let mut handler = ClientHandler {
            host: "node.example.test".into(),
            port: 22,
            store: store.clone(),
            outcome: Arc::new(Mutex::new(None)),
        };
        let make = |signer: &PrivateKey,
                    kind: certificate::CertType,
                    after: u64,
                    before: u64,
                    critical: bool| {
            let mut builder = certificate::Builder::new(
                vec![3; 32],
                host_key.public_key().key_data().clone(),
                after,
                before,
            )
            .unwrap();
            builder.cert_type(kind).unwrap();
            builder.valid_principal("node.example.test").unwrap();
            if critical {
                builder
                    .critical_option("source-address", "127.0.0.1")
                    .unwrap();
            }
            builder.sign(signer).unwrap()
        };
        let now = chrono::Utc::now().timestamp() as u64;
        for cert in [
            make(&authority, certificate::CertType::Host, 0, 1, false),
            make(
                &authority,
                certificate::CertType::Host,
                now + 3600,
                now + 7200,
                false,
            ),
            make(&authority, certificate::CertType::User, 0, u64::MAX, false),
            make(&authority, certificate::CertType::Host, 0, u64::MAX, true),
            make(&untrusted, certificate::CertType::Host, 0, u64::MAX, false),
        ] {
            assert!(
                !handler
                    .check_server_key(&PublicKeyOrCertificate::Certificate(cert))
                    .await
                    .unwrap()
            );
        }
        let valid = make(&authority, certificate::CertType::Host, 0, u64::MAX, false);
        let mut tampered = valid.to_bytes().unwrap();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(
            !handler
                .check_server_key(&PublicKeyOrCertificate::Certificate(
                    Certificate::from_bytes(&tampered).unwrap()
                ))
                .await
                .unwrap()
        );
        for pattern in [
            "*.other.test",
            "*.example.test,!node.example.test",
            "[node.example.test]:2222",
        ] {
            std::fs::write(
                &system,
                format!(
                    "@cert-authority {pattern} {}\n",
                    authority.public_key().to_openssh().unwrap()
                ),
            )
            .unwrap();
            assert!(
                !handler
                    .check_server_key(&PublicKeyOrCertificate::Certificate(valid.clone()))
                    .await
                    .unwrap(),
                "{pattern}"
            );
        }
        handler.port = 2222;
        assert!(
            handler
                .check_server_key(&PublicKeyOrCertificate::Certificate(valid.clone()))
                .await
                .unwrap()
        );
        handler.port = 22;
        for revoked in [authority.public_key(), host_key.public_key()] {
            std::fs::write(
                &system,
                format!(
                    "{authority_line}@revoked * {}\n",
                    revoked.to_openssh().unwrap()
                ),
            )
            .unwrap();
            assert!(
                !handler
                    .check_server_key(&PublicKeyOrCertificate::Certificate(valid.clone()))
                    .await
                    .unwrap()
            );
        }
        std::fs::write(&system, authority_line).unwrap();
        store.set_system(None);
        assert!(
            !handler
                .check_server_key(&PublicKeyOrCertificate::Certificate(valid))
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn host_certificates_are_rejected_even_with_a_trusted_embedded_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(HostKeyStore::new(dir.path().join("known_hosts"), None));
        let signing_key = PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]));
        let public_key = signing_key.public_key().clone();
        let mut builder =
            certificate::Builder::new(vec![1; 32], public_key.key_data().clone(), 0, u64::MAX)
                .unwrap();
        builder.cert_type(certificate::CertType::Host).unwrap();
        builder.valid_principal("example.test").unwrap();
        let cert = builder.sign(&signing_key).unwrap();
        let outcome = Arc::new(Mutex::new(None));
        let mut handler = ClientHandler {
            host: "example.test".into(),
            port: 22,
            store: store.clone(),
            outcome: outcome.clone(),
        };

        assert!(
            !handler
                .check_server_key(&PublicKeyOrCertificate::Certificate(cert.clone()))
                .await
                .unwrap()
        );
        assert!(matches!(
            outcome.lock().take(),
            Some(HostKeyOutcome::CertificateRejected(_))
        ));
        assert!(store.list().unwrap().is_empty());

        store.trust("example.test", 22, &public_key).unwrap();
        assert!(
            !handler
                .check_server_key(&PublicKeyOrCertificate::Certificate(cert))
                .await
                .unwrap()
        );
        assert!(matches!(
            outcome.lock().take(),
            Some(HostKeyOutcome::CertificateRejected(_))
        ));
        assert_eq!(store.list().unwrap().len(), 1);
    }
}
