import type { ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Sparkline } from "./Sparkline";
import { StatusBadge, StatusDot } from "./Status";
import { t, type TKey } from "../i18n";
import { fmtAgo, fmtBytes, fmtMs, fmtPct, fmtRate, fmtTemp } from "../lib/format";
import { pickUrl } from "../lib/links";
import { errorMessage } from "../lib/ipc";
import { useUi } from "../store/ui";
import { levelClass, stateKind, stateLabel, tierKind } from "../lib/serverState";
import type { ServerConfig } from "../types/generated/ServerConfig";
import type { ServerStatus } from "../types/generated/ServerStatus";
import type { Metrics } from "../types/generated/Metrics";
import type { Thresholds } from "../types/generated/Thresholds";
import type { NetworkContext } from "../types/generated/NetworkContext";
import type { SparkSeries } from "../store/status";

export interface CardProps {
  server: ServerConfig;
  status?: ServerStatus;
  metrics?: Metrics;
  sparks?: Partial<Record<string, SparkSeries>>;
  thresholds: Thresholds;
  context: NetworkContext;
  now: number;
  onOpen: () => void;
  onRefresh: () => void;
  onStartVpn?: () => void;
  actions?: ReactNode;
  extra?: ReactNode;
}

function Metric({
  label,
  value,
  cls,
  spark,
  range,
  color,
}: {
  label: string;
  value: string;
  cls: string;
  spark?: SparkSeries;
  range?: [number, number];
  color?: string;
}) {
  return (
    <div className="min-w-0">
      <div className="flex items-baseline justify-between gap-1">
        <span className="text-[10.5px] uppercase tracking-wide text-muted">{label}</span>
        <span className={`mono text-[13px] ${cls}`}>{value}</span>
      </div>
      <div className="h-[26px] mt-0.5">
        {spark && spark.ts.length > 1 ? (
          <Sparkline
            ts={spark.ts}
            values={spark.values}
            range={range}
            color={color}
            label={label}
          />
        ) : (
          <div className="h-full border-b border-dashed border-border" />
        )}
      </div>
    </div>
  );
}

