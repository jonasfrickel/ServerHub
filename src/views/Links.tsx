import { useState, type FormEvent } from "react";
import { ArrowUpRight, Link as LinkIcon, Pencil, Plus, Search, Trash2 } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Modal } from "../components/Modal";
import { collectLinks, pickUrl, type LinkRecord } from "../lib/links";
import { api, errorMessage } from "../lib/ipc";
import { confirm } from "../lib/confirm";
import { useConfig } from "../store/config";
import { useStatus } from "../store/status";
import { useUi } from "../store/ui";
import { t } from "../i18n";
import type { Link } from "../types/generated/Link";
import type { ServerConfig } from "../types/generated/ServerConfig";

function LinkEditor({
  record,
  servers,
  close,
}: {
  record: LinkRecord | null;
  servers: ServerConfig[];
  close: () => void;
}) {
  const [draft, setDraft] = useState<Link>(() =>
    record
      ? structuredClone(record.link)
      : { name: "", icon: null, url: null, lan_url: null, public_url: null },
  );
  const [serverId, setServerId] = useState(record?.location.server_id ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const field = (key: "url" | "lan_url" | "public_url", label: string) => (
    <label className="block">
      <span className="label">{label}</span>
      <input
        className="input mono"
        type="url"
        placeholder="https://"
        value={draft[key] ?? ""}
        onChange={(event) => setDraft({ ...draft, [key]: event.target.value.trim() || null })}
      />
    </label>
  );
  async function save(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    try {
      const updated = await api.upsertLink(
        { ...draft, name: draft.name.trim(), icon: draft.icon?.trim() || null },
        serverId || null,
        record?.location ?? null,
      );
      useConfig.getState().set(updated);
      close();
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      title={t(record ? "links.edit" : "links.add")}
      onClose={() => {
        if (!busy) close();
      }}
    >
      <form onSubmit={(event) => void save(event)} className="space-y-4">
        <div className="grid grid-cols-[64px_minmax(0,1fr)] gap-3">
          <label>
            <span className="label">{t("link.icon")}</span>
            <input
              className="input text-center"
              value={draft.icon ?? ""}
              maxLength={8}
              onChange={(event) => setDraft({ ...draft, icon: event.target.value || null })}
            />
          </label>
          <label>
            <span className="label">{t("link.name")}</span>
            <input
              className="input"
              required
              autoFocus
              value={draft.name}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
            />
          </label>
        </div>
        <label className="block">
          <span className="label">{t("links.assignment")}</span>
          <select
            className="input"
            value={serverId}
            onChange={(event) => setServerId(event.target.value)}
          >
            <option value="">{t("links.general")}</option>
            {servers.map((server) => (
              <option key={server.id} value={server.id}>
                {server.name}
              </option>
            ))}
          </select>
        </label>
        {field("url", t("http.url"))}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          {field("lan_url", t("http.lanUrl"))}
          {field("public_url", t("http.publicUrl"))}
        </div>
        {error && (
          <div role="alert" className="text-xs text-err break-words">
            {error}
          </div>
        )}
        <footer className="flex justify-end gap-2 pt-3 border-t border-border">
          <button type="button" className="btn" disabled={busy} onClick={close}>
            {t("common.cancel")}
          </button>
          <button type="submit" className="btn btn-primary" disabled={busy}>
            {t("common.save")}
          </button>
        </footer>
      </form>
    </Modal>
  );
}

export function LinksView({ create = false }: { create?: boolean }) {
  const config = useConfig((state) => state.view?.config);
  const context = useStatus((state) => state.context.context);
  const toast = useUi((state) => state.toast);
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState("all");
  const [editor, setEditor] = useState<LinkRecord | null | undefined>(create ? null : undefined);
  if (!config) return null;
  const records = collectLinks(config).filter(
    (record) =>
      (scope === "all" ||
        (scope === "general"
          ? record.location.server_id === null
          : record.location.server_id === scope)) &&
      `${record.link.name} ${record.serverName ?? ""} ${record.link.url ?? ""} ${record.link.lan_url ?? ""} ${record.link.public_url ?? ""}`
        .toLocaleLowerCase()
        .includes(query.toLocaleLowerCase()),
  );
  async function remove(record: LinkRecord) {
    const approved = await confirm({
      title: t("links.deleteTitle"),
      body: t("links.deleteBody", { name: record.link.name }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (!approved) return;
    try {
      useConfig.getState().set(await api.deleteLink(record.location));
    } catch (error) {
      toast("error", errorMessage(error));
    }
  }
  return (
    <div className="h-full overflow-auto p-5">
      <header className="flex items-center gap-3 pb-4 border-b border-border">
        <LinkIcon size={20} className="text-accent" />
        <h1 className="text-lg font-semibold">{t("links.title")}</h1>
        <button className="btn btn-primary ml-auto" onClick={() => setEditor(null)}>
          <Plus size={15} />
          {t("links.add")}
        </button>
      </header>
      <div className="flex flex-wrap gap-3 py-4">
        <label className="flex items-center gap-2 flex-1 min-w-40">
          <Search size={16} className="text-muted" />
          <input
            className="input"
            aria-label={t("links.search")}
            placeholder={t("links.search")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
        <select
          className="input w-auto min-w-40"
          aria-label={t("links.filter")}
          value={scope}
          onChange={(event) => setScope(event.target.value)}
        >
          <option value="all">{t("links.all")}</option>
          <option value="general">{t("links.general")}</option>
          {config.servers.map((server) => (
            <option key={server.id} value={server.id}>
              {server.name}
            </option>
          ))}
        </select>
      </div>
      <div className="divide-y divide-border border-y border-border">
        {records.map((record) => {
          const url = pickUrl(record.link, context, record.networkAware);
          return (
            <article key={record.key} className="flex items-center gap-3 py-3">
              <span className="w-9 h-9 shrink-0 rounded-md bg-surface-2 flex items-center justify-center text-lg">
                {record.link.icon ?? <LinkIcon size={17} className="text-muted" />}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <h2 className="text-sm font-medium">{record.link.name}</h2>
                  <span className="text-[11px] text-muted">
                    {record.serverName ?? t("links.general")}
                  </span>
                </div>
                <div className="mono text-xs text-muted truncate mt-1" title={url ?? ""}>
                  {url ?? t("links.unavailable")}
                </div>
              </div>
              <div className="flex shrink-0 gap-1">
                <button
                  className="btn btn-ghost w-8 h-8 p-0"
                  aria-label={t("links.openNamed", { name: record.link.name })}
                  title={t("links.openNamed", { name: record.link.name })}
                  disabled={!url}
                  onClick={() => {
                    if (url)
                      void openUrl(url).catch((error) => toast("error", errorMessage(error)));
                  }}
                >
                  <ArrowUpRight size={16} />
                </button>
                <button
                  className="btn btn-ghost w-8 h-8 p-0"
                  aria-label={t("links.editNamed", { name: record.link.name })}
                  title={t("links.editNamed", { name: record.link.name })}
                  onClick={() => setEditor(record)}
                >
                  <Pencil size={15} />
                </button>
                <button
                  className="btn btn-ghost w-8 h-8 p-0 text-err"
                  aria-label={t("links.deleteNamed", { name: record.link.name })}
                  title={t("links.deleteNamed", { name: record.link.name })}
                  onClick={() => void remove(record)}
                >
                  <Trash2 size={15} />
                </button>
              </div>
            </article>
          );
        })}
        {records.length === 0 && (
          <p className="py-10 text-center text-muted text-sm">{t("links.empty")}</p>
        )}
      </div>
      {editor !== undefined && (
        <LinkEditor
          key={editor?.key ?? "new"}
          record={editor}
          servers={config.servers}
          close={() => setEditor(undefined)}
        />
      )}
    </div>
  );
}
