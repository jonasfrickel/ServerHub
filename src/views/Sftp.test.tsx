import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { vi } from "vitest";
import { SftpView } from "./Sftp";
import type { TransferEvent } from "../types/generated/TransferEvent";
import { setLocale } from "../i18n";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  Channel: class {
    onmessage = (_event: TransferEvent) => undefined;
  },
}));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: vi.fn(async () => () => undefined) }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

describe("SFTP Finder drag", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(open).mockReset();
    setLocale("en");
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "sftp_list") {
        return {
          path: "/home/test",
          entries: [
            { name: "report.txt", path: "/home/test/report.txt", is_dir: false, size: 42 },
            { name: "Documents", path: "/home/test/Documents", is_dir: true, size: 0 },
          ],
        };
      }
      if (command === "sftp_drag_out") return "drag-transfer";
      return undefined;
    });
  });

  it("starts a native file promise without choosing a download folder", async () => {
    render(<SftpView id="test" />);
    const file = (await screen.findByText(/report\.txt/)).closest("tr");
    if (!file) throw new Error("File row missing");
    expect(file).toHaveAttribute("draggable", "true");
    fireEvent.dragStart(file);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "sftp_drag_out",
        expect.objectContaining({ serverId: "test", remotePath: "/home/test/report.txt" }),
      ),
    );
    expect(open).not.toHaveBeenCalled();
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "sftp_download")).toBe(
      false,
    );
    const args = vi.mocked(invoke).mock.calls.find(([command]) => command === "sftp_drag_out")?.[1];
    if (!args || !("onEvent" in args)) throw new Error("Drag arguments missing");
    const channel = args.onEvent as Channel<TransferEvent>;
    act(() => channel.onmessage({ type: "cancelled" }));
    expect(await screen.findByText("Cancelled")).toBeInTheDocument();
  });

  it("starts a native folder promise for recursive Finder downloads", async () => {
    render(<SftpView id="test" />);
    const folder = (await screen.findByText(/Documents/)).closest("tr");
    if (!folder) throw new Error("Directory row missing");
    expect(folder).toHaveAttribute("draggable", "true");
    fireEvent.dragStart(folder);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "sftp_drag_out",
        expect.objectContaining({
          serverId: "test",
          remotePath: "/home/test/Documents",
          isDirectory: true,
        }),
      ),
    );
    expect(open).not.toHaveBeenCalled();
  });

  it("downloads multiple selected entries into one chosen folder", async () => {
    vi.mocked(open).mockResolvedValue("/tmp/downloads");
    render(<SftpView id="test" />);
    await screen.findByText(/report\.txt/);
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all entries" }));
    expect(screen.getByRole("button", { name: "Rename" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: /Download \(2\)/ }));
    await waitFor(() =>
      expect(
        vi.mocked(invoke).mock.calls.filter(([command]) => command === "sftp_download"),
      ).toHaveLength(2),
    );
    expect(open).toHaveBeenCalledTimes(1);
    for (const remotePath of ["/home/test/report.txt", "/home/test/Documents"]) {
      expect(invoke).toHaveBeenCalledWith(
        "sftp_download",
        expect.objectContaining({ serverId: "test", remotePath, localDir: "/tmp/downloads" }),
      );
    }
  });

  it("displays native download progress and completion", async () => {
    render(<SftpView id="test" />);
    const file = (await screen.findByText(/report\.txt/)).closest("tr");
    if (!file) throw new Error("File row missing");
    fireEvent.dragStart(file);
    await waitFor(() => expect(screen.getByRole("button", { name: "\u00d7" })).toBeInTheDocument());
    const args = vi.mocked(invoke).mock.calls.find(([command]) => command === "sftp_drag_out")?.[1];
    if (!args || !("onEvent" in args)) throw new Error("Drag arguments missing");
    const channel = args.onEvent as Channel<TransferEvent>;
    act(() => channel.onmessage({ type: "progress", bytes: 21, total: 42 }));
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "50");
    act(() => channel.onmessage({ type: "done", bytes: 42 }));
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
    expect(screen.queryByRole("button", { name: "\u00d7" })).not.toBeInTheDocument();
  });

  it("removes a transfer when the native drag cannot start", async () => {
    const implementation = vi.mocked(invoke).getMockImplementation();
    vi.mocked(invoke).mockImplementation(async (command, args, options) => {
      if (command === "sftp_drag_out") throw { kind: "platform", message: "Drag ended." };
      return implementation?.(command, args, options);
    });
    render(<SftpView id="test" />);
    const file = (await screen.findByText(/report\.txt/)).closest("tr");
    if (!file) throw new Error("File row missing");
    fireEvent.dragStart(file);
    await waitFor(() => expect(screen.queryByRole("progressbar")).not.toBeInTheDocument());
    expect(open).not.toHaveBeenCalled();
  });
});
