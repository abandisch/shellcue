import { describe, expect, it } from "vitest";
import { splitPrefix } from "../splitPrefix";

describe("splitPrefix", () => {
  it("treats a common prefix with pattern characters as plain text", () => {
    expect(splitPrefix("a(1", "a(")).toEqual(["a(", "1"]);
    expect(splitPrefix("a(2", "a(")).toEqual(["a(", "2"]);
    expect(splitPrefix("(a+)+x", "(a+)+")).toEqual(["(a+)+", "x"]);
    expect(splitPrefix("aaaa", "(a+)+")).toBeNull();
  });

  it("ignores case and keeps the name's own spelling", () => {
    expect(splitPrefix("README.md", "read")).toEqual(["READ", "ME.md"]);
    expect(splitPrefix("ls", "cd")).toBeNull();
  });
});
