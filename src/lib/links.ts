import type { Link } from "../types/generated/Link";
import type { HttpCheck } from "../types/generated/HttpCheck";
import type { NetworkContext } from "../types/generated/NetworkContext";
import type { Config } from "../types/generated/Config";
import type { LinkLocation } from "../types/generated/LinkLocation";

export interface LinkRecord {
  key: string;
  link: Link;
  location: LinkLocation;
  serverName: string | null;
  networkAware: boolean;
}

export function collectLinks(config: Pick<Config, "servers"> & { links?: Link[] }): LinkRecord[] {
  return [
    ...(config.links ?? []).map((link, index) => ({
      key: `general:${index}`,
      link,
      location: { server_id: null, index, expected: link },
      serverName: null,
      networkAware: true,
    })),
    ...config.servers.flatMap((server) =>
      server.links.map((link, index) => ({
        key: `server:${server.id}:${index}`,
        link,
        location: { server_id: server.id, index, expected: link },
        serverName: server.name,
        networkAware: server.network_aware,
      })),
    ),
  ];
}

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
