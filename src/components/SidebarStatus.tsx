import { StatusDot } from "./Status";
import { t, type TKey } from "../i18n";
import { stateKind, stateLabel } from "../lib/serverState";
import { useStatus } from "../store/status";

export function ServerStatusDot({ serverId }: { serverId: string }) {
  const state = useStatus((s) => s.statuses[serverId]?.state);
  return <StatusDot kind={stateKind(state)} label={stateLabel(state)} />;
}

const CTX_STYLE: Record<string, string> = {
  home: "text-ok border-ok/40",
  vpn: "text-accent border-accent/40",
  away: "text-warn border-warn/40",
  unknown: "text-faint border-border",
};

export function ContextBadge() {
  const ctx = useStatus((s) => s.context.context);
  return (
    <span
      className={`text-[10.5px] mono border rounded px-1.5 py-0.5 ${CTX_STYLE[ctx] ?? ""}`}
      title="Network context"
    >
      {ctx === "home" ? "⌂ " : ctx === "vpn" ? "⛨ " : ctx === "away" ? "↗ " : ""}
      {t(`context.${ctx}` as TKey)}
    </span>
  );
}

// WireGuard toggle is added in milestone 5.
export function WireguardToggle() {
  return null;
}
