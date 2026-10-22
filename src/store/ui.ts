import { create } from "zustand";

export type View =
  | { kind: "dashboard" }
  | { kind: "server"; id: string }
  | { kind: "terminals" }
  | { kind: "sftp"; id: string }
  | { kind: "settings" }
  | { kind: "links"; create?: boolean }
  | { kind: "audit" }
  | { kind: "alerts" };

export interface Toast {
  id: number;
  kind: "info" | "error" | "success";
  text: string;
}

interface UiState {
  view: View;
  serverForm: { open: boolean; id: string | null };
  sshImportOpen: boolean;
  toasts: Toast[];
  navigate: (v: View) => void;
  openServerForm: (id: string | null) => void;
  closeServerForm: () => void;
  setSshImportOpen: (open: boolean) => void;
  toast: (kind: Toast["kind"], text: string) => void;
  dismissToast: (id: number) => void;
}

let toastSeq = 0;

export const useUi = create<UiState>((set) => ({
  view: { kind: "dashboard" },
  serverForm: { open: false, id: null },
  sshImportOpen: false,
  toasts: [],
  navigate: (view) => set({ view }),
  openServerForm: (id) => set({ serverForm: { open: true, id } }),
  closeServerForm: () => set({ serverForm: { open: false, id: null } }),
  setSshImportOpen: (sshImportOpen) => set({ sshImportOpen }),
  toast: (kind, text) => {
    const id = ++toastSeq;
    set((s) => ({ toasts: [...s.toasts, { id, kind, text }] }));
    setTimeout(() => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })), 5000);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })),
}));