export function ServerCard({
  server,
  status,
  metrics: m,
  sparks,
  thresholds,
  context,
  now,
  onOpen,
  onRefresh,
  onStartVpn,
  actions,
  extra,
}: CardProps) {
  const th = {
    temp: server.alerts.temp_c ?? thresholds.temp_c,
    ram: server.alerts.ram_pct ?? thresholds.ram_pct,
    disk: server.alerts.disk_pct ?? thresholds.disk_pct,
    cpu: server.alerts.cpu_pct ?? thresholds.cpu_pct,
  };
  const kind = stateKind(status?.state);
  const root = m?.disks.find((d) => d.mount === "/") ?? m?.disks[0];
  const accent = server.color ?? undefined;
  const throttle = m?.throttling;
  const links = server.links
    .map((l) => ({ ...l, href: pickUrl(l, context, server.network_aware) }))
    .filter((l) => l.href);

  return (
    <article
      className="card p-3.5 flex flex-col gap-3 hover:border-border-strong transition-colors"
      style={accent ? { borderTopColor: accent, borderTopWidth: 2 } : undefined}
      aria-label={server.name}
    >
      <header className="flex items-start gap-2">
        <button className="min-w-0 flex-1 text-left" onClick={onOpen}>
          <div className="flex items-center gap-2">
            <StatusDot kind={kind} label={stateLabel(status?.state)} />
            {server.icon && <span>{server.icon}</span>}
            <h3 className="font-semibold truncate">{server.name}</h3>
          </div>
          <div className="mono text-[11.5px] text-muted mt-0.5 truncate">
            {server.user}@{status?.address ?? server.addresses[0]?.host}
            {server.port !== 22 ? `:${server.port}` : ""}
            {status?.address_type && (
              <span className="text-faint">
                {" "}
                · {t("card.via", { type: t(`address.${status.address_type}` as TKey) })}
              </span>
            )}
          </div>
        </button>
        <div className="flex flex-col items-end gap-1">
          <StatusBadge kind={kind} label={stateLabel(status?.state)} />
          <div className="flex gap-1.5 text-[10px] mono text-muted" aria-label="reachability">
            {(
              [
                ["tier.icmp", status?.icmp_ok, status?.icmp_ms ? fmtMs(status.icmp_ms) : null],
                ["tier.tcp", status?.tcp_ok, null],
                ["tier.ssh", status?.ssh_ok, null],
              ] as const
            ).map(([key, ok, extraText]) => (
              <span key={key} className="flex items-center gap-0.5" title={t(key)}>
                <StatusDot
                  kind={tierKind(ok)}
                  label={`${t(key)}: ${ok ? "ok" : ok === false ? "fail" : "?"}`}
                />
                {t(key).split(" ")[0]}
                {extraText && <span className="text-faint">{extraText}</span>}
              </span>
            ))}
          </div>
        </div>
      </header>

      {status?.state === "requires_vpn" ? (
        <div className="flex items-center gap-2 text-[12px] text-muted">
          <span>◆ {stateLabel("requires_vpn")}</span>
          {onStartVpn && (
            <button className="btn btn-primary ml-auto" onClick={onStartVpn}>
              {t("wg.start")}
            </button>
          )}
        </div>
      ) : !m ? (
        <div className="text-[12px] text-faint">
          {status?.ssh_error ? `■ ${errorMessage(status.ssh_error)}` : t("card.waiting")}
        </div>
      ) : (
        <>
          <div className="grid grid-cols-4 gap-3">
            <Metric
              label={t("metric.cpu")}
              value={fmtPct(m.cpu_pct)}
              cls={levelClass(m.cpu_pct, th.cpu)}
              spark={sparks?.cpu}
              range={[0, 100]}
            />
            <Metric
              label={t("metric.ram")}
              value={fmtPct(m.memory?.pct)}
              cls={levelClass(m.memory?.pct, th.ram)}
              spark={sparks?.mem}
              range={[0, 100]}
              color="#a78bfa"
            />
            <Metric
              label={t("metric.temp")}
              value={fmtTemp(m.temperature_c)}
              cls={levelClass(m.temperature_c, th.temp)}
              spark={sparks?.temp}
              color="#f59e0b"
            />
            <Metric
              label={t("metric.disk")}
              value={fmtPct(root?.pct)}
              cls={levelClass(root?.pct, th.disk)}
              spark={sparks?.disk_root}
              range={[0, 100]}
              color="#34d399"
            />
          </div>
          <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11.5px] mono text-muted">
            <span title={t("metric.net")}>
              ↓ {fmtRate(m.network?.rx_bps)} ↑ {fmtRate(m.network?.tx_bps)}
            </span>
            {m.memory && (
              <span>
                {fmtBytes(m.memory.used)} / {fmtBytes(m.memory.total)}
              </span>
            )}
          </div>
          {throttle && (throttle.raw & 0xf000f) !== 0 ? (
            <div
              className={`text-[11.5px] ${(throttle.raw & 0xf) !== 0 ? "text-err" : "text-warn"}`}
              role="alert"
            >
              ▲ {(throttle.raw & 0xf) !== 0 ? t("card.throttled") : t("card.throttledPast")}
            </div>
          ) : null}
          {m.docker && (
            <div className="text-[11.5px] mono">
              <span className="text-muted">🐳 </span>
              {m.docker.error ? (
                <span className="text-warn">{t("card.dockerError")}</span>
              ) : (
                <span className={m.docker.unhealthy > 0 ? "text-warn" : "text-fg/85"}>
                  {t("card.docker", {
                    running: m.docker.running,
                    unhealthy: m.docker.unhealthy,
                    stopped: m.docker.stopped,
                  })}
                </span>
              )}
            </div>
          )}
          {m.wireguard && (
            <div className="text-[11.5px] mono">
              <span className="text-muted">🔑 </span>
              {m.wireguard.error ? (
                <span className="text-warn">{t("card.wgError")}</span>
              ) : (
                <span className="text-fg/85">
                  {t("card.wg", { active: m.wireguard.active, total: m.wireguard.peers.length })}
                </span>
              )}
            </div>
          )}
        </>
      )}

      {extra}

      {links.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {links.map((l) => (
            <button
              key={l.name}
              className="btn px-2 py-1 text-[11.5px]"
              onClick={() => {
                if (l.href)
                  void openUrl(l.href).catch((error) =>
                    useUi.getState().toast("error", errorMessage(error)),
                  );
              }}
              title={l.href ?? ""}
            >
              {l.icon && <span>{l.icon}</span>}
              {l.name}
            </button>
          ))}
        </div>
      )}

      <footer className="flex items-center gap-1.5 pt-1 border-t border-border -mx-3.5 px-3.5 -mb-1">
        {actions}
        <span className="ml-auto text-[10.5px] text-faint mono">
          {status?.last_poll
            ? t("card.lastPoll", { ago: fmtAgo((now - status.last_poll) / 1000) })
            : ""}
        </span>
        <button
          className="btn btn-ghost px-1.5"
          onClick={onRefresh}
          title={t("card.refresh")}
          aria-label={t("card.refresh")}
        >
          ⟳
        </button>
      </footer>
    </article>
  );
}
