import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowUpRight,
  Cable,
  ChevronRight,
  FolderOpen,
  LayoutDashboard,
  Link,
  Plus,
  RefreshCw,
  Search,
  Server,
  Settings,
  Shield,
  ShieldCheck,
  TerminalSquare,
  Unplug,
  X,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import { errorMessage, on } from "../lib/ipc";
import { fuzzyFilter } from "../lib/fuzzy";
import { collectLinks, pickUrl } from "../lib/links";
import { useConfig } from "../store/config";
import { useStatus } from "../store/status";
import { t, useLocale } from "../i18n";
import { stateKind, stateLabel } from "../lib/serverState";
import { StatusDot } from "../components/Status";
import { fmtPct } from "../lib/format";
import appIcon from "../../src-tauri/icons/32x32.png";
import type { ServerConfig } from "../types/generated/ServerConfig";
import type { ServerStatus } from "../types/generated/ServerStatus";
import type { ContextUpdate } from "../types/generated/ContextUpdate";
import type { MetricsUpdate } from "../types/generated/MetricsUpdate";
import type { MonitorSnapshot } from "../types/generated/MonitorSnapshot";
import type { Link as WebLink } from "../types/generated/Link";

export interface LauncherItem {
  id: string;
  title: string;
  subtitle: string;
  icon: ReactNode;
  serverId?: string;
  disabled?: boolean;
  type: "server" | "link" | "command";
  run: (secondary: boolean) => Promise<void>;
}

/** Pure mapping so fuzzy search and link context can be tested. */
function buildItems(
  servers: ServerConfig[],
  context: import("../types/generated/NetworkContext").NetworkContext,
  action: (type: string, id?: string) => Promise<void>,
  statuses: Record<string, ServerStatus>,
  tunnel: ContextUpdate["tunnel"],
  generalLinks: WebLink[],
): LauncherItem[] {
  const items: LauncherItem[] = [];
  for (const s of servers) {
    items.push({
      id: `server:${s.id}`,
      title: s.name,
      subtitle: t("launcher.serverSubtitle", {
        user: s.user,
        host: statuses[s.id]?.address ?? s.addresses[0]?.host ?? "",
      }),
      icon: s.icon ?? <Server size={18} />,
      serverId: s.id,
      type: "server",
      run: (secondary) => action(secondary ? "external" : "terminal", s.id),
    });
    items.push({
      id: `sftp:${s.id}`,
      title: `${s.name} / SFTP`,
      subtitle: t("launcher.browseFiles"),
      icon: <FolderOpen size={18} />,
      type: "server",
      run: () => action("sftp", s.id),
    });
    items.push({
      id: `detail:${s.id}`,
      title: `${s.name} / Dashboard`,
      subtitle: t("launcher.serverDetails"),
      icon: <LayoutDashboard size={18} />,
      type: "server",
      run: () => action("detail", s.id),
    });
  }
  for (const record of collectLinks({ servers, links: generalLinks })) {
    const url = pickUrl(record.link, context, record.networkAware);
    items.push({
      id: `link:${record.key}`,
      title: record.link.name,
      subtitle: `${record.serverName ?? t("links.general")} · ${url ?? t("links.unavailable")}`,
      icon: record.link.icon ?? <Link size={18} />,
      type: "link",
      disabled: !url,
      run: async () => {
        if (url) await openUrl(url);
      },
    });
  }
  for (const [id, title, icon] of [
    [
      tunnel === "up" ? "vpn-disconnect" : "vpn-connect",
      t(tunnel === "up" ? "launcher.disconnectVpn" : "launcher.connectVpn"),
      <Shield size={18} />,
    ],
    ["refresh", t("launcher.refreshAll"), <RefreshCw size={18} />],
    ["settings", t("launcher.settings"), <Settings size={18} />],
    ["links", t("links.manage"), <Link size={18} />],
  ] satisfies [string, string, ReactNode][]) {
    items.push({
      id: `cmd:${id}`,
      title,
      subtitle: "ServerHub",
      icon,
      type: "command",
      run: () => action(id),
    });
  }
  return items;
}

