use crate::storage::config::Language;

#[derive(Debug, Clone, Copy)]
pub enum Text {
    Network,
    Home,
    Vpn,
    Away,
    Unknown,
    Online,
    Degraded,
    Offline,
    RequiresVpn,
    Up,
    Down,
    OpenApp,
    QuitApp,
    OpenSsh,
    OpenSftp,
    ServerDetails,
    Refresh,
    RefreshAll,
    Settings,
    OpenLauncher,
    Servers,
    Links,
    SshReachable,
    PingUnavailable,
    VpnConnected,
    VpnDisconnected,
    VpnUnknown,
    ExternalSsh,
    StartWireguard,
    StopWireguard,
    Recovered,
    Server,
    Reachable,
    Temperature,
    Ram,
    Cpu,
    Threshold,
    Disk,
    Used,
    Throttling,
    ThrottlingBody,
    UnhealthyContainer,
    ContainerExited,
    HttpStatus,
    TlsExpires,
    DaysRemaining,
    TunnelDropped,
    TunnelDown,
    TunnelRestored,
}

pub fn text(language: Language, key: Text) -> &'static str {
    let (english, german) = match key {
        Text::Network => ("Network", "Netzwerk"),
        Text::Home => ("Home", "Zuhause"),
        Text::Vpn => ("VPN", "VPN"),
        Text::Away => ("Away", "Unterwegs"),
        Text::Unknown => ("Unknown", "Unbekannt"),
        Text::Online => ("Online", "Online"),
        Text::Degraded => ("Degraded", "Eingeschr\u{e4}nkt"),
        Text::Offline => ("Offline", "Offline"),
        Text::RequiresVpn => ("Requires VPN", "VPN erforderlich"),
        Text::Up => ("Up", "Aktiv"),
        Text::Down => ("Down", "Inaktiv"),
        Text::OpenApp => ("Open ServerHub", "ServerHub \u{f6}ffnen"),
        Text::QuitApp => ("Quit ServerHub", "ServerHub beenden"),
        Text::OpenSsh => ("Open SSH", "SSH \u{f6}ffnen"),
        Text::OpenSftp => ("Browse files (SFTP)", "Dateien durchsuchen (SFTP)"),
        Text::ServerDetails => ("Server dashboard", "Server-Dashboard"),
        Text::Refresh => ("Refresh status", "Status aktualisieren"),
        Text::RefreshAll => ("Refresh all servers", "Alle Server aktualisieren"),
        Text::Settings => ("Settings\u{2026}", "Einstellungen\u{2026}"),
        Text::OpenLauncher => ("Quick launcher\u{2026}", "Schnellstarter\u{2026}"),
        Text::Servers => ("Servers", "Server"),
        Text::Links => ("Manage links\u{2026}", "Links verwalten\u{2026}"),
        Text::SshReachable => ("SSH reachable", "SSH erreichbar"),
        Text::PingUnavailable => ("Ping: no reply", "Ping: keine Antwort"),
        Text::VpnConnected => ("VPN connected", "VPN verbunden"),
        Text::VpnDisconnected => ("VPN disconnected", "VPN getrennt"),
        Text::VpnUnknown => ("VPN status unknown", "VPN-Status unbekannt"),
        Text::ExternalSsh => ("Open external terminal", "Externes Terminal \u{f6}ffnen"),
        Text::StartWireguard => ("Connect VPN", "VPN verbinden"),
        Text::StopWireguard => ("Disconnect VPN\u{2026}", "VPN trennen\u{2026}"),
        Text::Recovered => ("Recovered", "Wiederhergestellt"),
        Text::Server => ("Server", "Server"),
        Text::Reachable => ("reachable", "erreichbar"),
        Text::Temperature => ("temperature", "Temperatur"),
        Text::Ram => ("RAM", "RAM"),
        Text::Cpu => ("CPU", "CPU"),
        Text::Threshold => ("threshold", "Grenzwert"),
        Text::Disk => ("Disk", "Datentr\u{e4}ger"),
        Text::Used => ("used", "belegt"),
        Text::Throttling => ("Pi throttling", "Pi-Drosselung"),
        Text::ThrottlingBody => (
            "Pi under-voltage or throttling currently active",
            "Pi-Unterspannung oder Drosselung derzeit aktiv",
        ),
        Text::UnhealthyContainer => ("unhealthy container", "Container fehlerhaft"),
        Text::ContainerExited => ("container exited", "Container beendet"),
        Text::HttpStatus => ("HTTP status", "HTTP-Status"),
        Text::TlsExpires => ("TLS certificate expires", "TLS-Zertifikat l\u{e4}uft ab"),
        Text::DaysRemaining => ("days remaining", "Tage verbleibend"),
        Text::TunnelDropped => ("WireGuard tunnel dropped", "WireGuard-Tunnel unterbrochen"),
        Text::TunnelDown => (
            "The local WireGuard tunnel is down.",
            "Der lokale WireGuard-Tunnel ist inaktiv.",
        ),
        Text::TunnelRestored => (
            "The local WireGuard tunnel is up.",
            "Der lokale WireGuard-Tunnel ist aktiv.",
        ),
    };
    match language {
        Language::En => english,
        Language::De => german,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_text_uses_the_saved_language() {
        assert_eq!(text(Language::En, Text::OpenApp), "Open ServerHub");
        assert_eq!(text(Language::De, Text::OpenApp), "ServerHub \u{f6}ffnen");
        assert_eq!(text(Language::De, Text::Degraded), "Eingeschr\u{e4}nkt");
        assert_eq!(text(Language::De, Text::Recovered), "Wiederhergestellt");
    }
}
