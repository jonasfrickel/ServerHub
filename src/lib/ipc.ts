import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppInfo } from "../types/generated/AppInfo";
import type { ConfigView } from "../types/generated/ConfigView";
import type { ImportMode } from "../types/generated/ImportMode";
import type { ImportPreview } from "../types/generated/ImportPreview";
import type { SecretKind } from "../types/generated/SecretKind";
import type { ServerConfig } from "../types/generated/ServerConfig";
import type { Settings } from "../types/generated/Settings";
import type { UserError } from "../types/generated/UserError";
import { t, tDyn } from "../i18n";

export function isUserError(e: unknown): e is UserError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** Human-readable message for any error thrown by `invoke`. */
export function errorMessage(e: unknown): string {
  if (isUserError(e)) return e.message || tDyn(`error.${e.kind}`, t("error.generic"));
  if (e instanceof Error) return e.message;
  if (typeof e === "string") return e;
  return t("error.generic");
}

export const api = {
  appInfo: () => invoke<AppInfo>("get_app_info"),
  getConfig: () => invoke<ConfigView>("get_config"),
  reloadConfig: () => invoke<ConfigView>("reload_config"),
  saveSettings: (settings: Settings) => invoke<ConfigView>("save_settings", { settings }),
  upsertServer: (server: ServerConfig, isNew: boolean) =>
    invoke<ConfigView>("upsert_server", { server, isNew }),
  deleteServer: (id: string) => invoke<ConfigView>("delete_server", { id }),
  reorderServers: (ids: string[]) => invoke<ConfigView>("reorder_servers", { ids }),
  setSecret: (serverId: string, kind: SecretKind, value: string) =>
    invoke<null>("set_secret", { serverId, kind, value }),
  deleteSecret: (serverId: string, kind: SecretKind) =>
    invoke<null>("delete_secret", { serverId, kind }),
  exportConfig: (path: string) => invoke<null>("export_config", { path }),
  importPreview: (path: string, mode: ImportMode) =>
    invoke<ImportPreview>("import_preview", { path, mode }),
  importApply: (path: string, mode: ImportMode) =>
    invoke<ConfigView>("import_apply", { path, mode }),
  detectGatewayMac: () => invoke<string | null>("detect_gateway_mac"),
};

export const EVENTS = {
  config: "config:update",
} as const;

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}
