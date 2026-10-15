import { t, tDyn } from ".";

describe("i18n", () => {
  it("translates keys and interpolates params", () => {
    expect(t("common.save")).toBe("Save");
    expect(t("server.deleteBody", { name: "Pi" })).toContain("“Pi”");
  });
  it("falls back for unknown dynamic keys", () => {
    expect(tDyn("error.nope", "fallback")).toBe("fallback");
    expect(tDyn("collector.cpu")).toBe("CPU");
  });
});
