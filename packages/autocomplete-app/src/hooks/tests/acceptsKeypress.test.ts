import { describe, expect, it } from "vitest";
import { acceptsKeypress } from "../acceptsKeypress";

describe("acceptsKeypress", () => {
  it("accepts a key from the session whose suggestions are showing", () => {
    expect(acceptsKeypress("a", "a", 3)).toBe(true);
  });

  it("drops a key from another session", () => {
    expect(acceptsKeypress("b", "a", 3)).toBe(false);
    expect(acceptsKeypress(undefined, "a", 3)).toBe(false);
  });

  it("drops a key while no suggestions are showing", () => {
    expect(acceptsKeypress("a", "a", 0)).toBe(false);
    expect(acceptsKeypress(undefined, undefined, 3)).toBe(false);
  });
});
