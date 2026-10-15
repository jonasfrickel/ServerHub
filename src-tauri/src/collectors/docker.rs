use std::collections::HashMap;

use serde::Deserialize;

use super::{
    Collector, CollectorState, Container, ContainerHealth, DockerStatus, Metrics, ParseCtx,
    ScriptCtx, section_error, section_header,
};
use crate::storage::config::CollectorKind;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PsLine {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(default)]
    names: String,
    #[serde(default)]
    image: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    status: String,
}

pub fn health_from_status(status: &str) -> ContainerHealth {
    let s = status.to_ascii_lowercase();
    if s.contains("(unhealthy)") {
        ContainerHealth::Unhealthy
    } else if s.contains("(healthy)") {
        ContainerHealth::Healthy
    } else if s.contains("health: starting") {
        ContainerHealth::Starting
    } else {
        ContainerHealth::None
    }
}

fn exit_code(status: &str) -> Option<i32> {
    let rest = status.strip_prefix("Exited (")?;
    rest.split(')').next()?.parse().ok()
}

/// Parse `docker ps -a --format '{{json .}}'` (one JSON object per line).
pub fn parse_docker_ps(text: &str) -> DockerStatus {
    let mut st = DockerStatus::default();
    if section_error(text) {
        st.error = Some("docker not accessible (permission denied or not installed)".into());
        return st;
    }
    for line in text.lines().map(str::trim).filter(|l| l.starts_with('{')) {
        let Ok(p) = serde_json::from_str::<PsLine>(line) else {
            continue;
        };
        let health = health_from_status(&p.status);
        let running = p.state == "running";
        if running {
            st.running += 1;
        } else {
            st.stopped += 1;
        }
        if health == ContainerHealth::Unhealthy {
            st.unhealthy += 1;
        }
        st.containers.push(Container {
            id: p.id.chars().take(12).collect(),
            name: p.names,
            image: p.image,
            exit_code: exit_code(&p.status),
            state: p.state,
            status: p.status,
            health,
        });
    }
    st.containers.sort_by(|a, b| a.name.cmp(&b.name));
    st
}

pub struct DockerCollector;

impl Collector for DockerCollector {
    fn kind(&self) -> CollectorKind {
        CollectorKind::Docker
    }
    fn sections(&self) -> &'static [&'static str] {
        &["docker"]
    }
    fn script_fragment(&self, _ctx: &ScriptCtx) -> String {
        format!(
            "{}(docker ps -a --format '{{{{json .}}}}' 2>/dev/null || sudo -n docker ps -a --format '{{{{json .}}}}' 2>/dev/null) || echo '@@ERR:docker@@'\n",
            section_header("docker")
        )
    }
    fn parse(
        &self,
        sections: &HashMap<String, String>,
        _state: &mut CollectorState,
        _ctx: &ParseCtx,
        out: &mut Metrics,
    ) {
        out.docker = sections.get("docker").map(|s| parse_docker_ps(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::test_util::fixture;

    #[test]
    fn pi_containers() {
        let d = parse_docker_ps(&fixture("docker_ps_pi.jsonl"));
        assert_eq!(d.containers.len(), 7);
        assert_eq!((d.running, d.stopped, d.unhealthy), (5, 2, 1));
        let vw = d
            .containers
            .iter()
            .find(|c| c.name == "vaultwarden")
            .unwrap();
        assert_eq!(vw.health, ContainerHealth::Unhealthy);
        let ha = d
            .containers
            .iter()
            .find(|c| c.name == "homeassistant")
            .unwrap();
        assert_eq!(ha.health, ContainerHealth::Healthy);
        let npm = d
            .containers
            .iter()
            .find(|c| c.name == "nginx-proxy-manager")
            .unwrap();
        assert_eq!(npm.health, ContainerHealth::Starting);
        let pihole = d.containers.iter().find(|c| c.name == "pihole").unwrap();
        assert_eq!(pihole.exit_code, Some(1));
        assert_eq!(pihole.state, "exited");
        assert!(d.error.is_none());
    }

    #[test]
    fn script_quotes_go_template() {
        let s = DockerCollector.script_fragment(&ScriptCtx { wireguard_cmd: "" });
        assert!(s.contains("docker ps -a --format '{{json .}}'"), "{s}");
    }

    #[test]
    fn error_and_empty() {
        let d = parse_docker_ps("@@ERR:docker@@\n");
        assert!(d.error.is_some());
        let d = parse_docker_ps("");
        assert!(d.containers.is_empty() && d.error.is_none());
        let d = parse_docker_ps("{broken json\n");
        assert!(d.containers.is_empty());
    }
}
