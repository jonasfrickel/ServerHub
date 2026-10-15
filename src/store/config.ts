import { create } from "zustand";
import type { ConfigView } from "../types/generated/ConfigView";
import type { ServerConfig } from "../types/generated/ServerConfig";
import { api, EVENTS, on } from "../lib/ipc";

interface ConfigState {
  view: ConfigView | null;
  loadError: string | null;
  set: (view: ConfigView) => void;
  load: () => Promise<void>;
  subscribe: () => Promise<() => void>;
}

export const useConfig = create<ConfigState>((set) => ({
  view: null,
  loadError: null,
  set: (view) => set({ view, loadError: null }),
  load: async () => {
    try {
      set({ view: await api.getConfig(), loadError: null });
    } catch (e) {
      set({ loadError: String(e) });
    }
  },
  subscribe: async () => on<ConfigView>(EVENTS.config, (view) => set({ view })),
}));

export const useServers = (): ServerConfig[] => useConfig((s) => s.view?.config.servers ?? EMPTY);
const EMPTY: ServerConfig[] = [];

export function useServer(id: string | null): ServerConfig | undefined {
  return useConfig((s) => s.view?.config.servers.find((x) => x.id === id));
}

export function useSecretStatus(id: string) {
  return useConfig((s) => s.view?.secrets.find((x) => x.server_id === id));
}
