import { Channel, invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { withConnect } from "../lib/connect";
import type { TerminalEvent } from "../types/generated/TerminalEvent";
import type { TerminalInfo } from "../types/generated/TerminalInfo";

export interface Tab extends TerminalInfo {
  disconnected: boolean;
  exitCode: number | null;
  chunks: string[];
}

interface TerminalState {
  tabs: Tab[];
  active: string | null;
  open: (serverId: string) => Promise<void>;
  select: (id: string) => void;
  close: (id: string) => Promise<void>;
  write: (id: string, data: string) => Promise<void>;
  resize: (id: string, cols: number, rows: number) => Promise<void>;
  reconnect: (id: string) => Promise<void>;
}

function decode(data: string): string {
  // xterm accepts binary strings: each char code represents one byte.
  return atob(data);
}

export const useTerminals = create<TerminalState>((set, get) => ({
  tabs: [],
  active: null,
  open: async (serverId) => {
    const pending: TerminalEvent[] = [];
    let sessionId: string | null = null;
    const handle = (event: TerminalEvent) => {
      if (!sessionId) {
        pending.push(event);
        return;
      }
      const id = sessionId;
      set((s) => ({
        tabs: s.tabs.map((tab) => {
          if (tab.session_id !== id) return tab;
          if (event.type === "data") {
            return { ...tab, chunks: [...tab.chunks, decode(event.data)] };
          }
          return { ...tab, disconnected: true, exitCode: event.code };
        }),
      }));
    };
    const onEvent = new Channel<TerminalEvent>();
    onEvent.onmessage = handle;
    const info = await withConnect(serverId, () =>
      invoke<TerminalInfo>("terminal_open", { serverId, cols: 80, rows: 24, onEvent }),
    );
    sessionId = info.session_id;
    set((s) => ({
      tabs: [...s.tabs, { ...info, disconnected: false, exitCode: null, chunks: [] }],
      active: info.session_id,
    }));
    pending.forEach(handle);
  },
  select: (id) => set({ active: id }),
  close: async (id) => {
    const tab = get().tabs.find((t) => t.session_id === id);
    if (tab && !tab.disconnected) {
      await invoke("terminal_close", { sessionId: id }).catch(() => undefined);
    }
    set((s) => {
      const tabs = s.tabs.filter((t) => t.session_id !== id);
      return { tabs, active: s.active === id ? (tabs.at(-1)?.session_id ?? null) : s.active };
    });
  },
  write: async (id, data) => {
    await invoke("terminal_write", { sessionId: id, data });
  },
  resize: async (id, cols, rows) => {
    await invoke("terminal_resize", { sessionId: id, cols, rows });
  },
  reconnect: async (id) => {
    const tab = get().tabs.find((t) => t.session_id === id);
    if (!tab) return;
    await get().close(id);
    await get().open(tab.server_id);
  },
}));
