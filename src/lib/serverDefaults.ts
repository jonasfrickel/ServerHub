import type { CollectorKind } from "../types/generated/CollectorKind";
import type { ServerConfig } from "../types/generated/ServerConfig";

export const ALL_COLLECTORS: CollectorKind[] = [
  "cpu",
  "memory",
  "temperature",
  "disk",
  "network",
  "throttling",
  "docker",
  "wireguard",
  "system",
  "updates",
];

export function emptyServer(): ServerConfig {
  return {
    id: "",
    name: "",
    icon: null,
    color: null,
    group: null,
    user: "",
    port: 22,
    auth: "key",
    key_path: "~/.ssh/id_ed25519",
    network_aware: true,
    addresses: [{ type: "lan", host: "" }],
    collectors: ["cpu", "memory", "temperature", "disk", "network", "system"],
    wireguard_cmd: null,
    poll_interval_s: null,
    http_checks: [],
    links: [],
    tags: [],
    alerts: { enabled: null, temp_c: null, ram_pct: null, disk_pct: null, cpu_pct: null },
    linked: null,
  };
}
