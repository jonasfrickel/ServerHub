//! Capability detection on the first successful connection.

use serde::Serialize;
use ts_rs::TS;

use crate::storage::config::CollectorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Access {
    Yes,
    Sudo,
    No,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Capabilities {
    pub user: String,
    pub uname: String,
    pub vcgencmd: bool,
    pub thermal_zones: u32,
    pub docker_installed: bool,
    pub docker: Access,
    pub sudo_n: bool,
    pub wg_easy: bool,
    pub wg_installed: bool,
    pub wg: Access,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CollectorHint {
    pub collector: CollectorKind,
    /// i18n key of the hint
    pub key: String,
    /// Optional suggested command
    pub command: Option<String>,
}

pub fn script(wg_cmd: &str) -> String {
    let wg_cmd =
        super::wireguard::validated_command(wg_cmd).unwrap_or_else(|| "wg show all dump".into());
    format!(
        r#"export LC_ALL=C
exec 2>/dev/null
echo "user=$(id -un)"
echo "uname=$(uname -srm)"
command -v vcgencmd >/dev/null && vcgencmd measure_temp >/dev/null && echo vcgencmd=yes || echo vcgencmd=no
echo "thermal_zones=$(ls /sys/class/thermal/thermal_zone*/temp 2>/dev/null | wc -l)"
command -v docker >/dev/null && echo docker_installed=yes || echo docker_installed=no
if docker ps >/dev/null; then echo docker=yes; elif sudo -n docker ps >/dev/null; then echo docker=sudo; else echo docker=no; fi
sudo -n true && echo sudo_n=yes || echo sudo_n=no
(docker inspect wg-easy >/dev/null || sudo -n docker inspect wg-easy >/dev/null) && echo wg_easy=yes || echo wg_easy=no
command -v wg >/dev/null && echo wg_installed=yes || echo wg_installed=no
if {wg_cmd} >/dev/null; then echo wg=yes; elif sudo -n {wg_cmd} >/dev/null; then echo wg=sudo; elif wg show all dump >/dev/null; then echo wg=yes; elif sudo -n wg show all dump >/dev/null; then echo wg=sudo; else echo wg=no; fi
echo '@@END@@'
"#
    )
}

pub fn parse(out: &str) -> Capabilities {
    let get = |k: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    };
    let access = |v: String| match v.as_str() {
        "yes" => Access::Yes,
        "sudo" => Access::Sudo,
        _ => Access::No,
    };
    Capabilities {
        user: get("user"),
        uname: get("uname"),
        vcgencmd: get("vcgencmd") == "yes",
        thermal_zones: get("thermal_zones").parse().unwrap_or(0),
        docker_installed: get("docker_installed") == "yes",
        docker: access(get("docker")),
        sudo_n: get("sudo_n") == "yes",
        wg_easy: get("wg_easy") == "yes",
        wg_installed: get("wg_installed") == "yes",
        wg: access(get("wg")),
    }
}

/// Hints for enabled collectors that cannot work with the detected capabilities.
pub fn hints(caps: &Capabilities, enabled: &[CollectorKind]) -> Vec<CollectorHint> {
    let mut out = Vec::new();
    for c in enabled {
        match c {
            CollectorKind::Temperature if !caps.vcgencmd && caps.thermal_zones == 0 => {
                out.push(CollectorHint {
                    collector: *c,
                    key: "hint.noTemperature".into(),
                    command: None,
                })
            }
            CollectorKind::Throttling if !caps.vcgencmd => out.push(CollectorHint {
                collector: *c,
                key: "hint.noVcgencmd".into(),
                command: Some("sudo apt install libraspberrypi-bin".into()),
            }),
            CollectorKind::Docker if !caps.docker_installed => out.push(CollectorHint {
                collector: *c,
                key: "hint.noDocker".into(),
                command: None,
            }),
            CollectorKind::Docker if caps.docker == Access::No => out.push(CollectorHint {
                collector: *c,
                key: "hint.dockerGroup".into(),
                command: Some(format!("sudo usermod -aG docker {}", caps.user)),
            }),
            CollectorKind::Wireguard if caps.wg == Access::No => out.push(CollectorHint {
                collector: *c,
                key: "hint.noWireguard".into(),
                command: (caps.docker == Access::No && caps.docker_installed)
                    .then(|| format!("sudo usermod -aG docker {}", caps.user)),
            }),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_hints() {
        let out = "user=jo\nuname=Linux 6.8.0-1012-raspi aarch64\nvcgencmd=no\nthermal_zones=1\ndocker_installed=yes\ndocker=no\nsudo_n=no\nwg_easy=no\nwg_installed=no\nwg=no\n@@END@@\n";
        let c = parse(out);
        assert_eq!(c.user, "jo");
        assert_eq!(c.docker, Access::No);
        assert_eq!(c.thermal_zones, 1);
        let h = hints(&c, &CollectorKind::ALL);
        let keys: Vec<_> = h.iter().map(|x| x.key.as_str()).collect();
        assert_eq!(
            keys,
            vec!["hint.noVcgencmd", "hint.dockerGroup", "hint.noWireguard"]
        );
        assert_eq!(h[1].command.as_deref(), Some("sudo usermod -aG docker jo"));
    }

    #[test]
    fn empty_output() {
        let c = parse("");
        assert_eq!(c.docker, Access::No);
        assert!(!c.vcgencmd);
        let h = hints(&c, &[CollectorKind::Cpu]);
        assert!(h.is_empty());
    }
}
