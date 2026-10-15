import { useCallback, useEffect, useState } from "react";
import { t } from "../i18n";
import { confirm } from "../lib/confirm";
import { api, errorMessage } from "../lib/ipc";
import { useUi } from "../store/ui";
import type { HostKeyEntry } from "../types/generated/HostKeyEntry";

export function HostKeysPanel() {
  const [keys, setKeys] = useState<HostKeyEntry[]>([]);
  const toast = useUi((s) => s.toast);
  const load = useCallback(() => {
    api
      .listHostKeys()
      .then(setKeys)
      .catch((e) => toast("error", errorMessage(e)));
  }, [toast]);

  useEffect(load, [load]);

  async function remove(k: HostKeyEntry) {
    const ok = await confirm({
      title: t("hostkey.removeTitle"),
      body: t("hostkey.removeBody", { host: k.host, port: k.port }),
      confirmLabel: t("common.remove"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.removeHostKey(k.host, k.port);
      load();
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  return (
    <section className="card p-4">
      <h2 className="text-[12px] font-semibold mb-3">{t("settings.hostKeys")}</h2>
      {keys.length === 0 ? (
        <p className="text-faint text-[12px]">{t("hostkey.none")}</p>
      ) : (
        <table className="w-full text-[12px]">
          <tbody>
            {keys.map((k) => (
              <tr key={`${k.host}:${k.port}:${k.fingerprint}`} className="border-t border-border">
                <td className="py-1.5 mono">
                  {k.host}:{k.port}
                </td>
                <td className="py-1.5 text-muted mono">{k.algorithm}</td>
                <td className="py-1.5 mono text-muted break-all select-text">{k.fingerprint}</td>
                <td className="py-1.5 text-right">
                  <button className="btn btn-ghost text-err" onClick={() => remove(k)}>
                    {t("common.remove")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
