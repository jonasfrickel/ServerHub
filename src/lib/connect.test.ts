import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import { enterSessionSecret, usePrompt, withConnect, withCredentialAccess } from "./connect";
import { useConfig } from "../store/config";
import { emptyServer } from "./serverDefaults";
import type { ConfigView } from "../types/generated/ConfigView";

describe("session-only SSH credentials", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(invoke).mockResolvedValue(null);
    usePrompt.getState().clear();
    useConfig.setState({
      view: {
        config: { servers: [{ ...emptyServer(), id: "pi", auth: "password" }] },
      } as ConfigView,
    });
  });

  it("asks before connection and never selects Keychain storage", async () => {
    const promise = enterSessionSecret("pi", "password");
    const prompt = usePrompt.getState().prompt;
    expect(prompt?.kind).toBe("secret");
    if (prompt?.kind !== "secret") throw new Error("secret prompt missing");
    expect(prompt.allowRemember).toBe(false);
    prompt.resolve({ value: "FAKE-PASSWORD-FOR-TESTING", remember: true });
    expect(await promise).toBe(true);
    expect(invoke).toHaveBeenCalledWith("provide_secret", {
      serverId: "pi",
      kind: "password",
      value: "FAKE-PASSWORD-FOR-TESTING",
      remember: false,
    });
  });

  it("falls back to manual entry after Keychain access is denied", async () => {
    const action = vi
      .fn()
      .mockRejectedValueOnce({
        kind: "secret_store",
        message: "The Keychain could not be accessed.",
        details: null,
      })
      .mockResolvedValueOnce("connected");
    const result = withConnect("pi", action);
    await vi.waitFor(() => expect(usePrompt.getState().prompt?.kind).toBe("secret"));
    const prompt = usePrompt.getState().prompt;
    if (prompt?.kind !== "secret") throw new Error("secret prompt missing");
    expect(prompt.allowRemember).toBe(false);
    prompt.resolve({ value: "FAKE-PASSWORD-FOR-TESTING", remember: false });
    expect(await result).toBe("connected");
    expect(action).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenCalledWith(
      "provide_secret",
      expect.objectContaining({ remember: false }),
    );
  });

  it("unlocks Bitwarden natively without sending a master password over IPC", async () => {
    vi.mocked(invoke).mockResolvedValue(true);
    const action = vi
      .fn()
      .mockRejectedValueOnce({ kind: "vault_locked", message: "Vault locked" })
      .mockResolvedValueOnce("connected");
    expect(await withConnect("pi", action)).toBe("connected");
    expect(invoke).toHaveBeenCalledWith("unlock_vault");
    expect(usePrompt.getState().prompt).toBeNull();
    expect(action).toHaveBeenCalledTimes(2);
  });

  it("does not retry when the native vault prompt is cancelled", async () => {
    vi.mocked(invoke).mockResolvedValue(false);
    const error = { kind: "vault_locked", message: "Vault locked" };
    const action = vi.fn().mockRejectedValue(error);
    await expect(withConnect("pi", action)).rejects.toEqual(error);
    expect(action).toHaveBeenCalledTimes(1);
    expect(usePrompt.getState().prompt).toBeNull();
  });

  it("checks device approval before unlocking a guarded vault", async () => {
    vi.mocked(invoke).mockResolvedValue(true);
    const action = vi
      .fn()
      .mockRejectedValueOnce({ kind: "device_auth_required", message: "Device locked" })
      .mockRejectedValueOnce({ kind: "vault_locked", message: "Vault locked" })
      .mockResolvedValueOnce("secret operation complete");
    expect(await withCredentialAccess(action)).toBe("secret operation complete");
    expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
      "unlock_credentials",
      "unlock_vault",
    ]);
    expect(usePrompt.getState().prompt).toBeNull();
  });

  it("never retries a secret operation after cancelled device approval", async () => {
    vi.mocked(invoke).mockResolvedValue(false);
    const error = { kind: "device_auth_required", message: "Device locked" };
    const action = vi.fn().mockRejectedValue(error);
    await expect(withCredentialAccess(action)).rejects.toEqual(error);
    expect(action).toHaveBeenCalledTimes(1);
  });
});
