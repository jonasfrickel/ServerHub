import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import { ServerCard } from "./ServerCard";
import { emptyServer } from "../lib/serverDefaults";
import { setLocale } from "../i18n";
import { errorMessage } from "../lib/ipc";
import { useUi } from "../store/ui";
import type { ServerStatus } from "../types/generated/ServerStatus";
import type { Metrics } from "../types/generated/Metrics";

vi.mock("./Sparkline", () => ({ Sparkline: () => <div data-testid="spark" /> }));
const openUrl = vi.fn<(url: string) => Promise<void>>(async () => undefined);
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (u: string) => openUrl(u) }));

const thresholds = { temp_c: 70, ram_pct: 90, disk_pct: 90, cpu_pct: 90 };
const NOW = 1_800_000_000_000;

const server = {
  ...emptyServer(),
  id: "pi",
  name: "Raspberry Pi",
  user: "jo",
  addresses: [
    { type: "lan" as const, host: "192.168.56.10" },
    { type: "wireguard" as const, host: "10.20.30.1" },
  ],
  links: [
    {
      name: "Portainer",
      icon: "🐳",
      url: null,
      lan_url: "https://192.168.56.10:9443",
      public_url: null,
    },
    {
      name: "Home Assistant",
      icon: "🏠",
      url: null,
      lan_url: "http://192.168.56.10:8123",
      public_url: "https://ha.example.com",
    },
  ],
};

const status: ServerStatus = {
  server_id: "pi",
  state: "online",
  address: "192.168.56.10",
  address_type: "lan",
  icmp_ok: true,
  icmp_ms: 3.2,
  tcp_ok: true,
  ssh_ok: true,
  ssh_error: null,
  last_poll: NOW - 12_000,
  last_ok: NOW - 12_000,
  consecutive_failures: 0,
  capabilities: null,
  hints: [],
  interval_s: 20,
};

const metrics: Metrics = {
  ts: NOW,
  cpu_pct: 12.4,
  cores: 4,
  memory: {
    total: 4e9,
    used: 1.5e9,
    available: 2.5e9,
    pct: 37.5,
    swap_total: 0,
    swap_used: 0,
    swap_pct: null,
  },
  temperature_c: 72.3,
  temperature_source: "vcgencmd",
  disks: [
    {
      filesystem: "/dev/root",
      mount: "/",
      total: 6e10,
      used: 1.9e10,
      available: 4.1e10,
      pct: 31.7,
    },
  ],
  network: { interfaces: [], rx_bps: 2048, tx_bps: 1024 },
  throttling: {
    raw: 0x50005,
    under_voltage_now: true,
    freq_capped_now: false,
    throttled_now: true,
    soft_temp_limit_now: false,
    under_voltage_occurred: true,
    freq_capped_occurred: false,
    throttled_occurred: true,
    soft_temp_limit_occurred: false,
  },
  docker: { containers: [], running: 12, stopped: 2, unhealthy: 1, error: null },
  wireguard: { peers: [], active: 2, error: null },
};

function renderCard(overrides: Partial<Parameters<typeof ServerCard>[0]> = {}) {
  const props = {
    server,
    status,
    metrics,
    thresholds,
    context: "home" as const,
    now: NOW,
    onOpen: vi.fn(),
    onRefresh: vi.fn(),
    ...overrides,
  };
  render(<ServerCard {...props} />);
  return props;
}

describe("ServerCard", () => {
  beforeEach(() => {
    openUrl.mockClear();
    useUi.setState({ toasts: [] });
  });
  afterEach(() => setLocale("en"));

  it("localizes structured SSH errors without hiding unknown technical diagnostics", () => {
    setLocale("de");
    renderCard({
      status: {
        ...status,
        state: "degraded",
        ssh_ok: false,
        ssh_error: { kind: "auth_failed", message: "Authentication failed.", details: null },
      },
      metrics: undefined,
    });
    expect(screen.getByText(/Authentifizierung fehlgeschlagen/)).toBeInTheDocument();
    expect(errorMessage({ kind: "connection", message: "Connection refused (os error 61)" })).toBe(
      "Connection refused (os error 61)",
    );
  });

  it("shows state, address, metrics and summaries", () => {
    renderCard();
    expect(screen.getByRole("heading", { name: "Raspberry Pi" })).toBeInTheDocument();
    expect(screen.getAllByText("Online").length).toBeGreaterThan(0);
    expect(screen.getByText(/jo@192\.168\.56\.10/)).toBeInTheDocument();
    expect(screen.getByText("12 %")).toBeInTheDocument();
    expect(screen.getByText("72.3 °C")).toHaveClass("text-warn");
    expect(screen.getByText("12 running · 1 unhealthy · 2 stopped")).toBeInTheDocument();
    expect(screen.getByText(/2\/0 peers active < 3 min/)).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(/throttling/i);
    expect(screen.getByText("updated 12 s ago")).toBeInTheDocument();
  });

  it("opens context-aware links and triggers refresh", async () => {
    const props = renderCard();
    await userEvent.click(screen.getByRole("button", { name: /Home Assistant/ }));
    expect(openUrl).toHaveBeenCalledWith("http://192.168.56.10:8123");
    await userEvent.click(screen.getByRole("button", { name: "Refresh now" }));
    expect(props.onRefresh).toHaveBeenCalled();
  });

  it("shows an opener error instead of silently ignoring a failed link", async () => {
    openUrl.mockRejectedValueOnce(new Error("URL opening denied"));
    renderCard();
    await userEvent.click(screen.getByRole("button", { name: /Home Assistant/ }));
    expect(useUi.getState().toasts.at(-1)).toEqual(
      expect.objectContaining({ kind: "error", text: "URL opening denied" }),
    );
  });

  it("hides LAN-only links away and shows requires-VPN state", async () => {
    const onStartVpn = vi.fn();
    renderCard({
      context: "away",
      status: { ...status, state: "requires_vpn", address: null, address_type: null },
      metrics: undefined,
      onStartVpn,
    });
    expect(screen.queryByRole("button", { name: /Portainer/ })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Home Assistant/ })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Start WireGuard" }));
    expect(onStartVpn).toHaveBeenCalled();
  });

  it("shows the SSH error while waiting for metrics", () => {
    renderCard({
      status: {
        ...status,
        state: "degraded",
        ssh_ok: false,
        ssh_error: { kind: "auth_failed", message: "Authentication failed.", details: null },
      },
      metrics: undefined,
    });
    expect(screen.getByText(/Authentication failed\./)).toBeInTheDocument();
    expect(screen.getAllByText("Degraded").length).toBeGreaterThan(0);
  });
});
