import { Modal } from "./Modal";
import { t } from "../i18n";
import { useConfirmStore } from "../lib/confirm";

export function ConfirmHost() {
  const { req, typed, done, setTyped } = useConfirmStore();
  if (!req) return null;
  const blocked = !!req.typeToConfirm && typed !== req.typeToConfirm;
  return (
    <Modal
      title={req.title}
      danger={req.danger}
      onClose={() => done(false)}
      footer={
        <>
          <button className="btn" onClick={() => done(false)} data-autofocus>
            {t("common.cancel")}
          </button>
          <button
            className={`btn ${req.danger ? "btn-danger" : "btn-primary"}`}
            disabled={blocked}
            onClick={() => done(true)}
          >
            {req.confirmLabel ?? t("common.confirm")}
          </button>
        </>
      }
    >
      <p className="whitespace-pre-wrap text-muted leading-relaxed select-text">{req.body}</p>
      {req.typeToConfirm && (
        <input
          className="input mono mt-3"
          value={typed}
          placeholder={req.typeToConfirm}
          onChange={(e) => setTyped(e.target.value)}
          aria-label="confirmation text"
        />
      )}
    </Modal>
  );
}
