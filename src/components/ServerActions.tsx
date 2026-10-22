import { useState } from "react";
import { enterSessionSecret } from "../lib/connect";
import { t } from "../i18n";
import { api, errorMessage } from "../lib/ipc";
import { useConfig } from "../store/config";
import { useTerminals } from "../store/terminals";
import { useUi } from "../store/ui";
import type { ServerConfig } from "../types/generated/ServerConfig";
import type { ExternalTerminal } from "../types/generated/ExternalTerminal";

export function ServerActions({ server, compact }: { server: ServerConfig; compact?: boolean }) {
  const navigate = useUi((s) => s.navigate);
  const toast = useUi((s) => s.toast);
  const open = useTerminals((s) => s.open);
  const defaultTerminal = useConfig((s) => s.view?.config.settings.default_terminal);
  const [busy, setBusy] = useState(false);

  async function integrated() {
    navigate({ kind: "terminals" });
    setBusy(true);
    try {
      await open(server.id);
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function external(app?: ExternalTerminal) {
    setBusy(true);
    try {
      const result = await api.openExternal(server.id, app);
      if (result.password_note) toast("info", t("terminal.passwordNote"));
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  function defaultAction() {
    if (!defaultTerminal || defaultTerminal === "integrated") void integrated();
    else void external(defaultTerminal);
  }

  async function manualCredential() {
    setBusy(true);
    try {
      const kind = server.auth === "password" ? "password" : "passphrase";
      if (await enterSessionSecret(server.id, kind)) {
        await integrated();
      }
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex items-center gap-1">
      <button className="btn btn-primary" disabled={busy} onClick={defaultAction}>
        ❯ {compact ? "SSH" : t("detail.openTerminal")}
      </button>
      {server.auth !== "agent" && (
        <button
          className="btn"
          disabled={busy}
          onClick={() => void manualCredential()}
          title={t("secret.sessionAction")}
          aria-label={t("secret.sessionAction")}
        >
          {compact ? "🔑" : t("secret.sessionAction")}
        </button>
      )}
      <button
        className="btn"
        onClick={() => navigate({ kind: "sftp", id: server.id })}
        title={t("detail.openSftp")}
      >
        {compact ? "⇅" : t("detail.openSftp")}
      </button>
      <select
        className="input w-24 py-1"
        aria-label={t("detail.openExternal", { app: "…" })}
        value=""
        onChange={(e) => {
          if (e.target.value) void external(e.target.value as ExternalTerminal);
        }}
      >
        <option value="">{t("terminal.openIn")}</option>
        <option value="terminal_app">{t("terminal.terminal_app")}</option>
        <option value="iterm2">{t("terminal.iterm2")}</option>
        <option value="ghostty">{t("terminal.ghostty")}</option>
      </select>
    </div>
  );
}
