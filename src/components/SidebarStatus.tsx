import { StatusDot } from "./Status";
import { t, type TKey } from "../i18n";
import { stateKind, stateLabel } from "../lib/serverState";
import { useStatus } from "../store/status";
import { setVpn } from "../lib/wireguard";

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

export function WireguardToggle() {
  const state = useStatus((s) => s.context.tunnel);
  return (
    <button
      className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-md hover:bg-surface-2"
      onClick={() => void setVpn(state !== "up")}
      title={state === "up" ? t("wg.stop") : t("wg.start")}
    >
      <StatusDot kind={state === "up" ? "ok" : "unknown"} label={state} />
      <span className="text-xs flex-1 text-left">WireGuard</span>
      <span className="text-[10px] mono text-faint">
        {state === "up" ? t("wg.up") : state === "down" ? t("wg.down") : t("state.unknown")}
      </span>
    </button>
  );
}
