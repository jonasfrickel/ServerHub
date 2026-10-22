import { act, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { vi } from "vitest";
import userEvent from "@testing-library/user-event";
import App from "./App";
import { useConfig } from "./store/config";
import { useUi } from "./store/ui";
import { useStatus } from "./store/status";
import { emptyServer } from "./lib/serverDefaults";
import { useConfirmStore } from "./lib/confirm";
import { setLocale, t } from "./i18n";
import type { Settings } from "./types/generated/Settings";
import type { ServerConfig } from "./types/generated/ServerConfig";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("./components/Sparkline", () => ({ Sparkline: () => <div /> }));
vi.mock("./components/Chart", () => ({ Chart: () => <div /> }));
vi.mock("./views/Terminals", () => ({ TerminalsView: () => null }));

const settings: Settings = {
  language: "en",
  secret_provider: "keychain",
  require_device_auth: false,
  config_sync_dir: null,
  bitwarden_cli: "/opt/homebrew/bin/bw",
  poll_interval_s: 20,
  history_retention_h: 24,
  default_terminal: "integrated",
  external_terminal: "terminal_app",
  launcher_shortcut: "Alt+Space",
  use_system_known_hosts: true,
  home_network: { gateway_mac: null, probe_server: null },
  wireguard: {
    conf_path: null,
    up_cmd: "wg-quick up {conf}",
    down_cmd: "wg-quick down {conf}",
    status_cmd: "wg show interfaces",
    privilege_mode: "osascript",
    check_host: "192.0.2.1",
  },
  thresholds: { temp_c: 70, ram_pct: 90, disk_pct: 90, cpu_pct: 90 },
  notifications: {
    enabled: false,
    offline: true,
    temperature: true,
    ram: true,
    disk: true,
    cpu: true,
    containers: true,
    throttling: true,
    http: true,
    cert_expiry_days: 14,
    wireguard: true,
    debounce_min: 30,
  },
  network_exclude: [],
};

describe("initial app render", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockClear();
    vi.mocked(listen).mockClear();
    useConfirmStore.getState().done(false);
    setLocale("en");
    vi.mocked(open).mockResolvedValue("/tmp/serverhub-shared");
    useUi.setState({
      view: { kind: "dashboard" },
      toasts: [],
      serverForm: { open: false, id: null },
    });
    useConfig.setState({ view: null, loadError: null });
    useStatus.setState({ metrics: {}, statuses: {}, http: {}, loaded: false });
    vi.mocked(invoke).mockImplementation(async (command: string, args) => {
      if (command === "get_config") {
        return {
          config: {
            version: 1,
            settings,
            servers: [{ ...emptyServer(), id: "docker", name: "Docker test", user: "test" }],
          },
          error: null,
          secrets: [],
          path: "test/config.yaml",
        };
      }
      if (command === "monitor_snapshot")
        return {
          context: { context: "home", tunnel: "down" },
          statuses: [],
          metrics: [],
          http: [],
        };
      if (command === "list_host_keys") return [];
      if (command === "unlock_vault") return true;
      if (command === "synchronize_config")
        return { status: "uploaded", path: "/tmp/serverhub-shared/serverhub-config.yaml" };
      if (command === "import_preview")
        return {
          added: [],
          updated: [],
          removed: [],
          settings_changed: false,
          links_changed: true,
        };
      if (command === "save_settings") {
        const view = useConfig.getState().view;
        if (!view) throw new Error("Config did not load");
        const { settings: saved } = args as { settings: Settings };
        return { ...view, config: { ...view.config, settings: saved } };
      }
      if (command === "upsert_server") {
        const view = useConfig.getState().view;
        if (!view) throw new Error("Config did not load");
        const { server, isNew } = args as { server: ServerConfig; isNew: boolean };
        return {
          ...view,
          config: {
            ...view.config,
            servers: isNew
              ? [...view.config.servers, server]
              : view.config.servers.map((existing) =>
                  existing.id === server.id ? server : existing,
                ),
          },
        };
      }
      return null;
    });
  });

  afterEach(() => act(() => setLocale("en")));

  it("renders server list after startup IPC resolves", async () => {
    render(<App />);
    await waitFor(() => {
      expect(screen.getAllByText("Docker test").length).toBeGreaterThan(0);
    });
  });

  it("immediately displays a saved server link without relying on a config event", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    act(() => useUi.setState({ serverForm: { open: true, id: "docker" } }));
    const section = screen.getByRole("heading", { name: t("server.links") }).closest("section");
    if (!section) throw new Error("Link section missing");
    await userEvent.click(within(section).getByRole("button", { name: /Add link/ }));
    await userEvent.type(within(section).getByPlaceholderText(t("link.name")), "Documentation");
    await userEvent.type(
      within(section).getByPlaceholderText(t("http.url")),
      "https://example.test/docs",
    );
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(useConfig.getState().view?.config.servers[0]?.links[0]?.name).toBe("Documentation"),
    );
    expect(await screen.findByRole("button", { name: "Documentation" })).toBeInTheDocument();
  });

  it("shows a retryable error when config IPC fails", async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new Error("Test IPC unavailable"));
    render(<App />);
    await waitFor(() => expect(screen.getByText(/Test IPC unavailable/)).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("shows the existing confirmation before a shortcut can disconnect VPN", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    const handler = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "launcher:action")?.[1];
    if (!handler) throw new Error("Launcher action listener missing");
    await act(async () => {
      handler({ event: "launcher:action", id: 1, payload: { type: "vpn-disconnect" } });
    });
    await waitFor(() => expect(useConfirmStore.getState().req).not.toBeNull());
    expect(invoke).toHaveBeenCalledWith("show_main_window");
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "wireguard_set")).toBe(
      false,
    );
    await act(async () => useConfirmStore.getState().done(false));
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "wireguard_set")).toBe(
      false,
    );
  });

  it("ignores duplicate VPN shortcut requests while a change is running", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    const handler = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "launcher:action")?.[1];
    if (!handler) throw new Error("Launcher action listener missing");
    const original = vi.mocked(invoke).getMockImplementation();
    let finish: (value: string) => void = () => undefined;
    const pending = new Promise<string>((resolve) => {
      finish = resolve;
    });
    vi.mocked(invoke).mockImplementation(async (command, args, options) =>
      command === "wireguard_set" ? pending : original?.(command, args, options),
    );
    await act(async () => {
      for (const id of [1, 2])
        handler({ event: "launcher:action", id, payload: { type: "vpn-connect" } });
    });
    expect(
      vi.mocked(invoke).mock.calls.filter(([command]) => command === "wireguard_set"),
    ).toHaveLength(1);
    await act(async () => finish("up"));
  });

  it("offers SSH agent authentication without password or Keychain fields", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    act(() => useUi.setState({ serverForm: { open: true, id: "docker" } }));
    await userEvent.selectOptions(screen.getByLabelText("Authentication"), "agent");
    expect(screen.getByLabelText("Public key (.pub, optional)")).toBeInTheDocument();
    expect(screen.queryByLabelText("Key passphrase")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Password")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Check Keychain" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("upsert_server", {
        server: expect.objectContaining({ auth: "agent", key_path: null }),
        isNew: false,
      }),
    );
    expect(invoke).not.toHaveBeenCalledWith("set_secret", expect.anything());
  });

  it("updates the visible app and document language when config language changes", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    const view = useConfig.getState().view;
    if (!view) throw new Error("Config did not load");
    act(() => {
      useConfig.getState().set({
        ...view,
        config: {
          ...view.config,
          settings: { ...view.config.settings, language: "de" },
        },
      });
    });
    expect(screen.getByRole("button", { name: /Einstellungen/ })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("de");
    act(() => useConfig.getState().set(view));
    expect(screen.getByRole("button", { name: /Settings/ })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("en");
  });

  it("shows optional system metrics and never presents missing updates as zero", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Settings/ });
    const view = useConfig.getState().view;
    if (!view) throw new Error("Config did not load");
    const metrics = {
      ts: 1_800_000_000_000,
      cpu_pct: null,
      cores: null,
      memory: null,
      temperature_c: null,
      temperature_source: null,
      disks: [],
      network: null,
      throttling: null,
      docker: null,
      wireguard: null,
    };
    act(() => {
      useConfig.getState().set({
        ...view,
        config: {
          ...view.config,
          servers: view.config.servers.map((server) => ({
            ...server,
            collectors: ["system", "updates"],
          })),
        },
      });
      useStatus.setState({
        metrics: {
          docker: {
            ...metrics,
            uptime_s: 172800.25,
            load_average: { one: 0.25, five: 1.5, fifteen: 2.75 },
            security_updates: { total: 26, security: 6, updated_at: 1_800_000_000_000 },
          },
        },
      });
      useUi.getState().navigate({ kind: "server", id: "docker" });
    });
    const summary = within(screen.getByLabelText("System"));
    expect(summary.getByText("2 d 0 h")).toBeInTheDocument();
    expect(summary.getByText("0.25 / 1.50 / 2.75")).toBeInTheDocument();
    expect(summary.getByText("6 security / 26 total")).toHaveClass("text-warn");
    act(() => useStatus.setState({ metrics: { docker: metrics } }));
    expect(summary.getByText(t("detail.noData"))).toBeInTheDocument();
    expect(summary.queryByText(/0 security/)).not.toBeInTheDocument();
  });

  it("saves the language selection and applies the returned configuration immediately", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    await userEvent.selectOptions(screen.getByLabelText("Language"), "de");
    expect(document.documentElement.lang).toBe("en");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await screen.findByRole("button", { name: "Speichern" });
    expect(invoke).toHaveBeenCalledWith("save_settings", {
      settings: expect.objectContaining({ language: "de" }),
    });
    expect(useConfig.getState().view?.config.settings.language).toBe("de");
    expect(document.documentElement.lang).toBe("de");
  });

  it("shows link changes in the YAML import preview", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    await userEvent.click(screen.getByRole("button", { name: "Import config…" }));
    expect(await screen.findByRole("dialog", { name: "Import preview" })).toBeInTheDocument();
    expect(screen.getByText(/General or server-assigned links will change/)).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith("import_preview", {
      path: "/tmp/serverhub-shared",
      mode: "merge",
    });
  });

  it("saves explicit WireGuard Touch ID mode without starting the tunnel", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    await userEvent.selectOptions(screen.getByLabelText("Privilege mode"), "touch_id");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(useConfig.getState().view?.config.settings.wireguard.privilege_mode).toBe("touch_id"),
    );
    expect(invoke).toHaveBeenCalledWith("save_settings", {
      settings: expect.objectContaining({
        wireguard: expect.objectContaining({ privilege_mode: "touch_id" }),
      }),
    });
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "wireguard_set")).toBe(
      false,
    );
  });

  it("saves the vault provider before enabling native unlock without password inputs", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    await userEvent.selectOptions(screen.getByLabelText("Provider"), "bitwarden");
    expect(screen.getByLabelText("Bitwarden CLI path")).toHaveValue("/opt/homebrew/bin/bw");
    expect(screen.getByRole("button", { name: "Unlock Bitwarden" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Unlock Bitwarden" })).toBeEnabled(),
    );
    await userEvent.click(screen.getByRole("button", { name: "Unlock Bitwarden" }));
    expect(invoke).toHaveBeenCalledWith("unlock_vault");
    expect(document.querySelector('input[type="password"]')).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Lock Bitwarden" }));
    expect(invoke).toHaveBeenCalledWith("lock_vault");
    expect(JSON.stringify(useConfig.getState().view)).not.toContain("BW_SESSION");
  });

  it("only synchronizes configuration after explicit folder selection, save and sync", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    expect(screen.queryByRole("button", { name: "Synchronize now" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByLabelText("Enable manual configuration synchronization"));
    await waitFor(() =>
      expect(screen.getByLabelText("Shared folder")).toHaveValue("/tmp/serverhub-shared"),
    );
    expect(screen.getByRole("button", { name: "Synchronize now" })).toBeDisabled();
    expect(invoke).not.toHaveBeenCalledWith("synchronize_config");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Synchronize now" })).toBeEnabled(),
    );
    await userEvent.click(screen.getByRole("button", { name: "Synchronize now" }));
    expect(invoke).toHaveBeenCalledWith("synchronize_config");
  });
});
