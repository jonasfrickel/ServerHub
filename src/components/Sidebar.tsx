import { useMemo } from "react";
import { t } from "../i18n";
import { api, errorMessage } from "../lib/ipc";
import { swapped } from "../lib/util";
import { useServers } from "../store/config";
import { useUi, type View } from "../store/ui";
import type { ServerConfig } from "../types/generated/ServerConfig";
import { ServerStatusDot, ContextBadge, WireguardToggle } from "./SidebarStatus";

function NavItem({
  active,
  onClick,
  children,
  shortcut,
}: {
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
  shortcut?: string;
}) {
  return (
    <button
      onClick={onClick}
      className={`w-full flex items-center gap-2 px-2.5 py-1.5 rounded-md text-left text-[12.5px] transition-colors ${
        active ? "bg-accent/15 text-accent" : "text-fg/85 hover:bg-surface-2"
      }`}
    >
      <span className="flex-1 truncate">{children}</span>
      {shortcut && <span className="text-[10px] text-faint mono">{shortcut}</span>}
    </button>
  );
}

function groupServers(servers: ServerConfig[]): [string, ServerConfig[]][] {
  const groups = new Map<string, ServerConfig[]>();
  for (const s of servers) {
    const g = s.group ?? "";
    groups.set(g, [...(groups.get(g) ?? []), s]);
  }
  return [...groups.entries()];
}

export function Sidebar({
  onServerDoubleClick,
}: {
  onServerDoubleClick: (s: ServerConfig) => void;
}) {
  const servers = useServers();
  const { view, navigate, openServerForm, setSshImportOpen, toast } = useUi();
  const groups = useMemo(() => groupServers(servers), [servers]);
  const is = (v: View["kind"], id?: string) =>
    view.kind === v && (id === undefined || ("id" in view && view.id === id));

  async function move(id: string, delta: number) {
    const ids = servers.map((s) => s.id);
    const i = ids.indexOf(id);
    const j = i + delta;
    if (j < 0 || j >= ids.length) return;
    try {
      await api.reorderServers(swapped(ids, i, j));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  return (
    <aside className="w-60 shrink-0 bg-surface border-r border-border flex flex-col">
      <div className="drag-region h-11 shrink-0" />
      <div className="px-3 pb-2 flex items-center gap-2">
        <span className="mono text-accent font-semibold tracking-tight">❯ {t("app.name")}</span>
        <span className="ml-auto">
          <ContextBadge />
        </span>
      </div>
      <nav className="px-2 space-y-0.5">
        <NavItem active={is("dashboard")} onClick={() => navigate({ kind: "dashboard" })}>
          {t("nav.dashboard")}
        </NavItem>
        <NavItem active={is("links")} onClick={() => navigate({ kind: "links" })}>
          {t("links.title")}
        </NavItem>
        <NavItem
          active={is("terminals")}
          onClick={() => navigate({ kind: "terminals" })}
          shortcut="⌘T"
        >
          {t("nav.terminals")}
        </NavItem>
      </nav>

      <div className="mt-4 px-3 flex items-center justify-between">
        <span className="label mb-0">{t("nav.servers")}</span>
        <button
          className="btn btn-ghost px-1.5 py-0 text-accent"
          onClick={() => openServerForm(null)}
          title={t("nav.addServer")}
          aria-label={t("nav.addServer")}
        >
          +
        </button>
      </div>
      <div className="flex-1 overflow-auto px-2 mt-1 pb-2">
        {groups.map(([group, list]) => (
          <div key={group} className="mb-2">
            {group && (
              <div className="px-2.5 pt-2 pb-1 text-[10.5px] text-faint uppercase">{group}</div>
            )}
            {list.map((s) => (
              <div
                key={s.id}
                className={`group flex items-center rounded-md ${
                  is("server", s.id) ? "bg-accent/15" : "hover:bg-surface-2"
                }`}
              >
                <button
                  className={`flex-1 min-w-0 flex items-center gap-2 px-2.5 py-1.5 text-left text-[12.5px] ${
                    is("server", s.id) ? "text-accent" : "text-fg/85"
                  }`}
                  onClick={() => navigate({ kind: "server", id: s.id })}
                  onDoubleClick={() => onServerDoubleClick(s)}
                >
                  <ServerStatusDot serverId={s.id} />
                  {s.icon && <span className="text-[12px]">{s.icon}</span>}
                  <span className="truncate">{s.name}</span>
                </button>
                <div className="hidden group-hover:flex pr-1">
                  <button
                    className="text-faint hover:text-fg px-1 text-[10px]"
                    onClick={() => move(s.id, -1)}
                    aria-label={t("common.moveUp")}
                  >
                    ▲
                  </button>
                  <button
                    className="text-faint hover:text-fg px-1 text-[10px]"
                    onClick={() => move(s.id, 1)}
                    aria-label={t("common.moveDown")}
                  >
                    ▼
                  </button>
                </div>
              </div>
            ))}
          </div>
        ))}
        <button
          className="w-full text-left px-2.5 py-1.5 text-[12px] text-muted hover:text-fg"
          onClick={() => setSshImportOpen(true)}
        >
          ↓ {t("nav.importSsh")}
        </button>
      </div>

      <div className="border-t border-border p-2 space-y-0.5">
        <WireguardToggle />
        <NavItem active={is("alerts")} onClick={() => navigate({ kind: "alerts" })}>
          {t("nav.alerts")}
        </NavItem>
        <NavItem active={is("audit")} onClick={() => navigate({ kind: "audit" })}>
          {t("nav.audit")}
        </NavItem>
        <NavItem
          active={is("settings")}
          onClick={() => navigate({ kind: "settings" })}
          shortcut="⌘,"
        >
          {t("nav.settings")}
        </NavItem>
      </div>
    </aside>
  );
}
