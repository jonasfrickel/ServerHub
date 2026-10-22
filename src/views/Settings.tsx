import { useEffect, useState, type ReactNode } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { Modal } from "../components/Modal";
import { t, type TKey } from "../i18n";
import { api, errorMessage } from "../lib/ipc";
import { withCredentialAccess } from "../lib/connect";
import { useConfig } from "../store/config";
import { useUi } from "../store/ui";
import type { AppInfo } from "../types/generated/AppInfo";
import type { ImportMode } from "../types/generated/ImportMode";
import type { ImportPreview } from "../types/generated/ImportPreview";
import type { Settings as SettingsT } from "../types/generated/Settings";
import type { TerminalKind } from "../types/generated/TerminalKind";
import type { ExternalTerminal } from "../types/generated/ExternalTerminal";
import type { NotificationSettings } from "../types/generated/NotificationSettings";
import type { Language } from "../types/generated/Language";
import { HostKeysPanel } from "../components/HostKeysPanel";

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="card p-4">
      <h2 className="text-[12px] font-semibold mb-3">{title}</h2>
      <div className="grid grid-cols-2 gap-x-4 gap-y-3">{children}</div>
    </section>
  );
}

function F({
  label,
  hint,
  children,
  wide,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
  wide?: boolean;
}) {
  return (
    <label className={`block ${wide ? "col-span-2" : ""}`}>
      <span className="label">{label}</span>
      {children}
      {hint && <span className="block text-[11px] text-faint mt-1">{hint}</span>}
    </label>
  );
}

function Check({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-[12px]">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      {label}
    </label>
  );
}

const TERMINALS: TerminalKind[] = ["integrated", "terminal_app", "iterm2", "ghostty"];
const EXTERNAL: ExternalTerminal[] = ["terminal_app", "iterm2", "ghostty"];
const NOTIF_FLAGS: (keyof NotificationSettings)[] = [
  "offline",
  "temperature",
  "ram",
  "disk",
  "cpu",
  "containers",
  "throttling",
  "http",
  "wireguard",
];

