import { pickUrl } from "./links";

const ha = {
  url: null,
  lan_url: "http://192.168.56.10:8123",
  public_url: "https://ha.example.com",
};
const lanOnly = { url: null, lan_url: "http://192.168.56.10:9443", public_url: null };

describe("pickUrl", () => {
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
