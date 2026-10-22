import { useState, type ReactNode } from "react";
import { Modal } from "./Modal";
import { confirm } from "../lib/confirm";
import { withCredentialAccess } from "../lib/connect";
import { t, type TKey } from "../i18n";
import { api, errorMessage } from "../lib/ipc";
import { ALL_COLLECTORS, emptyServer } from "../lib/serverDefaults";
import { swapped } from "../lib/util";
import { useConfig, useSecretStatus } from "../store/config";
import { useUi } from "../store/ui";
import type { ServerConfig } from "../types/generated/ServerConfig";
import type { AddressType } from "../types/generated/AddressType";
import type { SecretKind } from "../types/generated/SecretKind";

const ADDRESS_TYPES: AddressType[] = ["lan", "wireguard", "public"];

const nullIfEmpty = (s: string): string | null => (s.trim() === "" ? null : s.trim());
const numOrNull = (s: string): number | null => (s.trim() === "" ? null : Number(s));

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="label">{label}</span>
      {children}
      {hint && <span className="block text-[11px] text-faint mt-1">{hint}</span>}
    </label>
  );
}

function Section({
  title,
  children,
  action,
}: {
  title: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <section className="mt-5">
      <div className="flex items-center justify-between mb-2">
        <h3 className="text-[12px] font-semibold text-fg">{title}</h3>
        {action}
      </div>
      {children}
    </section>
  );
}

function SecretField({
  serverId,
  kind,
  label,
  hint,
  value,
  onChange,
}: {
  serverId: string;
  kind: SecretKind;
  label: string;
  hint?: string;
  value: string;
  onChange: (v: string) => void;
}) {
  const status = useSecretStatus(serverId);
  const provider = useConfig((state) => state.view?.config.settings.secret_provider);
  const stored = kind === "password" ? status?.has_password : status?.has_passphrase;
  const toast = useUi((s) => s.toast);
  return (
    <Field label={label} hint={provider === "bitwarden" ? t("vault.secretHint") : hint}>
      <div className="flex gap-2 items-center">
        <input
          type="password"
          autoComplete="off"
          className="input mono"
          value={value}
          placeholder={stored ? "••••••••" : ""}
          onChange={(e) => onChange(e.target.value)}
        />
        <span className={`text-[11px] whitespace-nowrap ${stored ? "text-ok" : "text-faint"}`}>
          {stored === true
            ? `✓ ${t("common.stored")}`
            : stored === false
              ? t("common.notStored")
              : t("common.notChecked")}
        </span>
        {stored == null && (
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() =>
              withCredentialAccess(() => api.checkSecret(serverId, kind)).catch((e) =>
                toast("error", errorMessage(e)),
              )
            }
          >
            {t(provider === "bitwarden" ? "vault.check" : "common.checkKeychain")}
          </button>
        )}
        {stored && (
          <button
            type="button"
            className="btn btn-ghost text-err"
            onClick={() =>
              withCredentialAccess(() => api.deleteSecret(serverId, kind)).catch((e) =>
                toast("error", errorMessage(e)),
              )
            }
          >
            {t("common.clear")}
          </button>
        )}
      </div>
    </Field>
  );
}

export function ServerFormHost() {
  const { open, id } = useUi((s) => s.serverForm);
  if (!open) return null;
  return <ServerForm key={id ?? "__new"} id={id} />;
}

