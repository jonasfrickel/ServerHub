import type { Link } from "../types/generated/Link";
import type { HttpCheck } from "../types/generated/HttpCheck";
import type { NetworkContext } from "../types/generated/NetworkContext";

type UrlVariants =
  Pick<Link, "url" | "lan_url" | "public_url"> | Pick<HttpCheck, "url" | "lan_url" | "public_url">;

/**
 * Pick the URL variant for the current network context: at home / on VPN the
 * LAN URL is preferred, away the public URL. Servers that are not network aware
 * prefer the generic/public URL.
 */
export function pickUrl(v: UrlVariants, ctx: NetworkContext, networkAware = true): string | null {
  const order =
    !networkAware || ctx === "away"
      ? [v.public_url, v.url, ctx === "away" ? null : v.lan_url]
      : [v.lan_url, v.url, v.public_url];
  return order.find((u): u is string => !!u) ?? null;
}
