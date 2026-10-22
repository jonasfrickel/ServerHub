import { useEffect } from "react";
import { Sidebar } from "./components/Sidebar";
import { ConfirmHost } from "./components/Confirm";
import { ServerFormHost } from "./components/ServerForm";
import { Toasts } from "./components/Toasts";
import { ConnectPrompts } from "./components/ConnectPrompts";
import { SshImportHost } from "./components/SshImport";
import { AuditLogView } from "./views/AuditLog";
import { ServerDetailView } from "./views/ServerDetail";
import { TerminalsView } from "./views/Terminals";
import { SftpView } from "./views/Sftp";
import { AlertsView } from "./views/Alerts";
import { setVpn } from "./lib/wireguard";
import { t, useLocale } from "./i18n";
import { api, errorMessage, on } from "./lib/ipc";
import { useConfig } from "./store/config";
import { useStatus } from "./store/status";
import { invoke } from "@tauri-apps/api/core";
import { useUi } from "./store/ui";
import { useTerminals } from "./store/terminals";
import { DashboardView } from "./views/Dashboard";
import { SettingsView } from "./views/Settings";
import { LinksView } from "./views/Links";
import type { ServerConfig } from "./types/generated/ServerConfig";

function ConfigErrorBanner() {
  const error = useConfig((s) => s.view?.error);
  const toast = useUi((s) => s.toast);
  if (!error) return null;
  return (
    <div className="border-b border-err/50 bg-err/10 px-4 py-2 text-[12px]">
      <div className="flex items-center gap-2">
        <span className="text-err font-semibold">■ {t("config.errorTitle")}</span>
        <span className="text-muted">{t("config.errorBody")}</span>
        <button
          className="btn ml-auto"
          onClick={() => api.reloadConfig().catch((e) => toast("error", errorMessage(e)))}
        >
          {t("config.reload")}
        </button>
      </div>
      <pre className="mono text-err/90 mt-1 whitespace-pre-wrap select-text">{error}</pre>
    </div>
  );
}

function Content() {
  const view = useUi((s) => s.view);
  const current = (() => {
    switch (view.kind) {
      case "settings":
        return <SettingsView />;
      case "links":
        return <LinksView key={view.create ? "create-link" : "links"} create={view.create} />;
      case "audit":
        return <AuditLogView />;
      case "alerts":
        return <AlertsView />;
      case "server":
        return <ServerDetailView key={view.id} id={view.id} />;
      case "sftp":
        return <SftpView key={view.id} id={view.id} />;
      case "terminals":
        return null;
      default:
        return <DashboardView />;
    }
  })();
  return (
    <>
      <TerminalsView visible={view.kind === "terminals"} />
      {current}
    </>
  );
}

/** Tell the backend which servers are visible so background polling can slow down. */
function useVisibilityReporting() {
  const view = useUi((s) => s.view);
  const servers = useConfig((s) => s.view?.config.servers);
  useEffect(() => {
    const report = () => {
      const foreground = document.visibilityState === "visible" && document.hasFocus();
      const visible =
        view.kind === "dashboard"
          ? (servers ?? []).map((s) => s.id)
          : "id" in view
            ? [view.id]
            : [];
      void invoke("set_visibility", { visibility: { foreground, visible } }).catch(() => undefined);
    };
    report();
    window.addEventListener("focus", report);
    window.addEventListener("blur", report);
    document.addEventListener("visibilitychange", report);
    return () => {
      window.removeEventListener("focus", report);
      window.removeEventListener("blur", report);
      document.removeEventListener("visibilitychange", report);
    };
  }, [view, servers]);
}