function ServerForm({ id }: { id: string | null }) {
  const existing = useConfig((s) => s.view?.config.servers.find((x) => x.id === id));
  const close = useUi((s) => s.closeServerForm);
  const toast = useUi((s) => s.toast);
  const isNew = !existing;
  const [srv, setSrv] = useState<ServerConfig>(() =>
    existing ? structuredClone(existing) : emptyServer(),
  );
  const [password, setPassword] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [tags, setTags] = useState(srv.tags.join(", "));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const up = (patch: Partial<ServerConfig>) => setSrv((s) => ({ ...s, ...patch }));

  async function save() {
    setBusy(true);
    setError(null);
    const server: ServerConfig = {
      ...srv,
      tags: tags
        .split(",")
        .map((x) => x.trim())
        .filter(Boolean),
      key_path: srv.auth === "password" ? null : nullIfEmpty(srv.key_path ?? ""),
    };
    try {
      const updated = await api.upsertServer(server, isNew);
      useConfig.getState().set(updated);
      if (server.auth === "password" && password)
        await withCredentialAccess(() => api.setSecret(server.id, "password", password));
      if (server.auth === "key" && passphrase)
        await withCredentialAccess(() => api.setSecret(server.id, "passphrase", passphrase));
      setPassword("");
      setPassphrase("");
      toast("success", `${server.name} ✓`);
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    if (!existing) return;
    const ok = await confirm({
      title: t("server.deleteTitle"),
      body: t("server.deleteBody", { name: existing.name }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteServer(existing.id);
      close();
    } catch (e) {
      setError(errorMessage(e));
    }
  }

  const linked = !!srv.linked;

  return (
    <Modal
      title={isNew ? t("server.new") : t("server.edit")}
      onClose={close}
      width="max-w-3xl"
      footer={
        <>
          {!isNew && (
            <button className="btn btn-danger mr-auto" onClick={remove}>
              {t("common.delete")}
            </button>
          )}
          <button className="btn" onClick={close}>
            {t("common.cancel")}
          </button>
          <button className="btn btn-primary" onClick={save} disabled={busy}>
            {t("common.save")}
          </button>
        </>
      }
    >
      {error && (
        <div className="mb-3 rounded-md border border-err/50 bg-err/10 px-3 py-2 text-err whitespace-pre-wrap mono text-[12px]">
          {error}
        </div>
      )}
      {linked && (
        <div className="mb-3 rounded-md border border-accent/40 bg-accent/10 px-3 py-2 text-[12px] flex items-center gap-2">
          <span className="flex-1">
            {t("server.linked", { alias: srv.linked?.host_alias ?? "" })}
          </span>
          <button className="btn btn-ghost" onClick={() => up({ linked: null })}>
            {t("server.unlink")}
          </button>
        </div>
      )}

      <div className="grid grid-cols-6 gap-3">
        <div className="col-span-2">
          <Field label={t("server.id")} hint={isNew ? t("server.idHint") : undefined}>
            <input
              className="input mono"
              value={srv.id}
              disabled={!isNew}
              onChange={(e) => up({ id: e.target.value.toLowerCase() })}
              data-autofocus
            />
          </Field>
        </div>
        <div className="col-span-3">
          <Field label={t("server.name")}>
            <input
              className="input"
              value={srv.name}
              onChange={(e) => up({ name: e.target.value })}
            />
          </Field>
        </div>
        <div className="col-span-1">
          <Field label={t("server.icon")}>
            <input
              className="input text-center"
              value={srv.icon ?? ""}
              maxLength={4}
              onChange={(e) => up({ icon: nullIfEmpty(e.target.value) })}
            />
          </Field>
        </div>
        <div className="col-span-2">
          <Field label={t("server.user")}>
            <input
              className="input mono"
              value={srv.user}
              disabled={linked}
              onChange={(e) => up({ user: e.target.value })}
            />
          </Field>
        </div>
        <div className="col-span-1">
          <Field label={t("server.port")}>
            <input
              className="input mono"
              type="number"
              min={1}
              max={65535}
              value={srv.port}
              disabled={linked}
              onChange={(e) => up({ port: Number(e.target.value) })}
            />
          </Field>
        </div>
        <div className="col-span-2">
          <Field label={t("server.group")}>
            <input
              className="input"
              value={srv.group ?? ""}
              onChange={(e) => up({ group: nullIfEmpty(e.target.value) })}
            />
          </Field>
        </div>
        <div className="col-span-1">
          <Field label={t("server.color")}>
            <input
              className="input h-[30px] p-0.5"
              type="color"
              value={srv.color ?? "#22d3ee"}
              onChange={(e) => up({ color: e.target.value })}
            />
          </Field>
        </div>
      </div>

      <Section title={t("server.auth")}>
        <div className="grid grid-cols-6 gap-3">
          <div className="col-span-2">
            <select
              className="input"
              aria-label={t("server.auth")}
              value={srv.auth}
              onChange={(e) => {
                up({ auth: e.target.value as ServerConfig["auth"], key_path: null });
                setPassword("");
                setPassphrase("");
              }}
            >
              <option value="key">{t("server.auth.key")}</option>
              <option value="password">{t("server.auth.password")}</option>
              <option value="agent">{t("server.auth.agent")}</option>
            </select>
          </div>
          {srv.auth !== "password" ? (
            <div className="col-span-4">
              <input
                className="input mono"
                placeholder={srv.auth === "agent" ? "~/.ssh/id_ed25519.pub" : "~/.ssh/id_ed25519"}
                value={srv.key_path ?? ""}
                disabled={linked && srv.auth !== "agent"}
                onChange={(e) => up({ key_path: e.target.value })}
                aria-label={t(srv.auth === "agent" ? "server.agentKeyPath" : "server.keyPath")}
              />
            </div>
          ) : (
            <div className="col-span-4" />
          )}
          {srv.auth !== "agent" && (
            <div className="col-span-6">
              {srv.id && !isNew ? (
                srv.auth === "password" ? (
                  <SecretField
                    serverId={srv.id}
                    kind="password"
                    label={t("server.password")}
                    hint={t("server.secretHint")}
                    value={password}
                    onChange={setPassword}
                  />
                ) : (
                  <SecretField
                    serverId={srv.id}
                    kind="passphrase"
                    label={t("server.passphrase")}
                    hint={t("server.passphraseHint")}
                    value={passphrase}
                    onChange={setPassphrase}
                  />
                )
              ) : (
                <Field
                  label={srv.auth === "password" ? t("server.password") : t("server.passphrase")}
                  hint={t("server.secretHint")}
                >
                  <input
                    type="password"
                    autoComplete="off"
                    className="input mono"
                    value={srv.auth === "password" ? password : passphrase}
                    onChange={(e) =>
                      srv.auth === "password"
                        ? setPassword(e.target.value)
                        : setPassphrase(e.target.value)
                    }
                  />
                </Field>
              )}
            </div>
          )}
        </div>
      </Section>

      <Section
        title={t("server.addresses")}
        action={
          <button
            className="btn btn-ghost"
            onClick={() => up({ addresses: [...srv.addresses, { type: "public", host: "" }] })}
          >
            + {t("server.addAddress")}
          </button>
        }
      >
        <p className="text-[11px] text-faint mb-2">{t("server.addressesHint")}</p>
        <div className="space-y-2">
          {srv.addresses.map((a, i) => (
            <div key={i} className="flex gap-2">
              <select
                className="input w-36"
                value={a.type}
                onChange={(e) => {
                  const addresses = [...srv.addresses];
                  addresses[i] = { ...a, type: e.target.value as AddressType };
                  up({ addresses });
                }}
              >
                {ADDRESS_TYPES.map((x) => (
                  <option key={x} value={x}>
                    {t(`address.${x}` as TKey)}
                  </option>
                ))}
              </select>
              <input
                className="input mono"
                placeholder={t("address.host")}
                value={a.host}
                disabled={linked && i === 0}
                onChange={(e) => {
                  const addresses = [...srv.addresses];
                  addresses[i] = { ...a, host: e.target.value.trim() };
                  up({ addresses });
                }}
              />
              <button
                className="btn btn-ghost"
                disabled={i === 0}
                aria-label={t("common.moveUp")}
                onClick={() => up({ addresses: swapped(srv.addresses, i - 1, i) })}
              >
                ↑
              </button>
              <button
                className="btn btn-ghost text-err"
                disabled={srv.addresses.length <= 1}
                aria-label={t("common.remove")}
                onClick={() => up({ addresses: srv.addresses.filter((_, j) => j !== i) })}
              >
                ✕
              </button>
            </div>
          ))}
        </div>
        <label className="flex items-center gap-2 mt-2 text-[12px]">
          <input
            type="checkbox"
            checked={srv.network_aware}
            onChange={(e) => up({ network_aware: e.target.checked })}
          />
          {t("server.networkAware")}
        </label>
      </Section>

      <Section title={t("server.collectors")}>
        <div className="grid grid-cols-4 gap-2">
          {ALL_COLLECTORS.map((c) => (
            <label key={c} className="flex items-center gap-2 text-[12px]">
              <input
                type="checkbox"
                checked={srv.collectors.includes(c)}
                onChange={(e) =>
                  up({
                    collectors: e.target.checked
                      ? ALL_COLLECTORS.filter((x) => x === c || srv.collectors.includes(x))
                      : srv.collectors.filter((x) => x !== c),
                  })
                }
              />
              {t(`collector.${c}` as TKey)}
            </label>
          ))}
        </div>
        <div className="grid grid-cols-6 gap-3 mt-3">
          {srv.collectors.includes("wireguard") && (
            <div className="col-span-4">
              <Field label={t("server.wireguardCmd")}>
                <input
                  className="input mono"
                  placeholder="docker exec wg-easy wg show all dump"
                  value={srv.wireguard_cmd ?? ""}
                  onChange={(e) => up({ wireguard_cmd: nullIfEmpty(e.target.value) })}
                />
              </Field>
            </div>
          )}
          <div className="col-span-2">
            <Field label={t("server.pollInterval")} hint={t("server.pollIntervalHint")}>
              <input
                className="input mono"
                type="number"
                min={15}
                max={60}
                value={srv.poll_interval_s ?? ""}
                onChange={(e) => up({ poll_interval_s: numOrNull(e.target.value) })}
              />
            </Field>
          </div>
          <div className="col-span-6">
            <Field label={t("server.tags")}>
              <input className="input" value={tags} onChange={(e) => setTags(e.target.value)} />
            </Field>
          </div>
        </div>
      </Section>

      <Section title={t("server.thresholds")}>
        <div className="grid grid-cols-5 gap-3 items-end">
          <label className="flex items-center gap-2 text-[12px] col-span-5">
            <input
              type="checkbox"
              checked={srv.alerts.enabled !== false}
              onChange={(e) =>
                up({ alerts: { ...srv.alerts, enabled: e.target.checked ? null : false } })
              }
            />
            {t("server.alertsEnabled")}
          </label>
          {(
            [
              ["temp_c", "settings.tempC"],
              ["ram_pct", "settings.ramPct"],
              ["disk_pct", "settings.diskPct"],
              ["cpu_pct", "settings.cpuPct"],
            ] as const
          ).map(([k, label]) => (
            <Field key={k} label={t(label)}>
              <input
                className="input mono"
                type="number"
                value={srv.alerts[k] ?? ""}
                onChange={(e) => up({ alerts: { ...srv.alerts, [k]: numOrNull(e.target.value) } })}
              />
            </Field>
          ))}
        </div>
      </Section>

      <Section
        title={t("server.httpChecks")}
        action={
          <button
            className="btn btn-ghost"
            onClick={() =>
              up({
                http_checks: [
                  ...srv.http_checks,
                  {
                    name: "",
                    url: null,
                    lan_url: null,
                    public_url: null,
                    expect: [],
                    timeout_s: 10,
                    ignore_tls_errors: false,
                    cert_warn_days: null,
                  },
                ],
              })
            }
          >
            + {t("server.addHttpCheck")}
          </button>
        }
      >
        <div className="space-y-3">
          {srv.http_checks.map((h, i) => {
            const set = (patch: Partial<typeof h>) => {
              const http_checks = [...srv.http_checks];
              http_checks[i] = { ...h, ...patch };
              up({ http_checks });
            };
            return (
              <div key={i} className="rounded-md border border-border p-3 grid grid-cols-6 gap-2">
                <div className="col-span-2">
                  <Field label={t("http.name")}>
                    <input
                      className="input"
                      value={h.name}
                      onChange={(e) => set({ name: e.target.value })}
                    />
                  </Field>
                </div>
                <div className="col-span-3">
                  <Field label={t("http.url")}>
                    <input
                      className="input mono"
                      value={h.url ?? ""}
                      onChange={(e) => set({ url: nullIfEmpty(e.target.value) })}
                    />
                  </Field>
                </div>
                <div className="col-span-1 flex items-end justify-end">
                  <button
                    className="btn btn-ghost text-err"
                    onClick={() => up({ http_checks: srv.http_checks.filter((_, j) => j !== i) })}
                  >
                    ✕
                  </button>
                </div>
                <div className="col-span-3">
                  <Field label={t("http.lanUrl")}>
                    <input
                      className="input mono"
                      value={h.lan_url ?? ""}
                      onChange={(e) => set({ lan_url: nullIfEmpty(e.target.value) })}
                    />
                  </Field>
                </div>
                <div className="col-span-3">
                  <Field label={t("http.publicUrl")}>
                    <input
                      className="input mono"
                      value={h.public_url ?? ""}
                      onChange={(e) => set({ public_url: nullIfEmpty(e.target.value) })}
                    />
                  </Field>
                </div>
                <div className="col-span-2">
                  <Field label={t("http.expect")}>
                    <input
                      className="input mono"
                      defaultValue={h.expect.join(", ")}
                      onBlur={(e) =>
                        set({
                          expect: e.target.value
                            .split(",")
                            .map((x) => Number(x.trim()))
                            .filter((n) => Number.isInteger(n) && n > 0),
                        })
                      }
                    />
                  </Field>
                </div>
                <div className="col-span-1">
                  <Field label={t("http.timeout")}>
                    <input
                      className="input mono"
                      type="number"
                      value={h.timeout_s}
                      onChange={(e) => set({ timeout_s: Number(e.target.value) })}
                    />
                  </Field>
                </div>
                <div className="col-span-1">
                  <Field label={t("http.certWarn")}>
                    <input
                      className="input mono"
                      type="number"
                      value={h.cert_warn_days ?? ""}
                      onChange={(e) => set({ cert_warn_days: numOrNull(e.target.value) })}
                    />
                  </Field>
                </div>
                <label className="col-span-2 flex items-center gap-2 text-[12px] self-end pb-2">
                  <input
                    type="checkbox"
                    checked={h.ignore_tls_errors}
                    onChange={(e) => set({ ignore_tls_errors: e.target.checked })}
                  />
                  {t("http.ignoreTls")}
                </label>
              </div>
            );
          })}
        </div>
      </Section>

      <Section
        title={t("server.links")}
        action={
          <button
            className="btn btn-ghost"
            onClick={() =>
              up({
                links: [
                  ...srv.links,
                  { name: "", icon: null, url: null, lan_url: null, public_url: null },
                ],
              })
            }
          >
            + {t("server.addLink")}
          </button>
        }
      >
        <div className="space-y-2">
          {srv.links.map((l, i) => {
            const set = (patch: Partial<typeof l>) => {
              const links = [...srv.links];
              links[i] = { ...l, ...patch };
              up({ links });
            };
            return (
              <div key={i} className="grid grid-cols-12 gap-2">
                <input
                  className="input col-span-1 text-center"
                  placeholder="🔗"
                  value={l.icon ?? ""}
                  maxLength={4}
                  aria-label={t("link.icon")}
                  onChange={(e) => set({ icon: nullIfEmpty(e.target.value) })}
                />
                <input
                  className="input col-span-2"
                  placeholder={t("link.name")}
                  value={l.name}
                  onChange={(e) => set({ name: e.target.value })}
                />
                <input
                  className="input mono col-span-3"
                  placeholder={t("http.url")}
                  value={l.url ?? ""}
                  onChange={(e) => set({ url: nullIfEmpty(e.target.value) })}
                />
                <input
                  className="input mono col-span-3"
                  placeholder={t("http.lanUrl")}
                  value={l.lan_url ?? ""}
                  onChange={(e) => set({ lan_url: nullIfEmpty(e.target.value) })}
                />
                <input
                  className="input mono col-span-2"
                  placeholder={t("http.publicUrl")}
                  value={l.public_url ?? ""}
                  onChange={(e) => set({ public_url: nullIfEmpty(e.target.value) })}
                />
                <button
                  className="btn btn-ghost text-err col-span-1"
                  onClick={() => up({ links: srv.links.filter((_, j) => j !== i) })}
                >
                  ✕
                </button>
              </div>
            );
          })}
        </div>
      </Section>
    </Modal>
  );
}
