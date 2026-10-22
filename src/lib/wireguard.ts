import { invoke } from "@tauri-apps/api/core";
import { confirm } from "./confirm";
import { errorMessage } from "./ipc";
import { useUi } from "../store/ui";
import type { TunnelState } from "../types/generated/TunnelState";
import { t } from "../i18n";

let changing = false;

export async function setVpn(up: boolean): Promise<void> {
  if (changing) return;
  changing = true;
  const toast = useUi.getState().toast;
  try {
    if (!up) {
      const ok = await confirm({
        title: t("wg.downTitle"),
        body: t("wg.downBody"),
        confirmLabel: t("wg.stop"),
        danger: true,
      });
      if (!ok) return;
    }
    const state = await invoke<TunnelState>("wireguard_set", { up });
    toast("success", state === "up" ? t("wg.up") : t("wg.down"));
  } catch (e) {
    toast("error", errorMessage(e));
  } finally {
    changing = false;
  }
}

export function startVpn(): void {
  void setVpn(true);
}
