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
import type { ConnectionTest } from "../types/generated/ConnectionTest";
import type { HostKeyEntry } from "../types/generated/HostKeyEntry";
import type { SshHostEntry } from "../types/generated/SshHostEntry";
import type { AuditEntry } from "../types/generated/AuditEntry";
import type { AuditFilter } from "../types/generated/AuditFilter";
import type { ExternalLaunch } from "../types/generated/ExternalLaunch";
import { t, tDyn } from "../i18n";

export function isUserError(e: unknown): e is UserError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** Human-readable message for any error thrown by `invoke`. */
export function errorMessage(e: unknown): string {
  if (isUserError(e)) {
    if (e.kind === "config_invalid") return e.message || t("error.config_invalid");
    return tDyn(`error.${e.kind}`, e.message || t("error.generic"));
  }
  if (e instanceof Error) return e.message;
  if (typeof e === "string") return e;
  return t("error.generic");
}

export const api = {
  upsertLink: (
    link: import("../types/generated/Link").Link,
    serverId: string | null,
    previous: import("../types/generated/LinkLocation").LinkLocation | null,
  ) => invoke<ConfigView>("upsert_link", { link, serverId, previous }),
  deleteLink: (location: import("../types/generated/LinkLocation").LinkLocation) =>
    invoke<ConfigView>("delete_link", { location }),
  synchronizeConfig: () =>
    invoke<import("../types/generated/ConfigSyncResult").ConfigSyncResult>("synchronize_config"),
  unlockCredentials: () => invoke<boolean>("unlock_credentials"),
  lockCredentials: () => invoke<null>("lock_credentials"),
  unlockVault: () => invoke<boolean>("unlock_vault"),
  lockVault: () => invoke<null>("lock_vault"),
  appInfo: () => invoke<AppInfo>("get_app_info"),
  getConfig: () => invoke<ConfigView>("get_config"),
  checkSecret: (serverId: string, kind: SecretKind) =>
    invoke<boolean>("check_secret", { serverId, kind }),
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
  testConnection: (serverId: string) => invoke<ConnectionTest>("test_connection", { serverId }),
  trustHostKey: (serverId: string | null, host: string, port: number, fingerprint: string) =>
    invoke<null>("trust_host_key", { serverId, host, port, fingerprint }),
  removeHostKey: (host: string, port: number) => invoke<number>("remove_host_key", { host, port }),
  listHostKeys: () => invoke<HostKeyEntry[]>("list_host_keys"),
  provideSecret: (serverId: string, kind: SecretKind, value: string, remember: boolean) =>
    invoke<null>("provide_secret", { serverId, kind, value, remember }),
  listSshHosts: () => invoke<SshHostEntry[]>("list_ssh_hosts"),
  importSshHosts: (aliases: string[]) => invoke<ConfigView>("import_ssh_hosts", { aliases }),
  auditQuery: (filter: AuditFilter) => invoke<AuditEntry[]>("audit_query", { filter }),
  auditExport: (path: string, filter: AuditFilter) =>
    invoke<number>("audit_export", { path, filter }),
  auditClear: () => invoke<number>("audit_clear"),
  openExternal: (
    serverId: string,
    app?: import("../types/generated/ExternalTerminal").ExternalTerminal,
  ) => invoke<ExternalLaunch>("open_external", { serverId, app }),
};

export const EVENTS = {
  config: "config:update",
} as const;

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}
