import { useCallback, useEffect, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { confirm } from "../lib/confirm";
import { withConnect } from "../lib/connect";
import { fmtBytes, fmtTime } from "../lib/format";
import { errorMessage, isUserError } from "../lib/ipc";
import { useServer } from "../store/config";
import { useUi } from "../store/ui";
import { t } from "../i18n";
import type { SftpEntry } from "../types/generated/SftpEntry";
import type { SftpListing } from "../types/generated/SftpListing";
import type { TransferEvent } from "../types/generated/TransferEvent";

type Sort = "name" | "size" | "date";
interface Transfer {
  key: string;
  id?: string;
  name: string;
  progress: number;
  done: boolean;
  error?: string;
}

export function SftpView({ id }: { id: string }) {
  const server = useServer(id);
  const toast = useUi((s) => s.toast);
  const [listing, setListing] = useState<SftpListing | null>(null);
  const [sort, setSort] = useState<Sort>("name");
  const [descending, setDescending] = useState(false);
  const [selection, setSelection] = useState<SftpEntry[]>([]);
  const selected = selection.length === 1 ? selection[0] : null;
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [transfers, setTransfers] = useState<Transfer[]>([]);

  const browse = useCallback(
    async (path?: string) => {
      setBusy(true);
      try {
        const result = await withConnect(id, () =>
          invoke<SftpListing>("sftp_list", { serverId: id, path }),
        );
        setListing(result);
        setSelection([]);
      } catch (e) {
        toast("error", errorMessage(e));
      } finally {
        setBusy(false);
      }
    },
    [id, toast],
  );

  useEffect(() => {
    const timer = setTimeout(() => void browse(), 0);
    return () => clearTimeout(timer);
  }, [browse]);

  const upload = useCallback(
    async (paths: string[]) => {
      if (!listing) return;
      for (const localPath of paths) {
        const key = crypto.randomUUID();
        const name = localPath.split(/[\\/]/).at(-1) ?? localPath;
        const run = async (overwrite: boolean) => {
          const channel = new Channel<TransferEvent>();
          channel.onmessage = (event) => {
            setTransfers((all) =>
              all.map((x) =>
                x.key !== key
                  ? x
                  : {
                      ...x,
                      progress:
                        event.type === "progress"
                          ? event.total > 0
                            ? event.bytes / event.total
                            : 0
                          : event.type === "done"
                            ? 1
                            : x.progress,
                      done: event.type !== "progress",
                      error:
                        event.type === "error"
                          ? event.message
                          : event.type === "cancelled"
                            ? t("sftp.cancelled")
                            : undefined,
                    },
              ),
            );
            if (event.type === "done") void browse(listing.path);
          };
          const transferId = await invoke<string>("sftp_upload", {
            serverId: id,
            localPath,
            remoteDir: listing.path,
            overwrite,
            onEvent: channel,
          });
          setTransfers((all) => all.map((x) => (x.key === key ? { ...x, id: transferId } : x)));
        };
        setTransfers((all) => [...all, { key, name, progress: 0, done: false }]);
        try {
          await run(false);
        } catch (e) {
          let failure = e;
          if (isUserError(e) && e.kind === "file_exists") {
            const ok = await confirm({
              title: t("sftp.overwriteTitle"),
              body: t("sftp.overwriteBody", { name, server: server?.name ?? id }),
              confirmLabel: t("sftp.overwrite"),
              danger: true,
            });
            if (ok) {
              try {
                await run(true);
                continue;
              } catch (err) {
                failure = err;
              }
            } else {
              setTransfers((all) => all.filter((x) => x.key !== key));
              continue;
            }
          }
          const message = errorMessage(failure);
          setTransfers((all) =>
            all.map((x) => (x.key === key ? { ...x, done: true, error: message } : x)),
          );
          toast("error", message);
        }
      }
    },
    [browse, id, listing, server?.name, toast],
  );

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (!alive) return;
        if (event.payload.type === "enter") setDragging(true);
        if (event.payload.type === "leave") setDragging(false);
        if (event.payload.type === "drop") {
          setDragging(false);
          void upload(event.payload.paths);
        }
      })
      .then((fn) => {
        if (alive) unlisten = fn;
        else fn();
      });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [upload]);

  async function chooseUpload() {
    const paths = await open({ multiple: true, directory: false });
    if (paths) await upload(typeof paths === "string" ? [paths] : paths);
  }

  async function download(entry: SftpEntry, finderDrag = false, destination?: string) {
    const folder = finderDrag
      ? undefined
      : (destination ?? (await open({ directory: true, multiple: false })));
    if (!finderDrag && typeof folder !== "string") return;
    const key = crypto.randomUUID();
    setTransfers((all) => [...all, { key, name: entry.name, progress: 0, done: false }]);
    const channel = new Channel<TransferEvent>();
    channel.onmessage = (event) => {
      setTransfers((all) =>
        all.map((x) =>
          x.key === key
            ? {
                ...x,
                progress:
                  event.type === "progress"
                    ? event.total > 0
                      ? event.bytes / event.total
                      : 0
                    : event.type === "done"
                      ? 1
                      : x.progress,
                done: event.type !== "progress",
                error:
                  event.type === "error"
                    ? event.message
                    : event.type === "cancelled"
                      ? t("sftp.cancelled")
                      : undefined,
              }
            : x,
        ),
      );
    };
    try {
      const transferId = await invoke<string>(finderDrag ? "sftp_drag_out" : "sftp_download", {
        serverId: id,
        remotePath: entry.path,
        ...(finderDrag && entry.is_dir ? { isDirectory: true } : {}),
        ...(finderDrag ? {} : { localDir: folder }),
        onEvent: channel,
      });
      setTransfers((all) => all.map((x) => (x.key === key ? { ...x, id: transferId } : x)));
    } catch (e) {
      toast("error", errorMessage(e));
      setTransfers((all) => all.filter((x) => x.key !== key));
    }
  }

  async function downloadSelection() {
    const folder = await open({ directory: true, multiple: false });
    if (typeof folder !== "string") return;
    for (const entry of selection) await download(entry, false, folder);
  }

  function toggleSelection(entry: SftpEntry) {
    setSelection((current) =>
      current.some((item) => item.path === entry.path)
        ? current.filter((item) => item.path !== entry.path)
        : [...current, entry],
    );
  }

  async function mkdir() {
    const name = prompt(t("sftp.newFolder"));
    if (!name || !listing) return;
    try {
      await invoke("sftp_mkdir", { serverId: id, dir: listing.path, name });
      await browse(listing.path);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  async function rename() {
    if (!selected || !listing) return;
    const newName = prompt(t("sftp.renamePrompt"), selected.name);
    if (!newName || newName === selected.name) return;
    try {
      await invoke("sftp_rename", { serverId: id, path: selected.path, newName });
      await browse(listing.path);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  async function remove() {
    if (!selected || !listing) return;
    const ok = await confirm({
      title: t("sftp.deleteTitle"),
      body: t("sftp.deleteBody", { path: selected.path }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (!ok) return;
    try {
      await invoke("sftp_delete", { serverId: id, path: selected.path });
      await browse(listing.path);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }

  const entries = [...(listing?.entries ?? [])].sort((a, b) => {
    if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
    const n =
      sort === "name"
        ? a.name.localeCompare(b.name)
        : sort === "size"
          ? a.size - b.size
          : (a.mtime ?? 0) - (b.mtime ?? 0);
    return descending ? -n : n;
  });
  const crumbs = listing?.path.split("/").filter(Boolean) ?? [];

  return (
    <div className={`h-full flex flex-col ${dragging ? "outline outline-2 outline-accent" : ""}`}>
      <header className="px-4 py-3 border-b border-border flex flex-wrap items-center gap-2">
        <h1 className="font-semibold text-sm">
          ⇅ {server?.name ?? id} / {t("sftp.title")}
        </h1>
        <button className="btn ml-auto" disabled={busy} onClick={() => void browse(listing?.path)}>
          ⟳
        </button>
        <button className="btn" onClick={() => void mkdir()}>
          + {t("sftp.folder")}
        </button>
        <button className="btn" onClick={() => void chooseUpload()}>
          ↑ {t("sftp.upload")}
        </button>
        <button
          className="btn"
          disabled={selection.length === 0}
          onClick={() => void downloadSelection()}
        >
          ↓ {t("sftp.download")}
          {selection.length > 1 ? ` (${selection.length})` : ""}
        </button>
        <button className="btn" disabled={!selected} onClick={() => void rename()}>
          {t("sftp.rename")}
        </button>
        <button className="btn btn-danger" disabled={!selected} onClick={() => void remove()}>
          {t("common.delete")}
        </button>
      </header>
      <nav className="px-4 py-2 border-b border-border mono flex flex-wrap gap-1 text-muted">
        <button onClick={() => void browse("/")} className="hover:text-accent">
          /
        </button>
        {crumbs.map((part, index) => (
          <button
            key={index}
            onClick={() => void browse(`/${crumbs.slice(0, index + 1).join("/")}`)}
            className="hover:text-accent"
          >
            {part}/
          </button>
        ))}
      </nav>
      <div className="flex-1 overflow-auto">
        {!listing && <p className="p-5 text-muted">{t("sftp.connecting")}</p>}
        {listing && (
          <table className="w-full text-xs">
            <thead className="sticky top-0 bg-surface text-muted text-left">
              <tr>
                <th className="w-9 px-2 py-2">
                  <input
                    type="checkbox"
                    aria-label={t("sftp.selectAll")}
                    checked={entries.length > 0 && selection.length === entries.length}
                    ref={(input) => {
                      if (input)
                        input.indeterminate =
                          selection.length > 0 && selection.length < entries.length;
                    }}
                    onChange={(event) => setSelection(event.target.checked ? entries : [])}
                  />
                </th>
                <th className="px-4 py-2">
                  <button
                    onClick={() => {
                      setSort("name");
                      setDescending(sort === "name" && !descending);
                    }}
                  >
                    {t("sftp.name")}
                  </button>
                </th>
                <th className="p-2">
                  <button
                    onClick={() => {
                      setSort("size");
                      setDescending(sort === "size" && !descending);
                    }}
                  >
                    {t("sftp.size")}
                  </button>
                </th>
                <th className="p-2">
                  <button
                    onClick={() => {
                      setSort("date");
                      setDescending(sort === "date" && !descending);
                    }}
                  >
                    {t("sftp.modified")}
                  </button>
                </th>
                <th className="p-2">{t("sftp.permissions")}</th>
                <th className="p-2">{t("sftp.owner")}</th>
              </tr>
            </thead>
            <tbody>
              {listing.path !== "/" && (
                <tr
                  className="hover:bg-surface-2 cursor-pointer"
                  onDoubleClick={() => void browse(listing.path.replace(/\/[^/]+$/, "") || "/")}
                >
                  <td colSpan={6} className="px-4 py-1.5 mono">
                    ↰ ..
                  </td>
                </tr>
              )}
              {entries.map((entry) => (
                <tr
                  key={entry.path}
                  className={`border-t border-border/50 cursor-pointer hover:bg-surface-2 ${selection.some((item) => item.path === entry.path) ? "bg-accent/10" : ""}`}
                  draggable={!(entry.is_dir && entry.is_symlink)}
                  onDragStart={(event) => {
                    event.preventDefault();
                    if (!(entry.is_dir && entry.is_symlink)) {
                      setSelection([entry]);
                      void download(entry, true);
                    }
                  }}
                  onClick={(event) => {
                    if (event.metaKey || event.ctrlKey) toggleSelection(entry);
                    else if (event.shiftKey && selection.length > 0) {
                      const start = entries.findIndex(
                        (item) => item.path === selection.at(-1)?.path,
                      );
                      const end = entries.indexOf(entry);
                      setSelection(entries.slice(Math.min(start, end), Math.max(start, end) + 1));
                    } else setSelection([entry]);
                  }}
                  onDoubleClick={() =>
                    entry.is_dir ? void browse(entry.path) : void download(entry)
                  }
                >
                  <td className="w-9 px-2 py-1.5">
                    <input
                      type="checkbox"
                      aria-label={t("sftp.selectItem", { name: entry.name })}
                      checked={selection.some((item) => item.path === entry.path)}
                      onClick={(event) => event.stopPropagation()}
                      onChange={() => toggleSelection(entry)}
                    />
                  </td>
                  <td className="px-4 py-1.5 mono">
                    {entry.is_dir ? "▣" : entry.is_symlink ? "↗" : "·"} {entry.name}
                  </td>
                  <td className="p-2 mono text-muted">
                    {entry.is_dir ? "–" : fmtBytes(entry.size)}
                  </td>
                  <td className="p-2 mono text-muted">
                    {entry.mtime ? fmtTime(entry.mtime * 1000) : "–"}
                  </td>
                  <td className="p-2 mono text-muted">{entry.permissions}</td>
                  <td className="p-2 mono text-muted">
                    {entry.owner}
                    {entry.group ? `:${entry.group}` : ""}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
      {transfers.length > 0 && (
        <div className="border-t border-border px-4 py-2 flex gap-3 overflow-x-auto">
          {transfers.map((x) => (
            <div key={x.key} className="min-w-48 text-xs">
              <div className="flex gap-2">
                <span className="truncate">{x.name}</span>
                {!x.done && x.id && (
                  <button onClick={() => void invoke("sftp_cancel", { transferId: x.id })}>
                    ×
                  </button>
                )}
              </div>
              <div
                className="h-1 bg-border rounded"
                role="progressbar"
                aria-label={x.name}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(x.progress * 100)}
              >
                <div
                  className={`h-full ${x.error ? "bg-err" : "bg-accent"}`}
                  style={{ width: `${x.progress * 100}%` }}
                />
              </div>
              {x.error && <span className="text-err">{x.error}</span>}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
