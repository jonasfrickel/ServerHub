import { fuzzyFilter, score } from "./fuzzy";

describe("fuzzy scorer", () => {
  it("matches subsequences, prioritizes prefix and word boundaries", () => {
    expect(score("pi", "Pi")).not.toBeNull();
    expect(score("pi", "Home Pi")).not.toBeNull();
    expect(score("pi", "Pi")).toBeGreaterThan(score("pi", "Home Pi") ?? 0);
    expect(score("zzz", "Pi")).toBeNull();
  });
  it("ranks launcher entries", () => {
    const items = ["Home Assistant", "Pi", "Portainer"];
    expect(fuzzyFilter(items, "po", (x) => x)).toEqual(["Portainer"]);
    expect(fuzzyFilter(items, "ha", (x) => x)[0]).toBe("Home Assistant");
  });
});
