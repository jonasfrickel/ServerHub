import { t } from "../i18n";
import { useServers } from "../store/config";
import { useUi } from "../store/ui";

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
  const navigate = useUi((s) => s.navigate);
  if (servers.length === 0) return <EmptyServers />;
  return (
    <div className="h-full overflow-auto p-5">
      <div className="grid gap-4 grid-cols-[repeat(auto-fill,minmax(340px,1fr))]">
        {servers.map((s) => (
          <button
            key={s.id}
            className="card p-4 text-left hover:border-border-strong"
            onClick={() => navigate({ kind: "server", id: s.id })}
          >
            <div className="font-semibold">
              {s.icon} {s.name}
            </div>
            <div className="mono text-muted text-[12px]">
              {s.user}@{s.addresses[0]?.host}:{s.port}
            </div>
          </button>
        ))}
      </div>
    </div>
  );
}
