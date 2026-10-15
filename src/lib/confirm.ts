import { create } from "zustand";

export interface ConfirmRequest {
  title: string;
  body: string;
  confirmLabel?: string;
  danger?: boolean;
  /** If set, the user must type this text to confirm (used for destructive actions). */
  typeToConfirm?: string;
  resolve: (ok: boolean) => void;
}

interface ConfirmState {
  req: ConfirmRequest | null;
  typed: string;
  ask: (r: Omit<ConfirmRequest, "resolve">) => Promise<boolean>;
  done: (ok: boolean) => void;
  setTyped: (s: string) => void;
}

export const useConfirmStore = create<ConfirmState>((set, get) => ({
  req: null,
  typed: "",
  ask: (r) =>
    new Promise<boolean>((resolve) => {
      get().req?.resolve(false);
      set({ req: { ...r, resolve }, typed: "" });
    }),
  done: (ok) => {
    get().req?.resolve(ok);
    set({ req: null, typed: "" });
  },
  setTyped: (typed) => set({ typed }),
}));

/** Ask the user for confirmation. Resolves `true` only on explicit confirm. */
export const confirm = (r: Omit<ConfirmRequest, "resolve">) => useConfirmStore.getState().ask(r);
