import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import { ConnectPrompts } from "./ConnectPrompts";
import { usePrompt } from "../lib/connect";
import { useConfig } from "../store/config";

describe("SSH secret prompt focus", () => {
  afterEach(() => {
    act(() => usePrompt.getState().clear());
    vi.restoreAllMocks();
  });

  it("keeps focus in the password field after every character", async () => {
    useConfig.setState({ view: null });
    usePrompt.getState().show({
      kind: "secret",
      serverId: "docker-test",
      secret: "password",
      allowRemember: false,
      resolve: vi.fn(),
    });
    const focus = vi.spyOn(HTMLInputElement.prototype, "focus");
    const { container } = render(<ConnectPrompts />);
    const input = container.querySelector<HTMLInputElement>('input[type="password"]');
    if (!input) throw new Error("password input missing");
    expect(input).toHaveFocus();
    const initialFocusCalls = focus.mock.calls.length;

    fireEvent.change(input, { target: { value: "x" } });
    expect(input).toHaveFocus();
    expect(focus).toHaveBeenCalledTimes(initialFocusCalls);
    await userEvent.type(input, "FAKE-PASSWORD-FOR-TESTING");
    expect(input).toHaveFocus();
    expect(input).toHaveValue("xFAKE-PASSWORD-FOR-TESTING");
    expect(screen.queryByText("Remember in macOS Keychain")).not.toBeInTheDocument();
  });
});
