import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { LauncherView } from "./Launcher";
import { useConfig } from "../store/config";
import { emptyServer } from "../lib/serverDefaults";

const { emit, hide } = vi.hoisted(() => ({
  emit: vi.fn(async () => undefined),
  hide: vi.fn(async () => undefined),
}));
vi.mock("@tauri-apps/api/event", () => ({ emit, listen: vi.fn(async () => () => undefined) }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ hide }) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));

const server = {
  ...emptyServer(),
  id: "pi",
  name: "Raspberry Pi",
  user: "jo",
  addresses: [{ type: "lan" as const, host: "192.0.2.1" }],
};

describe("Launcher", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "get_config") {
        return {
          config: { version: 1, settings: {}, servers: [server] },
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
  });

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

  it("supports Cmd+Enter as the secondary external SSH action", async () => {
    render(<LauncherView />);
    await waitFor(() => expect(screen.getByText("Raspberry Pi")).toBeInTheDocument());
    await userEvent.type(screen.getByPlaceholderText(/Search servers/), "jo@192");
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() =>
      expect(emit).toHaveBeenCalledWith("launcher:action", { type: "external", id: "pi" }),
    );
  });
});
