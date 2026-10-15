import { useUi } from "../store/ui";

export function Toasts() {
  const { toasts, dismissToast } = useUi();
  return (
    <div className="fixed bottom-4 right-4 z-[60] flex flex-col gap-2 max-w-sm" aria-live="polite">
      {toasts.map((x) => (
        <button
          key={x.id}
          onClick={() => dismissToast(x.id)}
          className={`card px-3 py-2 text-left text-[12px] shadow-xl border-l-4 ${
            x.kind === "error"
              ? "border-l-err"
              : x.kind === "success"
                ? "border-l-ok"
                : "border-l-accent"
          }`}
        >
          <span className="mr-1.5">
            {x.kind === "error" ? "⚠" : x.kind === "success" ? "✓" : "ℹ"}
          </span>
          {x.text}
        </button>
      ))}
    </div>
  );
}
