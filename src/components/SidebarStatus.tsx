import { StatusDot } from "./Status";
import { t } from "../i18n";

// Placeholders until monitoring (M3) and WireGuard control (M5) are wired up.
export function ServerStatusDot({ serverId }: { serverId: string }) {
  return <StatusDot kind="unknown" label={serverId} />;
}

export function ContextBadge() {
  return <span className="text-[10.5px] text-faint mono">{t("context.unknown")}</span>;
}

export function WireguardToggle() {
  return null;
}
