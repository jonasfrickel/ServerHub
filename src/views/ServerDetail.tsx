import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Chart } from "../components/Chart";
import { StatusBadge, StatusDot } from "../components/Status";
import { ServerActions } from "../components/ServerActions";
import { HttpTable } from "../components/HttpChips";
import { t, type TKey } from "../i18n";
import { confirm } from "../lib/confirm";
import { withConnect } from "../lib/connect";
import { fmtAgo, fmtBytes, fmtMs, fmtPct, fmtRate, fmtTime, fmtUptime } from "../lib/format";
import { api, errorMessage } from "../lib/ipc";
import { levelClass, stateKind, stateLabel, tierKind } from "../lib/serverState";
import { useConfig, useServer } from "../store/config";
import { useServerMetrics, useServerStatus } from "../store/status";
import { useUi } from "../store/ui";
import type { Series } from "../types/generated/Series";
import type { Container } from "../types/generated/Container";
import { useNow } from "../lib/hooks";

const RANGES = [
  { label: "1 h", s: 3600 },
  { label: "6 h", s: 6 * 3600 },
  { label: "24 h", s: 24 * 3600 },
] as const;

const HIST_METRICS = ["cpu", "mem", "temp", "disk_root", "net_rx", "net_tx", "latency"];

function Section({
  title,
  children,
  right,
}: {
  title: string;
  children: React.ReactNode;
  right?: React.ReactNode;
}) {
  return (
    <section className="card">
      <div className="px-3 py-2 border-b border-border flex items-center">
        <h2 className="text-[12px] font-semibold">{title}</h2>
        <div className="ml-auto">{right}</div>
      </div>
      <div className="p-3 overflow-auto">{children}</div>
    </section>
  );
}

