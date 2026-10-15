import { useCallback, useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { t } from "../i18n";
import { confirm } from "../lib/confirm";
import { fmtTime } from "../lib/format";
import { api, errorMessage } from "../lib/ipc";
import { useServers } from "../store/config";
import { useUi } from "../store/ui";
import type { AuditAction } from "../types/generated/AuditAction";
import type { AuditEntry } from "../types/generated/AuditEntry";
import type { AuditFilter } from "../types/generated/AuditFilter";

const ACTIONS: AuditAction[] = [
  "terminal_open",
  "terminal_close",
  "external_terminal",
  "sftp_upload",
  "sftp_download",
  "sftp_mkdir",
  "sftp_rename",
  "sftp_delete",
  "wireguard_up",
  "wireguard_down",
  "command",
  "host_key_trusted",
  "host_key_removed",
  "secret_set",
  "secret_deleted",
  "ssh_import",
  "metric_error",
  "history_cleared",
  "audit_cleared",
];

export function AuditLogView() {
  const servers = useServers();
  const toast = useUi((s) => s.toast);
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [filter, setFilter] = useState<AuditFilter>({
    server_id: null,
    action: null,
    search: null,
    since: null,
    until: null,
    limit: 1000,
  });

  const load = useCallback(() => {
    api
      .auditQuery(filter)
      .then(setEntries)
      .catch((e) => toast("error", errorMessage(e)));
  }, [filter, toast]);

  useEffect(() => {
    const id = setTimeout(load, 150);
    return () => clearTimeout(id);
  }, [load]);

  async function exportCsv() {
    const path = await save({
      defaultPath: "serverhub-audit.csv",
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    if (!path) return;
    try {
      const n = await api.auditExport(path, filter);
      toast("success", t("audit.exported", { count: n }));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  async function clear() {
    const ok = await confirm({
      title: t("audit.clearTitle"),
      body: t("audit.clearBody"),
      confirmLabel: t("audit.clear"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.auditClear();
      load();
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  const name = (id: string | null) =>
    id ? (servers.find((s) => s.id === id)?.name ?? id) : t("common.none");

  return (
    <div className="h-full flex flex-col">
      <div className="p-4 border-b border-border flex flex-wrap gap-2 items-center">
        <h1 className="text-[14px] font-semibold mr-2">{t("audit.title")}</h1>
        <select
          className="input w-40"
          value={filter.server_id ?? ""}
          onChange={(e) => setFilter({ ...filter, server_id: e.target.value || null })}
        >
          <option value="">{t("audit.allServers")}</option>
          {servers.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
        <select
          className="input w-44"
          value={filter.action ?? ""}
          onChange={(e) => setFilter({ ...filter, action: e.target.value || null })}
        >
          <option value="">{t("audit.allActions")}</option>
          {ACTIONS.map((a) => (
            <option key={a} value={a}>
              {a}
            </option>
          ))}
        </select>
        <input
          className="input w-56"
          placeholder={t("common.search")}
          value={filter.search ?? ""}
          onChange={(e) => setFilter({ ...filter, search: e.target.value || null })}
        />
        <div className="ml-auto flex gap-2">
          <button className="btn" onClick={load}>
            {t("common.refresh")}
          </button>
          <button className="btn" onClick={exportCsv}>
            {t("audit.exportCsv")}
          </button>
          <button className="btn btn-danger" onClick={clear}>
            {t("audit.clear")}
          </button>
        </div>
      </div>
      <div className="flex-1 overflow-auto">
        {entries.length === 0 ? (
          <p className="p-6 text-faint">{t("audit.empty")}</p>
        ) : (
          <table className="w-full text-[12px]">
            <thead className="sticky top-0 bg-surface text-muted text-left">
              <tr>
                <th className="px-4 py-2 font-medium">{t("audit.time")}</th>
                <th className="px-2 py-2 font-medium">{t("audit.server")}</th>
                <th className="px-2 py-2 font-medium">{t("audit.action")}</th>
                <th className="px-2 py-2 font-medium">{t("audit.detail")}</th>
                <th className="px-2 py-2 font-medium">{t("audit.result")}</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((e) => (
                <tr key={e.id} className="border-t border-border hover:bg-surface/60">
                  <td className="px-4 py-1.5 mono text-muted whitespace-nowrap">{fmtTime(e.ts)}</td>
                  <td className="px-2 py-1.5">{name(e.server_id)}</td>
                  <td className="px-2 py-1.5 mono text-accent">{e.action}</td>
                  <td className="px-2 py-1.5 mono break-all select-text">{e.detail}</td>
                  <td
                    className={`px-2 py-1.5 mono whitespace-nowrap ${
                      e.result === "ok" ? "text-ok" : "text-err"
                    }`}
                  >
                    {e.result === "ok" ? "✓ ok" : `✕ ${e.result}`}
                    {e.exit_code !== null && e.exit_code !== 0 ? ` (${e.exit_code})` : ""}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