export function SettingsView() {
  const view = useConfig((s) => s.view);
  const toast = useUi((s) => s.toast);
  const [s, setS] = useState<SettingsT | null>(view ? structuredClone(view.config.settings) : null);
  const [exclude, setExclude] = useState(view?.config.settings.network_exclude.join(", ") ?? "");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [importState, setImportState] = useState<{
    path: string;
    mode: ImportMode;
    preview: ImportPreview | null;
  } | null>(null);

  useEffect(() => {
    api
      .appInfo()
      .then(setInfo)
      .catch(() => undefined);
  }, []);

  if (!view || !s) return null;
  const servers = view.config.servers;
  const up = (patch: Partial<SettingsT>) => setS({ ...s, ...patch });

  async function chooseSyncFolder() {
    const folder = await open({ directory: true, multiple: false });
    if (typeof folder === "string") up({ config_sync_dir: folder });
  }

  async function synchronize() {
    try {
      const result = await api.synchronizeConfig();
      if (result.status === "review" || result.status === "conflict") {
        if (result.status === "conflict") toast("error", t("sync.conflict"));
        await loadPreview(result.path, "replace");
      } else toast("success", t(result.status === "uploaded" ? "sync.uploaded" : "sync.unchanged"));
    } catch (error) {
      toast("error", errorMessage(error));
    }
  }

  async function saveAll() {
    if (!s) return;
    try {
      if (s.notifications.enabled && !(await isPermissionGranted())) {
        const permission = await requestPermission();
        if (permission !== "granted") {
          toast("error", t("settings.notificationsDenied"));
        }
      }
      const updated = await withCredentialAccess(() =>
        api.saveSettings({
          ...s,
          network_exclude: exclude
            .split(",")
            .map((x) => x.trim())
            .filter(Boolean),
        }),
      );
      useConfig.getState().set(updated);
      toast("success", t("settings.saved"));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  async function detectGateway() {
    if (!s) return;
    const mac = await api.detectGatewayMac().catch(() => null);
    if (mac) up({ home_network: { ...s.home_network, gateway_mac: mac } });
    else toast("error", t("settings.detectFailed"));
  }

  async function doExport() {
    const path = await save({
      defaultPath: "serverhub-config.yaml",
      filters: [{ name: "YAML", extensions: ["yaml", "yml"] }],
    });
    if (!path) return;
    try {
      await api.exportConfig(path);
      toast("success", path);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  async function loadPreview(path: string, mode: ImportMode) {
    try {
      const preview = await api.importPreview(path, mode);
      setImportState({ path, mode, preview });
    } catch (e) {
      toast("error", errorMessage(e));
      setImportState(null);
    }
  }

  async function doImportPick() {
    const path = await open({
      multiple: false,
      filters: [{ name: "YAML", extensions: ["yaml", "yml"] }],
    });
    if (typeof path === "string") await loadPreview(path, "merge");
  }

  async function applyImport() {
    if (!importState) return;
    try {
      const v = await api.importApply(importState.path, importState.mode);
      useConfig.getState().set(v);
      setS(structuredClone(v.config.settings));
      setExclude(v.config.settings.network_exclude.join(", "));
      setImportState(null);
      toast("success", t("settings.saved"));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  const wg = s.wireguard;
  const th = s.thresholds;
  const n = s.notifications;

  return (
    <div className="h-full overflow-auto">
      <div className="max-w-3xl mx-auto p-6 space-y-4">
        <div className="flex items-center">
          <h1 className="text-lg font-semibold">{t("settings.title")}</h1>
          <button className="btn btn-primary ml-auto" onClick={saveAll}>
            {t("common.save")}
          </button>
        </div>

        <Group title={t("vault.title")}>
          <div className="col-span-2">
            <Check
              label={t("vault.requireDeviceAuth")}
              checked={s.require_device_auth}
              onChange={(checked) => up({ require_device_auth: checked })}
            />
          </div>
          {s.require_device_auth && (
            <div className="col-span-2 flex gap-2">
              <button
                className="btn"
                disabled={!view.config.settings.require_device_auth}
                onClick={() =>
                  void api.unlockCredentials().catch((error) => toast("error", errorMessage(error)))
                }
              >
                {t("vault.unlockCredentials")}
              </button>
              <button
                className="btn"
                disabled={!view.config.settings.require_device_auth}
                onClick={() =>
                  void api
                    .lockCredentials()
                    .then(() => toast("success", t("vault.credentialsLocked")))
                    .catch((error) => toast("error", errorMessage(error)))
                }
              >
                {t("vault.lockCredentials")}
              </button>
            </div>
          )}
          <F label={t("vault.provider")}>
            <select
              className="input"
              value={s.secret_provider}
              onChange={(event) =>
                up({ secret_provider: event.target.value as SettingsT["secret_provider"] })
              }
            >
              <option value="keychain">{t("vault.keychain")}</option>
              <option value="bitwarden">Bitwarden / Vaultwarden</option>
            </select>
          </F>
          {s.secret_provider === "bitwarden" && (
            <>
              <F label={t("vault.cli")}>
                <input
                  className="input mono"
                  value={s.bitwarden_cli}
                  onChange={(event) => up({ bitwarden_cli: event.target.value })}
                />
              </F>
              <div className="col-span-2 flex gap-2">
                <button
                  className="btn"
                  disabled={
                    view.config.settings.secret_provider !== "bitwarden" ||
                    view.config.settings.bitwarden_cli !== s.bitwarden_cli
                  }
                  onClick={() =>
                    void api
                      .unlockVault()
                      .then((unlocked) => {
                        if (unlocked) toast("success", t("vault.unlocked"));
                      })
                      .catch((error) => toast("error", errorMessage(error)))
                  }
                >
                  {t("vault.unlock")}
                </button>
                <button
                  className="btn"
                  disabled={view.config.settings.secret_provider !== "bitwarden"}
                  onClick={() =>
                    void api
                      .lockVault()
                      .then(() => toast("success", t("vault.locked")))
                      .catch((error) => toast("error", errorMessage(error)))
                  }
                >
                  {t("vault.lock")}
                </button>
              </div>
            </>
          )}
        </Group>

        <Group title={t("sync.title")}>
          <div className="col-span-2">
            <Check
              label={t("sync.enabled")}
              checked={s.config_sync_dir !== null}
              onChange={(enabled) => {
                if (enabled) void chooseSyncFolder();
                else up({ config_sync_dir: null });
              }}
            />
          </div>
          {s.config_sync_dir !== null && (
            <>
              <F label={t("sync.folder")} wide>
                <div className="flex gap-2">
                  <input
                    className="input mono"
                    aria-label={t("sync.folder")}
                    readOnly
                    value={s.config_sync_dir ?? ""}
                  />
                  <button type="button" className="btn" onClick={() => void chooseSyncFolder()}>
                    {t("sync.choose")}
                  </button>
                </div>
              </F>
              <button
                className="btn"
                disabled={view.config.settings.config_sync_dir !== s.config_sync_dir}
                onClick={() => void synchronize()}
              >
                {t("sync.now")}
              </button>
            </>
          )}
        </Group>

        <Group title={t("settings.general")}>
          <F label={t("settings.language")}>
            <select
              className="input"
              value={s.language}
              onChange={(e) => up({ language: e.target.value as Language })}
            >
              <option value="en" lang="en">
                English
              </option>
              <option value="de" lang="de">
                Deutsch
              </option>
            </select>
          </F>
          <F label={t("settings.pollInterval")}>
            <input
              className="input mono"
              type="number"
              min={15}
              max={60}
              value={s.poll_interval_s}
              onChange={(e) => up({ poll_interval_s: Number(e.target.value) })}
            />
          </F>
          <F label={t("settings.retention")}>
            <input
              className="input mono"
              type="number"
              min={1}
              max={168}
              value={s.history_retention_h}
              onChange={(e) => up({ history_retention_h: Number(e.target.value) })}
            />
          </F>
          <F label={t("settings.defaultTerminal")}>
            <select
              className="input"
              value={s.default_terminal}
              onChange={(e) => up({ default_terminal: e.target.value as TerminalKind })}
            >
              {TERMINALS.map((x) => (
                <option key={x} value={x}>
                  {t(`terminal.${x}` as TKey)}
                </option>
              ))}
            </select>
          </F>
          <F label={t("settings.externalTerminal")}>
            <select
              className="input"
              value={s.external_terminal}
              onChange={(e) => up({ external_terminal: e.target.value as ExternalTerminal })}
            >
              {EXTERNAL.map((x) => (
                <option key={x} value={x}>
                  {t(`terminal.${x}` as TKey)}
                </option>
              ))}
            </select>
          </F>
          <F label={t("settings.launcherShortcut")} hint={t("settings.launcherShortcutHint")}>
            <input
              className="input mono"
              value={s.launcher_shortcut}
              onChange={(e) => up({ launcher_shortcut: e.target.value })}
            />
          </F>
          <F label={t("settings.networkExclude")}>
            <input
              className="input mono"
              value={exclude}
              onChange={(e) => setExclude(e.target.value)}
            />
          </F>
          <div className="col-span-2">
            <Check
              label={t("settings.systemKnownHosts")}
              checked={s.use_system_known_hosts}
              onChange={(v) => up({ use_system_known_hosts: v })}
            />
          </div>
        </Group>

        <Group title={t("settings.homeNetwork")}>
          <F label={t("settings.gatewayMac")}>
            <div className="flex gap-2">
              <input
                className="input mono"
                placeholder="aa:bb:cc:dd:ee:ff"
                value={s.home_network.gateway_mac ?? ""}
                onChange={(e) =>
                  up({ home_network: { ...s.home_network, gateway_mac: e.target.value || null } })
                }
              />
              <button className="btn whitespace-nowrap" onClick={detectGateway}>
                {t("settings.detectGateway")}
              </button>
            </div>
          </F>
          <F label={t("settings.probeServer")}>
            <select
              className="input"
              value={s.home_network.probe_server ?? ""}
              onChange={(e) =>
                up({ home_network: { ...s.home_network, probe_server: e.target.value || null } })
              }
            >
              <option value="">{t("common.none")}</option>
              {servers.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.name}
                </option>
              ))}
            </select>
          </F>
        </Group>

        <Group title={t("settings.wireguard")}>
          <F label={t("settings.wgConf")} wide>
            <input
              className="input mono"
              placeholder="~/wireguard/home.conf"
              value={wg.conf_path ?? ""}
              onChange={(e) => up({ wireguard: { ...wg, conf_path: e.target.value || null } })}
            />
          </F>
          <F label={t("settings.wgUp")} wide>
            <input
              className="input mono"
              value={wg.up_cmd}
              onChange={(e) => up({ wireguard: { ...wg, up_cmd: e.target.value } })}
            />
          </F>
          <F label={t("settings.wgDown")} wide>
            <input
              className="input mono"
              value={wg.down_cmd}
              onChange={(e) => up({ wireguard: { ...wg, down_cmd: e.target.value } })}
            />
          </F>
          <F label={t("settings.wgStatus")} wide>
            <input
              className="input mono"
              value={wg.status_cmd}
              onChange={(e) => up({ wireguard: { ...wg, status_cmd: e.target.value } })}
            />
          </F>
          <F label={t("settings.wgPrivilege")}>
            <select
              className="input"
              value={wg.privilege_mode}
              onChange={(e) =>
                up({
                  wireguard: { ...wg, privilege_mode: e.target.value as typeof wg.privilege_mode },
                })
              }
            >
              <option value="osascript">{t("settings.wgPrivilege.osascript")}</option>
              <option value="sudoers">{t("settings.wgPrivilege.sudoers")}</option>
              <option value="touch_id">{t("settings.wgPrivilege.touch_id")}</option>
            </select>
          </F>
          <F label={t("settings.wgCheckHost")}>
            <input
              className="input mono"
              value={wg.check_host}
              onChange={(e) => up({ wireguard: { ...wg, check_host: e.target.value } })}
            />
          </F>
        </Group>

        <Group title={t("settings.thresholds")}>
          {(
            [
              ["temp_c", "settings.tempC"],
              ["ram_pct", "settings.ramPct"],
              ["disk_pct", "settings.diskPct"],
              ["cpu_pct", "settings.cpuPct"],
            ] as const
          ).map(([k, label]) => (
            <F key={k} label={t(label)}>
              <input
                className="input mono"
                type="number"
                value={th[k]}
                onChange={(e) => up({ thresholds: { ...th, [k]: Number(e.target.value) } })}
              />
            </F>
          ))}
        </Group>

        <Group title={t("settings.notifications")}>
          <div className="col-span-2">
            <Check
              label={t("settings.notif.enabled")}
              checked={n.enabled}
              onChange={(v) => up({ notifications: { ...n, enabled: v } })}
            />
          </div>
          {NOTIF_FLAGS.map((k) => (
            <Check
              key={k}
              label={t(`settings.notif.${k}` as TKey)}
              checked={n[k] as boolean}
              onChange={(v) => up({ notifications: { ...n, [k]: v } })}
            />
          ))}
          <F label={t("settings.notif.certDays")}>
            <input
              className="input mono"
              type="number"
              value={n.cert_expiry_days}
              onChange={(e) =>
                up({ notifications: { ...n, cert_expiry_days: Number(e.target.value) } })
              }
            />
          </F>
          <F label={t("settings.notif.debounce")}>
            <input
              className="input mono"
              type="number"
              value={n.debounce_min}
              onChange={(e) =>
                up({ notifications: { ...n, debounce_min: Number(e.target.value) } })
              }
            />
          </F>
        </Group>

        <HostKeysPanel />

        <section className="card p-4 space-y-2">
          <h2 className="text-[12px] font-semibold">{t("settings.configFile")}</h2>
          <div className="mono text-[12px] text-muted select-text">{view.path}</div>
          <div className="flex gap-2">
            <button className="btn" onClick={doExport}>
              {t("settings.exportConfig")}
            </button>
            <button className="btn" onClick={doImportPick}>
              {t("settings.importConfig")}
            </button>
            <button
              className="btn"
              onClick={() =>
                api
                  .reloadConfig()
                  .then((v) => {
                    setS(structuredClone(v.config.settings));
                    setExclude(v.config.settings.network_exclude.join(", "));
                  })
                  .catch((e) => toast("error", errorMessage(e)))
              }
            >
              {t("config.reload")}
            </button>
          </div>
          {info && (
            <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-[12px] pt-2">
              <dt className="text-muted">{t("settings.dataDir")}</dt>
              <dd className="mono select-text">{info.data_dir}</dd>
              <dt className="text-muted">{t("settings.secretStore")}</dt>
              <dd className="mono">{info.secret_store}</dd>
              <dt className="text-muted">{t("settings.about")}</dt>
              <dd className="mono">
                ServerHub {info.version} · {info.platform}
              </dd>
            </dl>
          )}
        </section>
      </div>

      {importState?.preview && (
        <Modal
          title={t("settings.importPreview")}
          onClose={() => setImportState(null)}
          footer={
            <>
              <button className="btn" onClick={() => setImportState(null)}>
                {t("common.cancel")}
              </button>
              <button
                className={`btn ${importState.mode === "replace" ? "btn-danger" : "btn-primary"}`}
                onClick={applyImport}
              >
                {t("common.apply")}
              </button>
            </>
          }
        >
          <div className="space-y-3 text-[12px]">
            <div className="mono text-muted break-all">{importState.path}</div>
            <F label={t("settings.importMode")} wide>
              <select
                className="input"
                value={importState.mode}
                onChange={(e) => loadPreview(importState.path, e.target.value as ImportMode)}
              >
                <option value="merge">{t("settings.importMode.merge")}</option>
                <option value="replace">{t("settings.importMode.replace")}</option>
              </select>
            </F>
            {(
              [
                ["added", "settings.import.added", "text-ok"],
                ["updated", "settings.import.updated", "text-warn"],
                ["removed", "settings.import.removed", "text-err"],
              ] as const
            ).map(([k, label, color]) => (
              <div key={k}>
                <span className="label">{t(label)}</span>
                <span className={`mono ${color}`}>
                  {importState.preview?.[k].length
                    ? importState.preview[k].join(", ")
                    : t("common.none")}
                </span>
              </div>
            ))}
            {importState.preview.settings_changed && (
              <div className="text-warn">▲ {t("settings.import.settingsChanged")}</div>
            )}
            {importState.preview.links_changed && (
              <div className="text-warn">▲ {t("settings.import.linksChanged")}</div>
            )}
          </div>
        </Modal>
      )}
    </div>
  );
}
