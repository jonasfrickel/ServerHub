import { invoke } from "@tauri-apps/api/core";
import { confirm } from "./confirm";
import { errorMessage } from "./ipc";
import { useUi } from "../store/ui";
import type { TunnelState } from "../types/generated/TunnelState";
import { t } from "../i18n";

export async function setVpn(up: boolean): Promise<void> {
  const toast = useUi.getState().toast;
  if (!up) {
    const ok = await confirm({
      title: t("wg.downTitle"),
      body: t("wg.downBody"),
      confirmLabel: t("wg.stop"),
      danger: true,
    });
    if (!ok) return;
  }
  try {
    const state = await invoke<TunnelState>("wireguard_set", { up });
    toast("success", state === "up" ? t("wg.up") : t("wg.down"));
  } catch (e) {
    toast("error", errorMessage(e));
  }
}

export function startVpn(): void {
  void setVpn(true);
}
