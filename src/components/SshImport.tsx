import { useEffect, useState } from "react";
import { Modal } from "./Modal";
import { t } from "../i18n";
import { api, errorMessage } from "../lib/ipc";
import { useUi } from "../store/ui";
import type { SshHostEntry } from "../types/generated/SshHostEntry";

export function SshImportHost() {
  const open = useUi((s) => s.sshImportOpen);
  return open ? <SshImport /> : null;
}

function SshImport() {
  const { setSshImportOpen, toast } = useUi();
  const [hosts, setHosts] = useState<SshHostEntry[] | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const close = () => setSshImportOpen(false);

  useEffect(() => {
    api
      .listSshHosts()
      .then(setHosts)
      .catch((e) => {
        toast("error", errorMessage(e));
        setHosts([]);
      });
  }, [toast]);

  const toggle = (alias: string) =>
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(alias)) n.delete(alias);
      else n.add(alias);
      return n;
    });

  async function doImport() {
    try {
      await api.importSshHosts([...selected]);
      close();
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  return (
    <Modal
      title={t("sshImport.title")}
      onClose={close}
      width="max-w-2xl"
      footer={
        <>
          <button className="btn" onClick={close}>
            {t("common.cancel")}
          </button>
          <button className="btn btn-primary" disabled={selected.size === 0} onClick={doImport}>
            {t("sshImport.import", { count: selected.size })}
          </button>
        </>
      }
    >
      <p className="text-muted text-[12px] mb-3">{t("sshImport.body")}</p>
      {hosts === null ? (
        <p className="text-faint">{t("common.loading")}</p>
      ) : hosts.length === 0 ? (
        <p className="text-faint">{t("sshImport.none")}</p>
      ) : (
        <table className="w-full text-[12px]">
          <tbody>
            {hosts.map((h) => (
              <tr key={h.alias} className="border-t border-border">
                <td className="py-1.5 w-6">
                  <input
                    type="checkbox"
                    disabled={h.imported}
                    checked={h.imported || selected.has(h.alias)}
                    onChange={() => toggle(h.alias)}
                    aria-label={h.alias}
                  />
                </td>
                <td className="py-1.5 font-medium">{h.alias}</td>
                <td className="py-1.5 mono text-muted">
                  {h.user ? `${h.user}@` : ""}
                  {h.hostname}:{h.port}
                </td>
                <td className="py-1.5 mono text-faint truncate max-w-[220px]">
                  {h.identity_file ?? ""}
                </td>
                <td className="py-1.5 text-right text-ok">
                  {h.imported ? `✓ ${t("sshImport.imported")}` : ""}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Modal>
  );
}