function useHistory(serverId: string, rangeS: number, tick: unknown) {
  const [series, setSeries] = useState<Record<string, Series>>({});
  useEffect(() => {
    let alive = true;
    invoke<Series[]>("get_history", { serverId, metrics: HIST_METRICS, rangeS })
      .then((list) => alive && setSeries(Object.fromEntries(list.map((s) => [s.metric, s]))))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [serverId, rangeS, tick]);
  return series;
}

type SortKey = "name" | "state" | "health" | "image";

function ContainerTable({ containers }: { containers: Container[] }) {
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "name", asc: true });
  const rows = useMemo(() => {
    const f = filter.toLowerCase();
    return containers
      .filter((c) => !f || c.name.toLowerCase().includes(f) || c.image.toLowerCase().includes(f))
      .sort((a, b) => {
        const r = String(a[sort.key]).localeCompare(String(b[sort.key]));
        return sort.asc ? r : -r;
      });
  }, [containers, filter, sort]);
  const th = (key: SortKey, label: string) => (
    <th className="py-1 pr-3 font-medium">
      <button onClick={() => setSort({ key, asc: sort.key === key ? !sort.asc : true })}>
        {label} {sort.key === key ? (sort.asc ? "▲" : "▼") : ""}
      </button>
    </th>
  );
  return (
    <>
      <input
        className="input mb-2 w-60"
        placeholder={t("detail.filter")}
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
      />
      <table className="w-full text-[12px]">
        <thead className="text-left text-muted">
          <tr>
            {th("name", t("detail.name"))}
            {th("image", t("detail.image"))}
            {th("state", t("detail.state"))}
            <th className="py-1 pr-3 font-medium">{t("detail.status")}</th>
            {th("health", t("detail.health"))}
          </tr>
        </thead>
        <tbody>
          {rows.map((c) => (
            <tr key={c.id} className="border-t border-border">
              <td className="py-1 pr-3 font-medium">{c.name}</td>
              <td className="py-1 pr-3 mono text-muted truncate max-w-[260px]">{c.image}</td>
              <td className="py-1 pr-3">
                <StatusDot
                  kind={c.state === "running" ? "ok" : c.exit_code ? "err" : "unknown"}
                  label={c.state}
                />{" "}
                {c.state}
              </td>
              <td className="py-1 pr-3 mono text-muted">{c.status}</td>
              <td
                className={`py-1 pr-3 ${
                  c.health === "unhealthy"
                    ? "text-err"
                    : c.health === "healthy"
                      ? "text-ok"
                      : "text-muted"
                }`}
              >
                {c.health === "none" ? "–" : c.health}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}

export function ServerDetailView({ id }: { id: string }) {
  const server = useServer(id);
  const status = useServerStatus(id);
  const m = useServerMetrics(id);
  const thresholds = useConfig((s) => s.view?.config.settings.thresholds);
  const { openServerForm, toast } = useUi();
  const [range, setRange] = useState<number>(3600);
  const [busy, setBusy] = useState(false);
  const now = useNow();
  const history = useHistory(id, range, m?.ts);

  const test = useCallback(async () => {
    setBusy(true);
    try {
      const r = await withConnect(id, () => api.testConnection(id));
      toast(
        "success",
        t("conn.testOk", { target: `${r.user}@${r.host}:${r.port}`, remote: r.remote }),
      );
      await invoke("refresh_server", { serverId: id, force: false });
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  }, [id, toast]);

  if (!server || !thresholds) return null;

  const s = (k: string) => history[k];
  const tsOf = (k: string) => s(k)?.ts ?? [];
  const caps = status?.capabilities;

  async function clearHistory() {
    if (!server) return;
    const ok = await confirm({
      title: t("detail.clearHistoryTitle"),
      body: t("detail.clearHistoryBody", { name: server.name }),
      danger: true,
      confirmLabel: t("common.delete"),
    });
    if (ok)
      await invoke("clear_history", { serverId: id }).catch((e) => toast("error", errorMessage(e)));
  }

  return (
    <div className="h-full overflow-auto p-5 space-y-4">
      <div className="flex items-start gap-3 flex-wrap">
        <div>
          <h1 className="text-lg font-semibold flex items-center gap-2">
            {server.icon} {server.name}
            <StatusBadge kind={stateKind(status?.state)} label={stateLabel(status?.state)} />
          </h1>
          <div className="mono text-muted text-[12px] mt-0.5">
            {server.user}@{status?.address ?? server.addresses[0]?.host}:{server.port}
            {status?.address_type && ` · ${t(`address.${status.address_type}` as TKey)}`}
            {status?.last_poll
              ? ` · ${t("card.lastPoll", { ago: fmtAgo((now - status.last_poll) / 1000) })}`
              : ""}
          </div>
          <div className="flex gap-3 mt-1 text-[11.5px] mono">
            <span>
              <StatusDot kind={tierKind(status?.icmp_ok)} label="icmp" /> {t("tier.icmp")}{" "}
              {fmtMs(status?.icmp_ms)}
            </span>
            <span>
              <StatusDot kind={tierKind(status?.tcp_ok)} label="tcp" /> {t("tier.tcp")}
            </span>
            <span>
              <StatusDot kind={tierKind(status?.ssh_ok)} label="ssh" /> {t("tier.ssh")}
            </span>
          </div>
        </div>
        <div className="ml-auto flex gap-2 flex-wrap">
          <ServerActions server={server} />
          <button className="btn" onClick={test} disabled={busy}>
            {t("conn.test")}
          </button>
          <button
            className="btn"
            onClick={() => void invoke("refresh_server", { serverId: id, force: true })}
          >
            ⟳ {t("card.refresh")}
          </button>
          <button className="btn" onClick={() => openServerForm(id)}>
            {t("detail.edit")}
          </button>
        </div>
      </div>

      {status?.ssh_error && !status.ssh_ok && (
        <div className="rounded-md border border-err/50 bg-err/10 px-3 py-2 text-[12px] flex items-center gap-2">
          <span className="text-err">
            ■ {t("detail.sshError", { message: errorMessage(status.ssh_error) })}
          </span>
          {[
            "auth_failed",
            "host_key_unknown",
            "host_key_mismatch",
            "passphrase_required",
            "password_required",
          ].includes(status.ssh_error.kind) && (
            <button className="btn ml-auto" onClick={test}>
              {t("detail.retryLogin")}
            </button>
          )}
        </div>
      )}

      {(server.collectors.includes("system") || server.collectors.includes("updates")) && (
        <dl
          aria-label={t("detail.system")}
          className="grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-x-5 gap-y-3 py-3 border-y border-border text-[12px]"
        >
          {server.collectors.includes("system") && (
            <>
              <div>
                <dt className="text-muted">{t("metric.uptime")}</dt>
                <dd className="mono mt-1">{fmtUptime(m?.uptime_s)}</dd>
              </div>
              <div>
                <dt className="text-muted">{t("metric.loadAverage")}</dt>
                <dd className="mono mt-1">
                  {m?.load_average
                    ? [m.load_average.one, m.load_average.five, m.load_average.fifteen]
                        .map((value) => value.toFixed(2))
                        .join(" / ")
                    : "–"}
                </dd>
              </div>
            </>
          )}
          {server.collectors.includes("updates") && (
            <>
              <div>
                <dt className="text-muted">{t("metric.securityUpdates")}</dt>
                <dd className={`mono mt-1 ${m?.security_updates?.security ? "text-warn" : ""}`}>
                  {m?.security_updates
                    ? t("metric.updatesCount", {
                        security: m.security_updates.security,
                        total: m.security_updates.total,
                      })
                    : t("detail.noData")}
                </dd>
              </div>
              <div>
                <dt className="text-muted">{t("metric.updatesAsOf")}</dt>
                <dd className="mono mt-1">
                  {m?.security_updates?.updated_at ? fmtTime(m.security_updates.updated_at) : "–"}
                </dd>
              </div>
            </>
          )}
        </dl>
      )}

      <div className="flex items-center gap-2">
        <span className="label mb-0">{t("detail.range")}</span>
        {RANGES.map((r) => (
          <button
            key={r.s}
            className={`btn px-2 py-0.5 ${range === r.s ? "btn-primary" : ""}`}
            onClick={() => setRange(r.s)}
          >
            {r.label}
          </button>
        ))}
        <button className="btn btn-ghost ml-auto text-faint" onClick={clearHistory}>
          {t("detail.clearHistory")}
        </button>
      </div>

      <div className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(420px,1fr))]">
        <Chart
          title={t("chart.cpu")}
          ts={tsOf("cpu")}
          series={[{ label: "CPU", color: "#22d3ee", values: s("cpu")?.values ?? [] }]}
          range={[0, 100]}
        />
        <Chart
          title={t("chart.mem")}
          ts={tsOf("mem")}
          series={[{ label: "RAM", color: "#a78bfa", values: s("mem")?.values ?? [] }]}
          range={[0, 100]}
        />
        <Chart
          title={t("chart.temp")}
          ts={tsOf("temp")}
          series={[{ label: "°C", color: "#f59e0b", values: s("temp")?.values ?? [] }]}
        />
        <Chart
          title={t("chart.net")}
          ts={tsOf("net_rx")}
          series={[
            { label: "rx", color: "#22d3ee", values: s("net_rx")?.values ?? [] },
            { label: "tx", color: "#f472b6", values: s("net_tx")?.values ?? [] },
          ]}
          format={(v) => fmtBytes(v, 0)}
        />
        <Chart
          title={t("chart.disk_root")}
          ts={tsOf("disk_root")}
          series={[{ label: "/", color: "#34d399", values: s("disk_root")?.values ?? [] }]}
          range={[0, 100]}
        />
        <Chart
          title={t("chart.latency")}
          ts={tsOf("latency")}
          series={[{ label: "ms", color: "#9aa3ad", values: s("latency")?.values ?? [] }]}
          format={(v) => v.toFixed(1)}
        />
      </div>

      <HttpTable serverId={id} />

      <Section title={t("detail.disks")}>
        {m?.disks.length ? (
          <table className="w-full text-[12px]">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-1 pr-3 font-medium">{t("detail.mount")}</th>
                <th className="py-1 pr-3 font-medium">{t("detail.fs")}</th>
                <th className="py-1 pr-3 font-medium">{t("detail.used")}</th>
                <th className="py-1 pr-3 font-medium">{t("detail.total")}</th>
                <th className="py-1 pr-3 font-medium w-1/3">%</th>
              </tr>
            </thead>
            <tbody>
              {m.disks.map((d) => (
                <tr key={d.mount} className="border-t border-border">
                  <td className="py-1 pr-3 mono">{d.mount}</td>
                  <td className="py-1 pr-3 mono text-muted">{d.filesystem}</td>
                  <td className="py-1 pr-3 mono">{fmtBytes(d.used)}</td>
                  <td className="py-1 pr-3 mono text-muted">{fmtBytes(d.total)}</td>
                  <td className="py-1 pr-3">
                    <div className="flex items-center gap-2">
                      <div className="h-1.5 flex-1 bg-surface-2 rounded">
                        <div
                          className={`h-full rounded ${d.pct >= (server.alerts.disk_pct ?? thresholds.disk_pct) ? "bg-err" : "bg-accent"}`}
                          style={{ width: `${Math.min(100, d.pct)}%` }}
                        />
                      </div>
                      <span
                        className={`mono ${levelClass(d.pct, server.alerts.disk_pct ?? thresholds.disk_pct)}`}
                      >
                        {fmtPct(d.pct)}
                      </span>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="text-faint text-[12px]">{t("detail.noData")}</p>
        )}
        {m?.network && (
          <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1 text-[11.5px] mono text-muted">
            {m.network.interfaces.map((i) => (
              <span key={i.name}>
                {i.name}: ↓ {fmtRate(i.rx_bps)} ↑ {fmtRate(i.tx_bps)}
              </span>
            ))}
          </div>
        )}
      </Section>

      {m?.docker && (
        <Section title={t("detail.containers")}>
          {m.docker.error ? (
            <p className="text-warn text-[12px]">{m.docker.error}</p>
          ) : (
            <ContainerTable containers={m.docker.containers} />
          )}
        </Section>
      )}

      {m?.wireguard && (
        <Section title={t("detail.peers")}>
          {m.wireguard.error ? (
            <p className="text-warn text-[12px]">{m.wireguard.error}</p>
          ) : (
            <table className="w-full text-[12px]">
              <thead className="text-left text-muted">
                <tr>
                  <th className="py-1 pr-3 font-medium">{t("detail.peer")}</th>
                  <th className="py-1 pr-3 font-medium">{t("detail.allowedIps")}</th>
                  <th className="py-1 pr-3 font-medium">{t("detail.endpoint")}</th>
                  <th className="py-1 pr-3 font-medium">{t("detail.handshake")}</th>
                  <th className="py-1 pr-3 font-medium">{t("detail.transfer")}</th>
                </tr>
              </thead>
              <tbody>
                {m.wireguard.peers.map((p) => {
                  const active = p.handshake_ago_s !== null && p.handshake_ago_s < 180;
                  return (
                    <tr key={p.public_key + p.allowed_ips} className="border-t border-border">
                      <td className="py-1 pr-3 mono">
                        <StatusDot
                          kind={active ? "ok" : "unknown"}
                          label={active ? "active" : "idle"}
                        />{" "}
                        {p.public_key}
                      </td>
                      <td className="py-1 pr-3 mono text-muted">{p.allowed_ips}</td>
                      <td className="py-1 pr-3 mono text-muted">{p.endpoint ?? "–"}</td>
                      <td className="py-1 pr-3 mono">{fmtAgo(p.handshake_ago_s)}</td>
                      <td className="py-1 pr-3 mono text-muted">
                        {fmtBytes(p.rx)} / {fmtBytes(p.tx)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </Section>
      )}

      <Section title={t("detail.capabilities")}>
        {caps ? (
          <>
            <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1 text-[12px]">
              <dt className="text-muted">{t("cap.user")}</dt>
              <dd className="mono">{caps.user}</dd>
              <dt className="text-muted">{t("cap.uname")}</dt>
              <dd className="mono">{caps.uname}</dd>
              <dt className="text-muted">{t("cap.vcgencmd")}</dt>
              <dd className="mono">{caps.vcgencmd ? t("access.yes") : t("access.no")}</dd>
              <dt className="text-muted">{t("cap.thermal")}</dt>
              <dd className="mono">{caps.thermal_zones}</dd>
              <dt className="text-muted">{t("cap.docker")}</dt>
              <dd className="mono">{t(`access.${caps.docker}` as TKey)}</dd>
              <dt className="text-muted">{t("cap.sudo")}</dt>
              <dd className="mono">{caps.sudo_n ? t("access.yes") : t("access.no")}</dd>
              <dt className="text-muted">{t("cap.wgEasy")}</dt>
              <dd className="mono">{caps.wg_easy ? t("access.yes") : t("access.no")}</dd>
              <dt className="text-muted">{t("cap.wg")}</dt>
              <dd className="mono">{t(`access.${caps.wg}` as TKey)}</dd>
            </dl>
            {status?.hints.map((h) => (
              <div key={h.key} className="mt-2 text-[12px] text-warn">
                ▲ {t(`collector.${h.collector}` as TKey)}: {t(h.key as TKey)}
                {h.command && (
                  <code className="ml-2 mono bg-bg border border-border rounded px-1.5 py-0.5 text-fg select-text">
                    {h.command}
                  </code>
                )}
              </div>
            ))}
          </>
        ) : (
          <p className="text-faint text-[12px]">{t("detail.noData")}</p>
        )}
      </Section>
    </div>
  );
}
