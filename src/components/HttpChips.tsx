import { useStatus } from "../store/status";
import { t } from "../i18n";
import { fmtMs } from "../lib/format";
import type { HttpResult } from "../types/generated/HttpResult";

// Zustand selectors must return a stable value when no checks exist.
const EMPTY_CHECKS: HttpResult[] = [];

export function HttpChips({ serverId }: { serverId: string }) {
  const checks = useStatus((s) => s.http[serverId] ?? EMPTY_CHECKS);
  if (!checks.length) return null;
  return (
    <div className="flex flex-wrap gap-1.5">
      {checks.map((c) => (
        <span
          key={c.name}
          className={`mono text-[10px] rounded border px-1.5 py-0.5 ${
            c.ok ? "text-ok border-ok/30" : "text-err border-err/40"
          }`}
          title={c.error ?? c.url ?? ""}
        >
          {c.ok ? "●" : "■"} {c.name} {c.status ?? "–"} {fmtMs(c.response_ms)}
          {c.cert_days_left !== null && c.cert_days_left < 14 ? ` · ${c.cert_days_left}d TLS` : ""}
        </span>
      ))}
    </div>
  );
}

export function HttpTable({ serverId }: { serverId: string }) {
  const checks = useStatus((s) => s.http[serverId] ?? EMPTY_CHECKS);
  if (!checks.length) return null;
  return (
    <section className="card p-3">
      <h2 className="text-xs font-semibold mb-2">{t("detail.httpChecks")}</h2>
      {checks.map((c) => (
        <div key={c.name} className="flex items-center gap-3 py-1 border-t border-border">
          <span className={c.ok ? "text-ok" : "text-err"}>{c.ok ? "●" : "■"}</span>
          <span className="w-36">{c.name}</span>
          <span className="mono text-muted truncate flex-1">{c.url ?? "–"}</span>
          <span className="mono">{c.error ?? c.status ?? "–"}</span>
          <span className="mono">{fmtMs(c.response_ms)}</span>
          {c.cert_days_left !== null && <span className="mono">TLS {c.cert_days_left}d</span>}
        </div>
      ))}
    </section>
  );
}