export default function App() {
  useLocale();
  const { load, subscribe, view } = useConfig();
  const loadError = useConfig((s) => s.loadError);
  const navigate = useUi((s) => s.navigate);

  useEffect(() => {
    void load();
    const unsub = subscribe();
    return () => {
      void unsub.then((f) => f());
    };
  }, [load, subscribe]);

  useEffect(() => {
    const unsub = useStatus.getState().init();
    return () => {
      void unsub.then((f) => f());
    };
  }, []);

  useVisibilityReporting();

  useEffect(() => {
    const run = async (type: string, id?: string) => {
      if (
        ["settings", "terminal", "sftp", "detail", "links", "links-new", "vpn-disconnect"].includes(
          type,
        ) ||
        (type === "wg" && useStatus.getState().context.tunnel === "up")
      ) {
        await invoke("show_main_window");
      }
      if (type === "wg" || type === "vpn-connect" || type === "vpn-disconnect") {
        await setVpn(
          type === "vpn-connect" || (type === "wg" && useStatus.getState().context.tunnel !== "up"),
        );
      } else if (type === "refresh") {
        await invoke("refresh_all");
      } else if (type === "refresh-server" && id) {
        await invoke("refresh_server", { serverId: id, force: true });
      } else if (type === "settings") {
        navigate({ kind: "settings" });
      } else if (type === "links" || type === "links-new") {
        navigate({ kind: "links", create: type === "links-new" });
      } else if (id && type === "external") {
        await api.openExternal(id);
      } else if (id && type === "terminal") {
        navigate({ kind: "terminals" });
        await useTerminals.getState().open(id);
      } else if (id && type === "sftp") {
        navigate({ kind: "sftp", id });
      } else if (id && type === "detail") {
        navigate({ kind: "server", id });
      }
    };
    const unsubs = Promise.all([
      on<{ type: string; id?: string }>("launcher:action", ({ type, id }) => {
        void run(type, id).catch((e) => useUi.getState().toast("error", errorMessage(e)));
      }),
      on<string>("tray:open-ssh", (id) => {
        void run("terminal", id).catch((e) => useUi.getState().toast("error", errorMessage(e)));
      }),
      on<string>("tray:view-server", (id) => void run("detail", id)),
      on("tray:wireguard", () => void setVpn(useStatus.getState().context.tunnel !== "up")),
    ]);
    return () => {
      void unsubs.then((fns) => fns.forEach((fn) => fn()));
    };
  }, [navigate]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && e.key === ",") {
        e.preventDefault();
        navigate({ kind: "settings" });
      } else if (e.metaKey && e.key.toLowerCase() === "t") {
        e.preventDefault();
        navigate({ kind: "terminals" });
      } else if (e.metaKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        void invoke("show_launcher");
      } else if (
        e.metaKey &&
        e.key.toLowerCase() === "w" &&
        useUi.getState().view.kind === "terminals"
      ) {
        const id = useTerminals.getState().active;
        if (id) {
          e.preventDefault();
          void useTerminals.getState().close(id);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);

  const onServerDoubleClick = (s: ServerConfig) => {
    const kind = useConfig.getState().view?.config.settings.default_terminal;
    if (kind && kind !== "integrated") {
      void api
        .openExternal(s.id, kind)
        .catch((e) => useUi.getState().toast("error", errorMessage(e)));
    } else {
      navigate({ kind: "terminals" });
      void useTerminals
        .getState()
        .open(s.id)
        .catch((e) => useUi.getState().toast("error", errorMessage(e)));
    }
  };

  if (!view) {
    if (loadError) {
      return (
        <div className="h-full flex flex-col items-center justify-center gap-3 p-6">
          <h1 className="text-err font-semibold">{t("config.errorTitle")}</h1>
          <p className="text-muted select-text">{loadError}</p>
          <button className="btn btn-primary" onClick={() => void load()}>
            {t("common.retry")}
          </button>
        </div>
      );
    }
    return (
      <div className="h-full flex items-center justify-center text-muted">
        {t("common.loading")}
      </div>
    );
  }

  return (
    <div className="h-full flex">
      <Sidebar onServerDoubleClick={onServerDoubleClick} />
      <main className="flex-1 min-w-0 flex flex-col">
        <div className="drag-region h-11 shrink-0 border-b border-border" />
        <ConfigErrorBanner />
        <div className="flex-1 min-h-0">
          <Content />
        </div>
      </main>
      <ServerFormHost />
      <SshImportHost />
      <ConnectPrompts />
      <ConfirmHost />
      <Toasts />
    </div>
  );
}
