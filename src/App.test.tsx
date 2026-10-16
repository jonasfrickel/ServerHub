import { render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import App from "./App";
import { useConfig } from "./store/config";
import { emptyServer } from "./lib/serverDefaults";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));
vi.mock("./components/Sparkline", () => ({ Sparkline: () => <div /> }));
vi.mock("./components/Chart", () => ({ Chart: () => <div /> }));
vi.mock("./views/Terminals", () => ({ TerminalsView: () => null }));

describe("initial app render", () => {
  beforeEach(() => {
    useConfig.setState({ view: null, loadError: null });
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "get_config") {
        return {
          config: {
            version: 1,
            settings: {
              thresholds: { temp_c: 70, ram_pct: 90, disk_pct: 90, cpu_pct: 90 },
            },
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
      return null;
    });
  });

  it("renders server list after startup IPC resolves", async () => {
    render(<App />);
    await waitFor(() => {
      expect(screen.getAllByText("Docker test").length).toBeGreaterThan(0);
    });
  });

  it("shows a retryable error when config IPC fails", async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new Error("Test IPC unavailable"));
    render(<App />);
    await waitFor(() => expect(screen.getByText(/Test IPC unavailable/)).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
