import { setLocale, t, tDyn } from ".";
import { en, type TKey } from "./en";
import { de } from "./de";

describe("i18n", () => {
  afterEach(() => setLocale("en"));

  it("translates keys and interpolates params", () => {
    expect(t("common.save")).toBe("Save");
    expect(t("server.deleteBody", { name: "Pi" })).toContain("“Pi”");
  });
  it("falls back for unknown dynamic keys", () => {
    expect(tDyn("error.nope", "fallback")).toBe("fallback");
    expect(tDyn("collector.cpu")).toBe("CPU");
  });

  it("translates German strings and interpolates parameters", () => {
    setLocale("de");
    expect(t("common.save")).toBe("Speichern");
    expect(tDyn("state.requires_vpn")).toBe("VPN erforderlich");
    expect(t("card.docker", { running: 3, unhealthy: 1, stopped: 2 })).toBe(
      "3 aktiv \u00b7 1 fehlerhaft \u00b7 2 gestoppt",
    );
    expect(t("server.deleteBody", { name: "Pi" })).toContain("\u201ePi\u201c");
  });

  it("falls back to English for unsupported locales", () => {
    setLocale("de");
    setLocale("unknown");
    expect(t("common.save")).toBe("Save");
  });

  it("provides every English key with identical interpolation parameters", () => {
    expect(Object.keys(de).sort()).toEqual(Object.keys(en).sort());
    for (const key of Object.keys(en) as TKey[]) {
      expect(de[key].trim(), key).not.toBe("");
      expect(de[key].match(/\{\w+\}/g)?.sort() ?? [], key).toEqual(
        en[key].match(/\{\w+\}/g)?.sort() ?? [],
      );
    }
  });
});
