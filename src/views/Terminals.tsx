import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import { t } from "../i18n";
import { errorMessage } from "../lib/ipc";
import { useServers } from "../store/config";
import { useTerminals, type Tab } from "../store/terminals";
import { useUi } from "../store/ui";

function TerminalPane({ tab, visible }: { tab: Tab; visible: boolean }) {
  const container = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const written = useRef(0);
  const write = useTerminals((s) => s.write);
  const resize = useTerminals((s) => s.resize);
  const toast = useUi((s) => s.toast);

  useEffect(() => {
    const el = container.current;
    if (!el) return;
    const xterm = new Terminal({
      fontFamily: '"JetBrains Mono", "SF Mono", Menlo, monospace',
      fontSize: 12,
      lineHeight: 1.35,
      cursorBlink: true,
      scrollback: 5000,
      theme: {
        background: "#111315",
        foreground: "#e6e8ea",
        cursor: "#22d3ee",
        selectionBackground: "#22d3ee55",
      },
    });
    const fitter = new FitAddon();
    xterm.loadAddon(fitter);
    xterm.loadAddon(new WebLinksAddon());
    xterm.open(el);
    term.current = xterm;
    fit.current = fitter;
    const input = xterm.onData((data) => {
      void write(tab.session_id, data).catch((e) => toast("error", errorMessage(e)));
    });
    const ro = new ResizeObserver(() => {
      if (el.clientWidth > 0 && el.clientHeight > 0) {
        fitter.fit();
        void resize(tab.session_id, xterm.cols, xterm.rows).catch(() => undefined);
      }
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      input.dispose();
      xterm.dispose();
      term.current = null;
      fit.current = null;
    };
  }, [resize, tab.session_id, toast, write]);

  useEffect(() => {
    const xterm = term.current;
    if (!xterm) return;
    for (const chunk of tab.chunks.slice(written.current)) xterm.write(chunk);
    written.current = tab.chunks.length;
  }, [tab.chunks]);

  useEffect(() => {
    if (visible) {
      fit.current?.fit();
      term.current?.focus();
    }
  }, [visible]);

  return <div ref={container} className={`h-full w-full ${visible ? "" : "hidden"}`} />;
}

export function TerminalsView({ visible }: { visible: boolean }) {
  const tabs = useTerminals((s) => s.tabs);
  const active = useTerminals((s) => s.active);
  const select = useTerminals((s) => s.select);
  const close = useTerminals((s) => s.close);
  const reconnect = useTerminals((s) => s.reconnect);
  const open = useTerminals((s) => s.open);
  const servers = useServers();
  const toast = useUi((s) => s.toast);
  return (
    <div className={`h-full flex flex-col ${visible ? "" : "hidden"}`}>
      <div className="flex items-center border-b border-border overflow-x-auto min-h-9">
        {tabs.map((tab) => (
          <div
            key={tab.session_id}
            className={`flex items-center gap-1 border-r border-border px-2 h-9 ${
              active === tab.session_id ? "bg-bg text-accent" : "bg-surface text-muted"
            }`}
          >
            <button onClick={() => select(tab.session_id)} className="whitespace-nowrap">
              {tab.disconnected ? "○" : "●"}{" "}
              {servers.find((s) => s.id === tab.server_id)?.name ?? tab.server_id} #{tab.number}
            </button>
            <button
              className="text-faint hover:text-fg px-1"
              aria-label={t("common.close")}
              onClick={() => void close(tab.session_id)}
            >
              ×
            </button>
          </div>
        ))}
        <select
          aria-label={t("nav.addServer")}
          className="input w-36 ml-2 py-1"
          value=""
          onChange={(e) => {
            if (e.target.value)
              void open(e.target.value).catch((err) => toast("error", errorMessage(err)));
          }}
        >
          <option value="">+ {t("nav.terminals")}</option>
          {servers.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
      </div>
      {tabs.length === 0 ? (
        <div className="m-auto text-muted">{t("empty.noTerminals")}</div>
      ) : (
        <div className="flex-1 min-h-0 relative">
          {tabs.map((tab) => (
            <TerminalPane key={tab.session_id} tab={tab} visible={active === tab.session_id} />
          ))}
          {tabs.find((tab) => tab.session_id === active)?.disconnected && (
            <div className="absolute bottom-2 right-2 card px-3 py-2 flex items-center gap-2">
              {t("terminal.disconnected")}
              <button
                className="btn btn-primary"
                onClick={() => {
                  if (active)
                    void reconnect(active).catch((err) => toast("error", errorMessage(err)));
                }}
              >
                {t("common.retry")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
