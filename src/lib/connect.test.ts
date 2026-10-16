import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import { enterSessionSecret, usePrompt, withConnect } from "./connect";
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
});
