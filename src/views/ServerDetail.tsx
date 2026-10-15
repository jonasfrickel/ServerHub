import { useState } from "react";
import { t } from "../i18n";
import { withConnect } from "../lib/connect";
import { api, errorMessage } from "../lib/ipc";
import { useServer } from "../store/config";
import { useUi } from "../store/ui";

export function ServerDetailView({ id }: { id: string }) {
  const server = useServer(id);
  const { openServerForm, toast } = useUi();
  const [busy, setBusy] = useState(false);
  if (!server) return null;

  async function test() {
    setBusy(true);
    try {
      const r = await withConnect(id, () => api.testConnection(id));
      toast(
        "success",
        t("conn.testOk", { target: `${r.user}@${r.host}:${r.port}`, remote: r.remote }),
      );
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="h-full overflow-auto p-5">
      <div className="flex items-center gap-3 mb-4">
        <h1 className="text-lg font-semibold">
          {server.icon} {server.name}
        </h1>
        <span className="mono text-muted text-[12px]">
          {server.user}@{server.addresses[0]?.host}:{server.port}
        </span>
        <div className="ml-auto flex gap-2">
          <button className="btn" onClick={test} disabled={busy}>
            {t("conn.test")}
          </button>
          <button className="btn" onClick={() => openServerForm(id)}>
            {t("detail.edit")}
          </button>
        </div>
      </div>
    </div>
  );
}
