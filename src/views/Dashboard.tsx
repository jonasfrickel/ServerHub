import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
import { useConfig, useServers } from "../store/config";
import { useStatus } from "../store/status";
import { useUi } from "../store/ui";
import { ServerCard } from "../components/ServerCard";
import { ServerActions } from "../components/ServerActions";
import { HttpChips } from "../components/HttpChips";
import { startVpn } from "../lib/wireguard";
import { useNow } from "../lib/hooks";

export function EmptyServers() {
  const { openServerForm, setSshImportOpen } = useUi();
  return (
    <div className="h-full flex items-center justify-center">
      <div className="text-center max-w-sm">
        <div className="mono text-accent text-2xl mb-3">❯_</div>
        <h2 className="text-base font-semibold mb-1">{t("empty.noServers.title")}</h2>
        <p className="text-muted mb-4">{t("empty.noServers.body")}</p>
        <div className="flex gap-2 justify-center">
          <button className="btn btn-primary" onClick={() => openServerForm(null)}>
            + {t("nav.addServer")}
          </button>
          <button className="btn" onClick={() => setSshImportOpen(true)}>
            {t("nav.importSsh")}
          </button>
        </div>
      </div>
    </div>
  );
}

export function DashboardView() {
  const servers = useServers();
  const thresholds = useConfig((s) => s.view?.config.settings.thresholds);
  const { statuses, metrics, sparks, context } = useStatus();
  const navigate = useUi((s) => s.navigate);
  const now = useNow();
  if (servers.length === 0) return <EmptyServers />;
  if (!thresholds) return null;
  return (
    <div className="h-full overflow-auto p-5">
      <div className="grid gap-4 grid-cols-[repeat(auto-fill,minmax(360px,1fr))]">
        {servers.map((s) => (
          <ServerCard
            key={s.id}
            server={s}
            status={statuses[s.id]}
            metrics={metrics[s.id]}
            sparks={sparks[s.id]}
            thresholds={thresholds}
            context={context.context}
            now={now}
            onOpen={() => navigate({ kind: "server", id: s.id })}
            onRefresh={() => void invoke("refresh_server", { serverId: s.id, force: true })}
            onStartVpn={startVpn}
            actions={<ServerActions server={s} compact />}
            extra={<HttpChips serverId={s.id} />}
          />
        ))}
      </div>
    </div>
  );
}
