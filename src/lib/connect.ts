import { create } from "zustand";
import { api, isUserError } from "./ipc";
import type { SecretKind } from "../types/generated/SecretKind";

export interface HostKeyInfo {
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
}

type Prompt =
  | {
      kind: "host_key_unknown";
      serverId: string;
      info: HostKeyInfo;
      resolve: (ok: boolean) => void;
    }
  | {
      kind: "host_key_mismatch";
      serverId: string;
      info: HostKeyInfo;
      resolve: (ok: boolean) => void;
    }
  | {
      kind: "secret";
      serverId: string;
      secret: SecretKind;
      error?: string;
      resolve: (v: { value: string; remember: boolean } | null) => void;
    };

interface PromptState {
  prompt: Prompt | null;
  show: (p: Prompt) => void;
  clear: () => void;
}

export const usePrompt = create<PromptState>((set) => ({
  prompt: null,
  show: (prompt) => set({ prompt }),
  clear: () => set({ prompt: null }),
}));

function hostKeyInfo(details: unknown): HostKeyInfo | null {
  if (typeof details !== "object" || details === null) return null;
  const d = details as Record<string, unknown>;
  if (typeof d.host !== "string" || typeof d.fingerprint !== "string") return null;
  return {
    host: d.host,
    port: Number(d.port),
    algorithm: String(d.algorithm ?? ""),
    fingerprint: d.fingerprint,
  };
}

const ask = <T>(build: (resolve: (v: T) => void) => Prompt) =>
  new Promise<T>((resolve) => {
    usePrompt.getState().show(
      build((v) => {
        usePrompt.getState().clear();
        resolve(v);
      }),
    );
  });

/**
 * Run a connection-dependent action and interactively resolve host-key and
 * credential problems (TOFU confirmation, changed-key block, passphrase/password
 * prompts), retrying the action afterwards.
 */
export async function withConnect<T>(serverId: string, action: () => Promise<T>): Promise<T> {
  for (let attempt = 0; attempt < 5; attempt++) {
    try {
      return await action();
    } catch (e) {
      if (!isUserError(e)) throw e;
      if (e.kind === "host_key_unknown") {
        const info = hostKeyInfo(e.details);
        if (!info) throw e;
        const ok = await ask<boolean>((resolve) => ({
          kind: "host_key_unknown",
          serverId,
          info,
          resolve,
        }));
        if (!ok) throw e;
        await api.trustHostKey(serverId, info.host, info.port, info.fingerprint);
        continue;
      }
      if (e.kind === "host_key_mismatch") {
        const info = hostKeyInfo(e.details);
        if (!info) throw e;
        const removed = await ask<boolean>((resolve) => ({
          kind: "host_key_mismatch",
          serverId,
          info,
          resolve,
        }));
        if (!removed) throw e;
        await api.removeHostKey(info.host, info.port);
        continue;
      }
      if (e.kind === "passphrase_required" || e.kind === "password_required") {
        const secret: SecretKind = e.kind === "passphrase_required" ? "passphrase" : "password";
        let error: string | undefined;
        for (;;) {
          const v = await ask<{ value: string; remember: boolean } | null>((resolve) => ({
            kind: "secret",
            serverId,
            secret,
            error,
            resolve,
          }));
          if (!v) throw e;
          try {
            await api.provideSecret(serverId, secret, v.value, v.remember);
            break;
          } catch (err) {
            if (isUserError(err) && err.kind === "passphrase_required") {
              error = err.message;
              continue;
            }
            throw err;
          }
        }
        continue;
      }
      throw e;
    }
  }
  return action();
}
