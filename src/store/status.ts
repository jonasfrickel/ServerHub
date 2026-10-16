import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { on } from "../lib/ipc";
import type { ServerStatus } from "../types/generated/ServerStatus";
import type { Metrics } from "../types/generated/Metrics";
import type { MetricsUpdate } from "../types/generated/MetricsUpdate";
import type { ContextUpdate } from "../types/generated/ContextUpdate";
import type { MonitorSnapshot } from "../types/generated/MonitorSnapshot";
import type { Series } from "../types/generated/Series";
import type { HttpUpdate } from "../types/generated/HttpUpdate";
import type { HttpResult } from "../types/generated/HttpResult";

export const SPARK_METRICS = ["cpu", "mem", "temp", "disk_root", "net_rx", "net_tx"] as const;
export type SparkMetric = (typeof SPARK_METRICS)[number];
/** Sparkline window in seconds. */
const SPARK_WINDOW_S = 3600;

export interface SparkSeries {
  ts: number[];
  values: number[];
}

type Sparks = Record<string, Partial<Record<SparkMetric, SparkSeries>>>;

interface StatusState {
  statuses: Record<string, ServerStatus>;
  metrics: Record<string, Metrics>;
  http: Record<string, HttpResult[]>;
  sparks: Sparks;
  context: ContextUpdate;
  loaded: boolean;
  init: () => Promise<() => void>;
  loadSparks: (serverId: string) => Promise<void>;
}

function sparkValue(m: Metrics, k: SparkMetric): number | null {
  switch (k) {
    case "cpu":
      return m.cpu_pct;
    case "mem":
      return m.memory?.pct ?? null;
    case "temp":
      return m.temperature_c;
    case "disk_root": {
      const root = m.disks.find((d) => d.mount === "/") ?? m.disks[0];
      return root?.pct ?? null;
    }
    case "net_rx":
      return m.network?.rx_bps ?? null;
    case "net_tx":
      return m.network?.tx_bps ?? null;
  }
}

export function appendSparks(prev: Sparks[string] | undefined, m: Metrics): Sparks[string] {
  const out: Sparks[string] = { ...prev };
  const t = m.ts / 1000;
  const cutoff = t - SPARK_WINDOW_S;
  for (const k of SPARK_METRICS) {
    const v = sparkValue(m, k);
    if (v === null || v === undefined) continue;
    const s = out[k] ?? { ts: [], values: [] };
    let start = 0;
    while (start < s.ts.length && (s.ts[start] ?? 0) < cutoff) start++;
    out[k] = { ts: [...s.ts.slice(start), t], values: [...s.values.slice(start), v] };
  }
  return out;
}

export const useStatus = create<StatusState>((set, get) => ({
  statuses: {},
  metrics: {},
  http: {},
  sparks: {},
  context: { context: "unknown", tunnel: "unknown" },
  loaded: false,
  init: async () => {
    const unsubs = await Promise.all([
      on<ServerStatus>("status:update", (s) =>
        set((st) => ({ statuses: { ...st.statuses, [s.server_id]: s } })),
      ),
      on<MetricsUpdate>("metrics:update", (u) =>
        set((st) => ({
          metrics: { ...st.metrics, [u.server_id]: u.metrics },
          sparks: { ...st.sparks, [u.server_id]: appendSparks(st.sparks[u.server_id], u.metrics) },
        })),
      ),
      on<ContextUpdate>("context:update", (context) => set({ context })),
      on<HttpUpdate>("http:update", (update) =>
        set((s) => ({ http: { ...s.http, [update.server_id]: update.checks } })),
      ),
    ]);
    try {
      const snap = await invoke<MonitorSnapshot>("monitor_snapshot");
      set({
        statuses: Object.fromEntries(snap.statuses.map((s) => [s.server_id, s])),
        metrics: Object.fromEntries(snap.metrics.map((m) => [m.server_id, m.metrics])),
        http: Object.fromEntries(snap.http.map((h) => [h.server_id, h.checks])),
        context: snap.context,
        loaded: true,
      });
      await Promise.all(snap.statuses.map((s) => get().loadSparks(s.server_id)));
    } catch {
      set({ loaded: true });
    }
    return () => unsubs.forEach((u) => u());
  },
  loadSparks: async (serverId) => {
    try {
      const series = await invoke<Series[]>("get_history", {
        serverId,
        metrics: [...SPARK_METRICS],
        rangeS: SPARK_WINDOW_S,
      });
      const entry: Sparks[string] = {};
      for (const s of series) entry[s.metric as SparkMetric] = { ts: s.ts, values: s.values };
      set((st) => ({
        sparks: {
          ...st.sparks,
          [serverId]: { ...entry, ...mergeNewer(entry, st.sparks[serverId]) },
        },
      }));
    } catch {
      /* history is optional */
    }
  },
}));

/** Keep live points that are newer than the loaded history. */
function mergeNewer(loaded: Sparks[string], live: Sparks[string] | undefined): Sparks[string] {
  if (!live) return {};
  const out: Sparks[string] = {};
  for (const k of SPARK_METRICS) {
    const l = loaded[k];
    const v = live[k];
    if (!v) continue;
    const lastLoaded = l?.ts[l.ts.length - 1] ?? 0;
    const idx = v.ts.findIndex((t) => t > lastLoaded);
    if (idx < 0) continue;
    out[k] = {
      ts: [...(l?.ts ?? []), ...v.ts.slice(idx)],
      values: [...(l?.values ?? []), ...v.values.slice(idx)],
    };
  }
  return out;
}

export const useServerStatus = (id: string) => useStatus((s) => s.statuses[id]);
export const useServerMetrics = (id: string) => useStatus((s) => s.metrics[id]);
