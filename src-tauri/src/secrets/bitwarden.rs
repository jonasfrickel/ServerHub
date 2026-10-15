//! Bitwarden / Vaultwarden CLI (`bw`) secret provider – **interface stub only**.
//!
//! Planned design (see docs/ROADMAP.md):
//! - items live in a dedicated folder `ServerHub`, item name = account name
//!   (`<server_id>` / `<server_id>:passphrase`), secret in the password field;
//! - the `BW_SESSION` token is obtained via `bw unlock --raw` with the master
//!   password typed into a native prompt and kept only in memory;
//! - all `bw` invocations use argument vectors (no shell), JSON output parsed
//!   with serde, and `bw sync` before reads.

use super::{SecretKind, SecretStore, SecretString};
use crate::error::{AppError, AppResult};

#[derive(Default)]
pub struct BitwardenStore;

impl SecretStore for BitwardenStore {
    fn name(&self) -> &'static str {
        "bitwarden"
    }

    fn get(&self, _server_id: &str, _kind: SecretKind) -> AppResult<Option<SecretString>> {
        Err(not_implemented())
    }

    fn set(&self, _server_id: &str, _kind: SecretKind, _value: &SecretString) -> AppResult<()> {
        Err(not_implemented())
    }

    fn delete(&self, _server_id: &str, _kind: SecretKind) -> AppResult<()> {
        Err(not_implemented())
    }
}

fn not_implemented() -> AppError {
    AppError::Secret("Bitwarden secret store is not implemented yet".into())
}
