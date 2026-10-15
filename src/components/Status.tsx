/** Status indicator that never relies on color alone (shape + text label). */
export type StatusKind = "ok" | "warn" | "err" | "unknown" | "vpn";

const STYLE: Record<StatusKind, { color: string; glyph: string }> = {
  ok: { color: "text-ok", glyph: "●" },
  warn: { color: "text-warn", glyph: "▲" },
  err: { color: "text-err", glyph: "■" },
  unknown: { color: "text-unknown", glyph: "○" },
  vpn: { color: "text-unknown", glyph: "◆" },
};

export function StatusDot({ kind, label }: { kind: StatusKind; label: string }) {
  const s = STYLE[kind];
  return (
    <span className={`${s.color} text-[10px] leading-none`} title={label} aria-label={label}>
      {s.glyph}
    </span>
  );
}

export function StatusBadge({ kind, label }: { kind: StatusKind; label: string }) {
  const s = STYLE[kind];
  return (
    <span
      className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium bg-surface-2 border border-border ${s.color}`}
    >
      <span className="text-[9px]">{s.glyph}</span>
      {label}
    </span>
  );
}
