//! Mock platform for tests and non-macOS development.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;

use super::{CommandOutput, DefaultRoute, Platform};
use crate::error::AppResult;
use crate::storage::config::{ExternalTerminal, PrivilegeMode};

#[derive(Default)]
pub struct MockPlatform {
    pub ping_results: Mutex<HashMap<String, f64>>,
    pub route: Mutex<Option<DefaultRoute>>,
    pub mac: Mutex<Option<String>>,
    pub tunnel_addrs: Mutex<Vec<Ipv4Addr>>,
    pub launched: Mutex<Vec<(ExternalTerminal, Vec<String>)>>,
    pub privileged: Mutex<Vec<(Vec<String>, PrivilegeMode)>>,
    pub privileged_status: Mutex<i32>,
}

#[async_trait]
impl Platform for MockPlatform {
    async fn ping(&self, host: &str, _timeout: Duration) -> Option<f64> {
        self.ping_results.lock().get(host).copied()
    }

    async fn default_route(&self) -> Option<DefaultRoute> {
        self.route.lock().clone()
    }

    async fn gateway_mac(&self) -> Option<String> {
        self.mac.lock().clone()
    }

    async fn launch_terminal(&self, kind: ExternalTerminal, argv: &[String]) -> AppResult<()> {
        self.launched.lock().push((kind, argv.to_vec()));
        Ok(())
    }

    async fn run_privileged(
        &self,
        argv: &[String],
        mode: PrivilegeMode,
    ) -> AppResult<CommandOutput> {
        self.privileged.lock().push((argv.to_vec(), mode));
        Ok(CommandOutput {
            status: *self.privileged_status.lock(),
            stdout: String::new(),
            stderr: String::new(),
        })
    }

    async fn tunnel_has_ipv4(&self, addr: Ipv4Addr) -> bool {
        self.tunnel_addrs.lock().contains(&addr)
    }
}
