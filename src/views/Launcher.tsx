import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, errorMessage, on } from "../lib/ipc";
import { fuzzyFilter } from "../lib/fuzzy";
import { pickUrl } from "../lib/links";
import { useConfig } from "../store/config";
import { useStatus } from "../store/status";
import { t } from "../i18n";
import type { ServerConfig } from "../types/generated/ServerConfig";

export interface LauncherItem {
  id: string;
  title: string;
  subtitle: string;
  icon: string;
  type: "server" | "link" | "command";
  run: (secondary: boolean) => Promise<void>;
}

/** Pure mapping so fuzzy search and link context can be tested. */
function buildItems(
  servers: ServerConfig[],
  context: import("../types/generated/NetworkContext").NetworkContext,
  action: (type: string, id?: string) => Promise<void>,
): LauncherItem[] {
  const items: LauncherItem[] = [];
  for (const s of servers) {
    items.push({
      id: `server:${s.id}`,
      title: s.name,
      subtitle: `${s.user}@${s.addresses[0]?.host ?? ""} · SSH / SFTP / details`,
      icon: s.icon ?? "⌘",
      type: "server",
      run: (secondary) => action(secondary ? "external" : "terminal", s.id),
    });
    items.push({
      id: `sftp:${s.id}`,
      title: `${s.name} / SFTP`,
      subtitle: "Browse files",
      icon: "⇅",
      type: "server",
      run: () => action("sftp", s.id),
    });
    items.push({
      id: `detail:${s.id}`,
      title: `${s.name} / Dashboard`,
      subtitle: "Open server details",
      icon: "▤",
      type: "server",
      run: () => action("detail", s.id),
    });
    for (const link of s.links) {
      const url = pickUrl(link, context, s.network_aware);
      if (!url) continue;
      items.push({
        id: `link:${s.id}:${link.name}`,
        title: link.name,
        subtitle: `${s.name} · ${url}`,
        icon: link.icon ?? "↗",
        type: "link",
        run: () => openUrl(url),
      });
    }
  }
  for (const [id, title, icon] of [
    ["wg", "WireGuard up / down", "◆"],
    ["refresh", "Refresh all servers", "⟳"],
    ["settings", "Open settings", "⚙"],
  ] satisfies [string, string, string][]) {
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

export function LauncherView() {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [error, setError] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const config = useConfig((s) => s.view?.config);
  const context = useStatus((s) => s.context.context);

  useEffect(() => {
    void api.getConfig().then((v) => useConfig.getState().set(v));
    void invoke<import("../types/generated/MonitorSnapshot").MonitorSnapshot>(
      "monitor_snapshot",
    ).then((v) => useStatus.setState({ context: v.context }));
    const unlisten = on("launcher:focus", () => {
      setQuery("");
      setIndex(0);
      input.current?.focus();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  const action = async (type: string, id?: string) => {
    await emit("launcher:action", { type, id });
    await getCurrentWindow().hide();
  };
  // Action identity changes every render, but memoizing this small list is unnecessary.
  const items = buildItems(config?.servers ?? [], context, action);
  const results = fuzzyFilter(items, query, (item) => `${item.title} ${item.subtitle}`).slice(0, 9);

  async function execute(secondary: boolean) {
    const entry = results[index];
    if (!entry) return;
    try {
      await entry.run(secondary);
    } catch (e) {
      setError(errorMessage(e));
    }
  }

  return (
    <div className="h-full bg-surface border border-border rounded-xl shadow-2xl overflow-hidden flex flex-col">
      <div className="flex items-center px-4 gap-3 border-b border-border">
        <span className="mono text-xl text-accent">❯</span>
        <input
          ref={input}
          autoFocus
          className="bg-transparent outline-none h-14 flex-1 text-base placeholder:text-faint"
          placeholder={t("launcher.search")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setIndex((v) => Math.min(results.length - 1, v + 1));
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              setIndex((v) => Math.max(0, v - 1));
            }
            if (e.key === "Enter") {
              e.preventDefault();
              void execute(e.metaKey);
            }
            if (e.key === "Escape") void getCurrentWindow().hide();
          }}
        />
        <kbd className="mono text-faint text-xs">ESC</kbd>
      </div>
      {error && <div className="p-2 text-err">{error}</div>}
      <div className="overflow-auto flex-1 p-2">
        {results.map((item, i) => (
          <button
            key={item.id}
            className={`w-full text-left flex items-center gap-3 rounded-md p-2 ${i === index ? "bg-accent/15 text-accent" : "hover:bg-surface-2"}`}
            onMouseEnter={() => setIndex(i)}
            onClick={() => void execute(false)}
          >
            <span className="w-8 text-center text-lg">{item.icon}</span>
            <span className="flex-1 min-w-0">
              <span className="block text-sm truncate">{item.title}</span>
              <span className="block text-xs text-muted truncate">{item.subtitle}</span>
            </span>
            <span className="text-faint text-[10px] uppercase">{item.type}</span>
          </button>
        ))}
        {results.length === 0 && <p className="p-4 text-muted">{t("launcher.noResults")}</p>}
      </div>
      <div className="border-t border-border px-4 py-2 text-[10px] text-faint mono">
        ↑↓ {t("launcher.navigate")} · ↵ {t("launcher.open")} · ⌘↵ {t("launcher.secondary")}
      </div>
    </div>
  );
}
