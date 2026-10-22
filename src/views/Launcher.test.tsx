import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LauncherView } from "./Launcher";
import { useConfig } from "../store/config";
import { useStatus } from "../store/status";
import { emptyServer } from "../lib/serverDefaults";
import { setLocale, t } from "../i18n";

const { emit, hide, openUrl } = vi.hoisted(() => ({
  emit: vi.fn(async () => undefined),
  hide: vi.fn(async () => undefined),
  openUrl: vi.fn<(url: string) => Promise<void>>(async () => undefined),
}));
vi.mock("@tauri-apps/api/event", () => ({ emit, listen: vi.fn(async () => () => undefined) }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ hide }) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

const server = {
  ...emptyServer(),
  id: "pi",
  name: "Raspberry Pi",
  user: "jo",
  addresses: [{ type: "lan" as const, host: "192.0.2.1" }],
};
let configuredLinks: typeof server.links = [];

describe("Launcher", () => {
  beforeEach(() => {
    setLocale("en");
    vi.clearAllMocks();
    configuredLinks = [];
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "get_config") {
        return {
          config: { version: 1, settings: {}, servers: [{ ...server, links: configuredLinks }] },
          secrets: [],
          error: null,
          path: "",
        };
      }
      if (command === "monitor_snapshot") {
        return {
          context: { context: "home", tunnel: "down" },
          statuses: [],
          metrics: [],
          http: [],
        };
      }
      return undefined;
    });
    useConfig.setState({ view: null });
    useStatus.setState({
      context: { context: "unknown", tunnel: "unknown" },
      statuses: {},
      metrics: {},
    });
  });

  afterEach(() => act(() => setLocale("en")));

  it("searches server entries and opens the selected action by keyboard", async () => {
    render(<LauncherView />);
    await waitFor(() => expect(screen.getByText("Raspberry Pi")).toBeInTheDocument());
    const input = screen.getByPlaceholderText(/Search servers/);
    await userEvent.type(input, "Pi / SFTP");
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(emit).toHaveBeenCalledWith("launcher:action", { type: "sftp", id: "pi" }),
    );
    expect(hide).toHaveBeenCalled();
  });

  it("starts with a focused server overview instead of mixed command rows", async () => {
    render(<LauncherView />);
    await screen.findByText("Raspberry Pi");
    expect(screen.getByRole("tab", { name: /Servers/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByText("Refresh all servers")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Browse files on Raspberry Pi" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Connect VPN" })).toBeInTheDocument();
  });

  it("supports Cmd+Enter as the secondary external SSH action", async () => {
    render(<LauncherView />);
    await waitFor(() => expect(screen.getByText("Raspberry Pi")).toBeInTheDocument());
    await userEvent.type(screen.getByPlaceholderText(/Search servers/), "jo@192");
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() =>
      expect(emit).toHaveBeenCalledWith("launcher:action", { type: "external", id: "pi" }),
    );
  });

  it("shows an explicit VPN action and updates it when the tunnel changes", async () => {
    render(<LauncherView />);
    const connect = await screen.findByRole("button", { name: /Connect VPN/i });
    await userEvent.click(connect);
    expect(emit).toHaveBeenCalledWith("launcher:action", { type: "vpn-connect", id: undefined });
    const contextListener = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "context:update")?.[1];
    if (!contextListener) throw new Error("Live VPN context subscription missing");
    act(() =>
      contextListener({
        event: "context:update",
        id: 2,
        payload: { context: "vpn", tunnel: "up" },
      }),
    );
    await userEvent.click(screen.getByRole("button", { name: /Disconnect VPN/i }));
    expect(emit).toHaveBeenCalledWith("launcher:action", { type: "vpn-disconnect", id: undefined });
  });

  it("updates language without reopening and finds translated commands", async () => {
    render(<LauncherView />);
    const input = await screen.findByPlaceholderText(/Search servers/);
    await screen.findByText("Raspberry Pi");
    const view = useConfig.getState().view;
    if (!view) throw new Error("Config did not load");
    const configListener = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "config:update")?.[1];
    if (!configListener) throw new Error("Config subscription was not registered");
    act(() => {
      configListener({
        event: "config:update",
        id: 1,
        payload: {
          ...view,
          config: {
            ...view.config,
            settings: { ...view.config.settings, language: "de" },
          },
        },
      });
    });
    expect(input).toHaveAttribute("placeholder", "Server, Links, Befehle suchen\u2026");
    expect(
      screen.getByRole("button", { name: "Dateien auf Raspberry Pi durchsuchen" }),
    ).toBeInTheDocument();
    await userEvent.type(input, "Einstellungen");
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(emit).toHaveBeenCalledWith("launcher:action", { type: "settings", id: undefined }),
    );
  });

  it.each([
    ["Browse files on Raspberry Pi", "sftp"],
    ["Dashboard for Raspberry Pi", "detail"],
  ])("opens the selected server directly with %s", async (label, type) => {
    render(<LauncherView />);
    await userEvent.click(await screen.findByRole("button", { name: label }));
    expect(emit).toHaveBeenCalledWith("launcher:action", { type, id: "pi" });
  });

  it("keeps VPN available when a filter has no results", async () => {
    render(<LauncherView />);
    await screen.findByText("Raspberry Pi");
    await userEvent.click(screen.getByRole("tab", { name: "Links" }));
    expect(screen.getByText(t("launcher.noResults"))).toBeInTheDocument();
    expect(screen.queryByText("Raspberry Pi")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Connect VPN" })).toBeInTheDocument();
  });

  it("opens the selected link from the Links tab using its network-aware URL", async () => {
    configuredLinks = [
      {
        name: "Portainer",
        icon: null,
        url: null,
        lan_url: "https://192.0.2.1:9443",
        public_url: "https://example.test",
      },
    ];
    render(<LauncherView />);
    await screen.findByText("Raspberry Pi");
    await userEvent.click(screen.getByRole("tab", { name: "Links" }));
    await userEvent.click(screen.getByRole("button", { name: /Portainer/ }));
    expect(openUrl).toHaveBeenCalledWith("https://192.0.2.1:9443");
  });

  it("keeps a failed link visible with an actionable opener error", async () => {
    configuredLinks = [
      {
        name: "Portainer",
        icon: null,
        url: "https://example.test",
        lan_url: null,
        public_url: null,
      },
    ];
    openUrl.mockRejectedValueOnce(new Error("URL opening denied"));
    render(<LauncherView />);
    await screen.findByText("Raspberry Pi");
    await userEvent.click(screen.getByRole("tab", { name: "Links" }));
    await userEvent.click(screen.getByRole("button", { name: /Portainer/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent("URL opening denied");
  });

  it("refreshes without closing the launcher", async () => {
    render(<LauncherView />);
    await screen.findByText("Raspberry Pi");
    await userEvent.click(
      within(screen.getByRole("banner")).getByRole("button", { name: "Refresh all servers" }),
    );
    expect(invoke).toHaveBeenCalledWith("refresh_all");
    expect(hide).not.toHaveBeenCalled();
  });
});
