import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { on, errorMessage } from "../lib/ipc";
import { fmtTime } from "../lib/format";
import { confirm } from "../lib/confirm";
import { t } from "../i18n";
import { useUi } from "../store/ui";
import type { AlertRecord } from "../types/generated/AlertRecord";
import type { AlertUpdate } from "../types/generated/AlertUpdate";

export function AlertsView() {
  const [alerts, setAlerts] = useState<AlertRecord[]>([]);
  const toast = useUi((s) => s.toast);
  useEffect(() => {
    void invoke<AlertRecord[]>("list_alerts")
      .then(setAlerts)
      .catch((e) => toast("error", errorMessage(e)));
    const unsub = on<AlertUpdate>("alert", ({ alert }) => setAlerts((all) => [alert, ...all]));
    return () => {
      void unsub.then((fn) => fn());
    };
  }, [toast]);

  async function clear() {
    if (
      !(await confirm({
        title: t("alerts.clear"),
        body: t("alerts.clearConfirm"),
        danger: true,
      }))
    )
      return;
    try {
      await invoke("clear_alerts");
      setAlerts([]);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  return (
    <div className="h-full overflow-auto p-5">
      <header className="flex items-center mb-4">
        <h1 className="text-lg font-semibold">{t("nav.alerts")}</h1>
        <button className="btn btn-danger ml-auto" onClick={() => void clear()}>
          {t("alerts.clear")}
        </button>
      </header>
      {alerts.length === 0 && <p className="text-muted">{t("alerts.empty")}</p>}
      <div className="space-y-2">
        {alerts.map((a) => (
          <div key={a.id} className="card p-3 flex gap-3">
            <span
              className={
                a.severity === "critical"
                  ? "text-err"
                  : a.severity === "warning"
                    ? "text-warn"
                    : "text-ok"
              }
            >
              {a.recovery ? "●" : "▲"}
            </span>
            <div className="flex-1">
              <div className="font-medium">{a.title}</div>
              <div className="text-muted text-xs">{a.body}</div>
            </div>
            <time className="mono text-muted text-xs">{fmtTime(a.ts)}</time>
          </div>
        ))}
      </div>
    </div>
  );
}
