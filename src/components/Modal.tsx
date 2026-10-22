import { useEffect, useRef, type ReactNode } from "react";

interface Props {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  width?: string;
  danger?: boolean;
}

export function Modal({ title, onClose, children, footer, width = "max-w-lg", danger }: Props) {
  const ref = useRef<HTMLDivElement>(null);

  // Prefer an explicit autofocus target over the earlier close button. Focus
  // only when the dialog opens: inline onClose changes on every keystroke.
  useEffect(() => {
    const target =
      ref.current?.querySelector<HTMLElement>("[data-autofocus]") ??
      ref.current?.querySelector<HTMLElement>("input, button");
    target?.focus();
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-6"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={`card w-full ${width} max-h-[90vh] flex flex-col shadow-2xl ${
          danger ? "border-err/60" : ""
        }`}
      >
        <div className="px-4 py-3 border-b border-border flex items-center justify-between">
          <h2 className={`text-sm font-semibold ${danger ? "text-err" : ""}`}>{title}</h2>
          <button className="btn btn-ghost px-1.5 py-0.5" onClick={onClose} aria-label="Close">
            ✕
          </button>
        </div>
        <div className="p-4 overflow-auto flex-1">{children}</div>
        {footer && (
          <div className="px-4 py-3 border-t border-border flex justify-end gap-2">{footer}</div>
        )}
      </div>
    </div>
  );
}