export function LauncherView({
  presentation = "launcher",
}: { presentation?: "launcher" | "tray" } = {}) {
  useLocale();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [error, setError] = useState("");
  const [filter, setFilter] = useState<"all" | "link" | "command">("all");
  const [busy, setBusy] = useState("");
  const running = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  const selectedRow = useRef<HTMLButtonElement>(null);
  const config = useConfig((s) => s.view?.config);
  const context = useStatus((s) => s.context);
  const statuses = useStatus((s) => s.statuses);
  const metrics = useStatus((s) => s.metrics);

  useEffect(() => {
    let alive = true;
    const { load, subscribe } = useConfig.getState();
    void load();
    const configUnlisten = subscribe();
    const snapshot = () =>
      invoke<MonitorSnapshot>("monitor_snapshot")
        .then((value) => {
          if (alive)
            useStatus.setState({
              context: value.context,
              statuses: Object.fromEntries(
                value.statuses.map((status) => [status.server_id, status]),
              ),
              metrics: Object.fromEntries(
                value.metrics.map((item) => [item.server_id, item.metrics]),
              ),
            });
        })
        .catch((error) => {
          if (alive) setError(errorMessage(error));
        });
    const liveUnlisten = Promise.all([
      on<ContextUpdate>("context:update", (value) => useStatus.setState({ context: value })),
      on<ServerStatus>("status:update", (value) =>
        useStatus.setState((state) => ({
          statuses: { ...state.statuses, [value.server_id]: value },
        })),
      ),
      on<MetricsUpdate>("metrics:update", (value) =>
        useStatus.setState((state) => ({
          metrics: { ...state.metrics, [value.server_id]: value.metrics },
        })),
      ),
    ]);
    void snapshot();
    const unlisten = on("launcher:focus", () => {
      setQuery("");
      setIndex(0);
      setFilter("all");
      setError("");
      void snapshot();
      input.current?.focus();
    });
    return () => {
      alive = false;
      void configUnlisten.then((fn) => fn());
      void unlisten.then((fn) => fn());
      void liveUnlisten.then((listeners) => listeners.forEach((stop) => stop()));
    };
  }, []);

  const action = async (type: string, id?: string) => {
    if (type === "refresh") {
      await invoke("refresh_all");
      return;
    }
    await emit("launcher:action", { type, id });
    await getCurrentWindow().hide();
  };
  const items = buildItems(
    config?.servers ?? [],
    context.context,
    action,
    statuses,
    context.tunnel,
    config?.links ?? [],
  );
  const results = fuzzyFilter(
    items.filter(
      (item) =>
        (filter === "all" || item.type === filter) &&
        (query.trim() !== "" || !item.id.startsWith("cmd:vpn-")) &&
        (query.trim() !== "" || filter !== "all" || !!item.serverId),
    ),
    query,
    (item) => `${item.title} ${item.subtitle}`,
  ).slice(0, 24);
  const activeIndex = Math.max(0, Math.min(index, results.length - 1));
  const connected = context.tunnel === "up";
  const vpnAction = items.find(
    (item) => item.id === `cmd:${connected ? "vpn-disconnect" : "vpn-connect"}`,
  );

  useEffect(() => {
    selectedRow.current?.scrollIntoView?.({ block: "nearest" });
  }, [activeIndex, query, filter]);

  async function executeItem(entry: LauncherItem | undefined, secondary = false) {
    if (!entry || entry.disabled || running.current) return;
    running.current = true;
    setBusy(entry.id);
    setError("");
    try {
      await entry.run(secondary);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      running.current = false;
      setBusy("");
    }
  }

  return (
    <div className={`hub-panel hub-panel-${presentation}`}>
      <header data-tauri-drag-region className="hub-header">
        <img className="hub-logo" src={appIcon} alt="" width={38} height={38} />
        <div className="hub-brand" data-tauri-drag-region>
          <strong>ServerHub</strong>
          <span>
            <Cable size={11} />
            {t(`launcher.network.${context.context}`)}
          </span>
        </div>
        <div className="hub-header-actions">
          <button
            className="hub-icon-button"
            title={t("launcher.refreshAll")}
            aria-label={t("launcher.refreshAll")}
            disabled={!!busy}
            onClick={() => void executeItem(items.find((item) => item.id === "cmd:refresh"))}
          >
            <RefreshCw size={15} className={busy === "cmd:refresh" ? "animate-spin" : ""} />
          </button>
          <button
            className="hub-icon-button"
            title={t("launcher.settings")}
            aria-label={t("launcher.settings")}
            onClick={() => void executeItem(items.find((item) => item.id === "cmd:settings"))}
          >
            <Settings size={15} />
          </button>
          <button
            className="hub-icon-button"
            title={t("launcher.close")}
            aria-label={t("launcher.close")}
            onClick={() => void getCurrentWindow().hide()}
          >
            <X size={15} />
          </button>
        </div>
      </header>
      <section
        aria-label={t("launcher.vpn")}
        className={`hub-vpn ${connected ? "is-connected" : ""}`}
      >
        {connected ? (
          <ShieldCheck size={24} className="hub-vpn-symbol" />
        ) : (
          <Shield size={24} className="hub-vpn-symbol" />
        )}
        <div className="min-w-0 flex-1">
          <span className="hub-vpn-title">WireGuard VPN</span>
          <span role="status" className="hub-vpn-state">
            {t(
              context.tunnel === "unknown"
                ? "launcher.vpnUnknown"
                : connected
                  ? "launcher.vpnConnected"
                  : "launcher.vpnDisconnected",
            )}
          </span>
        </div>
        <button
          className={`hub-vpn-button ${connected ? "" : "is-primary"}`}
          disabled={!!busy}
          onClick={() => void executeItem(vpnAction)}
        >
          {connected ? <Unplug size={14} /> : <ShieldCheck size={14} />}
          {t(connected ? "launcher.disconnectVpn" : "launcher.connectVpn")}
        </button>
      </section>
      <div className="hub-search">
        <Search size={16} />
        <input
          ref={input}
          autoFocus
          className="hub-search-input"
          aria-label={t("launcher.search")}
          placeholder={t("launcher.search")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setIndex((value) => Math.max(0, Math.min(results.length - 1, value + 1)));
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              setIndex((v) => Math.max(0, v - 1));
            }
            if (e.key === "Enter") {
              e.preventDefault();
              void executeItem(results[activeIndex], e.metaKey);
            }
            if (e.key === "Escape") void getCurrentWindow().hide();
          }}
        />
      </div>
      <nav role="tablist" aria-label={t("launcher.filters")} className="hub-tabs">
        {(["all", "link", "command"] as const).map((value) => (
          <button
            key={value}
            role="tab"
            aria-selected={filter === value}
            className={`hub-tab ${filter === value ? "is-active" : ""}`}
            onClick={() => {
              setFilter(value);
              setIndex(0);
              input.current?.focus();
            }}
          >
            {t(`launcher.filter.${value === "all" ? "server" : value}`)}
            <span className="hub-tab-count" aria-hidden="true">
              {value === "all"
                ? (config?.servers.length ?? 0)
                : items.filter((item) => item.type === value && !item.id.startsWith("cmd:vpn-"))
                    .length}
            </span>
          </button>
        ))}
      </nav>
      {error && (
        <div role="alert" className="hub-error">
          {error}
        </div>
      )}
      <div className="hub-list-heading">
        <span>
          {t(
            filter === "all"
              ? "launcher.connections"
              : filter === "link"
                ? "launcher.filter.link"
                : "launcher.filter.command",
          )}
        </span>
        {filter === "link" ? (
          <div className="flex items-center gap-1">
            <button
              className="hub-icon-button"
              title={t("links.manage")}
              aria-label={t("links.manage")}
              onClick={() =>
                void executeItem({
                  id: "links-manage",
                  title: "",
                  subtitle: "",
                  icon: null,
                  type: "command",
                  run: () => action("links"),
                })
              }
            >
              <Settings size={14} />
            </button>
            <button
              className="hub-icon-button"
              title={t("links.add")}
              aria-label={t("links.add")}
              onClick={() =>
                void executeItem({
                  id: "links-add",
                  title: "",
                  subtitle: "",
                  icon: null,
                  type: "command",
                  run: () => action("links-new"),
                })
              }
            >
              <Plus size={16} />
            </button>
          </div>
        ) : (
          <span>{t("launcher.results", { count: results.length })}</span>
        )}
      </div>
      <div className="hub-results">
        {results.map((item, i) => (
          <div
            key={item.id}
            className={`hub-result ${item.serverId ? "hub-server" : "hub-shortcut"} ${i === activeIndex ? "is-selected" : ""}`}
          >
            <button
              key={item.id}
              ref={i === activeIndex ? selectedRow : null}
              className="hub-result-primary"
              disabled={!!busy || item.disabled}
              onMouseEnter={() => setIndex(i)}
              onClick={(event) => void executeItem(item, event.metaKey)}
            >
              <span className="hub-avatar">{item.icon}</span>
              <span className="flex-1 min-w-0">
                <span className="hub-result-title">{item.title}</span>
                <span className="hub-result-subtitle">{item.subtitle}</span>
                {item.serverId && (
                  <span className="hub-metrics mono">
                    {metrics[item.serverId]?.cpu_pct != null && (
                      <span>CPU {fmtPct(metrics[item.serverId]?.cpu_pct)}</span>
                    )}
                    {metrics[item.serverId]?.memory?.pct != null && (
                      <span>RAM {fmtPct(metrics[item.serverId]?.memory?.pct)}</span>
                    )}
                    {metrics[item.serverId]?.temperature_c != null && (
                      <span>{metrics[item.serverId]?.temperature_c?.toFixed(0)} °C</span>
                    )}
                  </span>
                )}
              </span>
              {item.serverId ? (
                <span className="hub-server-status">
                  <span className={`hub-state is-${stateKind(statuses[item.serverId]?.state)}`}>
                    <StatusDot
                      kind={stateKind(statuses[item.serverId]?.state)}
                      label={stateLabel(statuses[item.serverId]?.state)}
                    />
                    {stateLabel(statuses[item.serverId]?.state)}
                  </span>
                  <span className="hub-protocol">
                    <TerminalSquare size={12} />
                    SSH
                  </span>
                </span>
              ) : item.type === "link" ? (
                <ArrowUpRight size={14} className="shrink-0 text-faint" />
              ) : (
                <ChevronRight size={14} className="shrink-0 text-faint" />
              )}
            </button>
            {item.serverId && (
              <div className="hub-server-tools">
                <button
                  className="hub-icon-button"
                  aria-label={t("launcher.filesFor", { name: item.title })}
                  title={t("launcher.filesFor", { name: item.title })}
                  disabled={!!busy}
                  onClick={() =>
                    void executeItem({ ...item, run: () => action("sftp", item.serverId) })
                  }
                >
                  <FolderOpen size={14} />
                </button>
                <button
                  className="hub-icon-button"
                  aria-label={t("launcher.detailsFor", { name: item.title })}
                  title={t("launcher.detailsFor", { name: item.title })}
                  disabled={!!busy}
                  onClick={() =>
                    void executeItem({ ...item, run: () => action("detail", item.serverId) })
                  }
                >
                  <LayoutDashboard size={14} />
                </button>
              </div>
            )}
          </div>
        ))}
        {results.length === 0 && (
          <div className="hub-empty">
            <Search size={26} />
            <p>{config ? t("launcher.noResults") : t("launcher.loading")}</p>
          </div>
        )}
      </div>
    </div>
  );
}
