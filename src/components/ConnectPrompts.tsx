import { useState } from "react";
import { Modal } from "./Modal";
import { t } from "../i18n";
import { usePrompt } from "../lib/connect";
import { useConfig } from "../store/config";

function Fingerprint({ value }: { value: string }) {
  return (
    <div className="mono text-[12.5px] bg-bg border border-border rounded-md px-3 py-2 break-all select-text">
      {value}
    </div>
  );
}

export function ConnectPrompts() {
  const prompt = usePrompt((s) => s.prompt);
  const servers = useConfig((s) => s.view?.config.servers);
  const [value, setValue] = useState("");
  const [remember, setRemember] = useState(false);
  const [typed, setTyped] = useState("");
  if (!prompt) return null;
  const name = servers?.find((s) => s.id === prompt.serverId)?.name ?? prompt.serverId;

  if (prompt.kind === "host_key_unknown") {
    const { info } = prompt;
    return (
      <Modal
        title={t("hostkey.unknownTitle")}
        onClose={() => prompt.resolve(false)}
        footer={
          <>
            <button className="btn" onClick={() => prompt.resolve(false)} data-autofocus>
              {t("common.cancel")}
            </button>
            <button className="btn btn-primary" onClick={() => prompt.resolve(true)}>
              {t("hostkey.trust")}
            </button>
          </>
        }
      >
        <p className="text-muted mb-3 leading-relaxed">
          {t("hostkey.unknownBody", { host: info.host, port: info.port })}
        </p>
        <div className="label">{info.algorithm}</div>
        <Fingerprint value={info.fingerprint} />
      </Modal>
    );
  }

  if (prompt.kind === "host_key_mismatch") {
    const { info } = prompt;
    const done = (ok: boolean) => {
      setTyped("");
      prompt.resolve(ok);
    };
    return (
      <Modal
        title={t("hostkey.mismatchTitle")}
        danger
        onClose={() => done(false)}
        footer={
          <>
            <button className="btn" onClick={() => done(false)} data-autofocus>
              {t("common.cancel")}
            </button>
            <button
              className="btn btn-danger"
              disabled={typed !== info.host}
              onClick={() => done(true)}
            >
              {t("hostkey.remove")}
            </button>
          </>
        }
      >
        <div className="text-err text-2xl mb-2" aria-hidden>
          ■
        </div>
        <p className="text-fg mb-3 leading-relaxed whitespace-pre-wrap">
          {t("hostkey.mismatchBody", { host: info.host, port: info.port })}
        </p>
        <div className="label">
          {t("hostkey.newFingerprint")} ({info.algorithm})
        </div>
        <Fingerprint value={info.fingerprint} />
        <label className="block mt-4">
          <span className="label">{t("hostkey.typeToConfirm")}</span>
          <input
            className="input mono"
            value={typed}
            placeholder={info.host}
            onChange={(e) => setTyped(e.target.value)}
          />
        </label>
      </Modal>
    );
  }

  const isPass = prompt.secret === "passphrase";
  const close = (v: { value: string; remember: boolean } | null) => {
    setValue("");
    setRemember(false);
    prompt.resolve(v);
  };
  return (
    <Modal
      title={isPass ? t("secret.passphraseTitle") : t("secret.passwordTitle")}
      onClose={() => close(null)}
      footer={
        <>
          <button className="btn" onClick={() => close(null)}>
            {t("common.cancel")}
          </button>
          <button
            className="btn btn-primary"
            disabled={!value}
            onClick={() => close({ value, remember })}
          >
            {t("secret.unlock")}
          </button>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (value) close({ value, remember });
        }}
      >
        <p className="text-muted mb-3">
          {t("secret.promptBody", {
            kind: isPass
              ? t("server.passphrase").toLowerCase()
              : t("server.password").toLowerCase(),
            name,
          })}
        </p>
        {prompt.error && <p className="text-err mb-2 text-[12px]">{prompt.error}</p>}
        <input
          type="password"
          autoComplete="off"
          className="input mono"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          data-autofocus
          autoFocus
        />
        {prompt.allowRemember !== false && (
          <label className="flex items-center gap-2 mt-3 text-[12px]">
            <input
              type="checkbox"
              checked={remember}
              onChange={(e) => setRemember(e.target.checked)}
            />
            {t("secret.remember")}
          </label>
        )}
      </form>
    </Modal>
  );
}
