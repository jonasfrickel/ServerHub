import type { StatusKind } from "../components/Status";
import type { ServerState } from "../types/generated/ServerState";
import { t, type TKey } from "../i18n";

export function stateKind(s: ServerState | undefined): StatusKind {
  switch (s) {
    case "online":
      return "ok";
    case "degraded":
      return "warn";
    case "offline":
      return "err";
    case "requires_vpn":
      return "vpn";
    default:
      return "unknown";
  }
}

export function stateLabel(s: ServerState | undefined): string {
  return t(`state.${s ?? "unknown"}` as TKey);
}

export function tierKind(ok: boolean | null | undefined): StatusKind {
  return ok === true ? "ok" : ok === false ? "err" : "unknown";
}

/** Threshold-based value color. */
export function levelClass(v: number | null | undefined, warn: number, crit?: number): string {
  if (v === null || v === undefined) return "text-faint";
  if (crit !== undefined && v >= crit) return "text-err";
  if (v >= warn) return "text-warn";
  return "text-fg";
}
