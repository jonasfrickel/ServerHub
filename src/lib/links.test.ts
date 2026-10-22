import { pickUrl } from "./links";
import capabilities from "../../src-tauri/capabilities/default.json?raw";

const ha = {
  url: null,
  lan_url: "http://192.168.56.10:8123",
  public_url: "https://ha.example.com",
};
const lanOnly = { url: null, lan_url: "http://192.168.56.10:9443", public_url: null };

describe("pickUrl", () => {
  it("grants native HTTP(S) opening explicitly without allowing file or shell schemes", () => {
    const config = JSON.parse(capabilities) as {
      windows: string[];
      permissions: Array<string | { identifier: string; allow?: { url: string }[] }>;
    };
    expect(config.windows).toEqual(expect.arrayContaining(["main", "launcher", "tray-panel"]));
    const opener = config.permissions.find(
      (permission) =>
        typeof permission !== "string" && permission.identifier === "opener:allow-open-url",
    );
    expect(typeof opener).toBe("object");
    if (!opener || typeof opener === "string") throw new Error("Scoped URL opener missing");
    expect(opener.allow).toEqual([{ url: "http://*" }, { url: "https://*" }]);
  });

  it("prefers LAN at home and on VPN", () => {
    expect(pickUrl(ha, "home")).toBe(ha.lan_url);
    expect(pickUrl(ha, "vpn")).toBe(ha.lan_url);
    expect(pickUrl(ha, "unknown")).toBe(ha.lan_url);
  });
  it("prefers public away and hides LAN-only links", () => {
    expect(pickUrl(ha, "away")).toBe(ha.public_url);
    expect(pickUrl(lanOnly, "away")).toBeNull();
  });
  it("non network aware servers prefer public/generic", () => {
    expect(pickUrl(ha, "home", false)).toBe(ha.public_url);
    expect(pickUrl(lanOnly, "home", false)).toBe(lanOnly.lan_url);
  });
});
