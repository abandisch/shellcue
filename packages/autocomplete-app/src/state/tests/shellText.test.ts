import { describe, expect, it } from "vitest";
import {
  escapeInsertion,
  hasUnsafeControlChars,
  isSafeInsertValue,
  replaceTypedSuffix,
  withoutUnsafeSuggestions,
} from "../shellText";

describe("escapeInsertion", () => {
  const cases: [string, string, boolean, string][] = [
    ["a safe name", "v1.0_a@b:c,d+e%-f", false, "v1.0_a@b:c,d+e%-f"],
    ["a space", "my file", false, "'my file'"],
    ["several spaces", "a b c", false, "'a b c'"],
    ["a backslash and a space", "a\\ b", false, "'a\\ b'"],
    ["a semicolon", "a;rm -rf ~", false, "'a;rm -rf ~'"],
    ["a dollar", "$HOME", false, "'$HOME'"],
    ["a backtick", "a`id`", false, "'a`id`'"],
    ["braces", "{a,b}", false, "'{a,b}'"],
    ["a single quote", "it's", false, "'it'\"'\"'s'"],
    ["a leading tilde", "~user", false, "'~user'"],
    ["a leading equals sign", "=cmd", false, "'=cmd'"],
    ["an inner equals sign", "key=value", false, "key=value"],
    ["a leading dash", "-rf", false, "-rf"],
    ["a carriage return", "a\rb", false, "'a\rb'"],
    ["a line feed", "a\nb", false, "'a\nb'"],
    ["an escape", "a\x1bb", false, "'a\x1bb'"],
    ["a delete", "a\x7fb", false, "'a\x7fb'"],
    ["a cursor marker", "a{cursor}b", false, "'a{cursor}b'"],
    ["a Unicode name", "café-日本語", false, "café-日本語"],
    ["a decomposed accent", "cafe\u0301", false, "cafe\u0301"],
    ["a folder", "my dir/", true, "'my dir'/"],
    ["a folder needing quotes", "a;b/", true, "'a;b'/"],
    ["a folder without its slash", "a;b", true, "'a;b'"],
    ["an empty name", "", false, ""],
  ];

  it.each(cases)("handles %s", (_label, name, isFolder, expected) => {
    expect(escapeInsertion(name, isFolder)).toBe(expected);
  });
});

describe("isSafeInsertValue", () => {
  const accepted = [
    "origin/main",
    "-- my file",
    "name,",
    "trailing ",
    "S3Bucket=b,S3Key=",
    '"quoted; value"',
    '\\"git\\"',
    "$HOME/x",
    '"$HOME"',
    "a\\;b",
    "'a;b $(id)'",
    "$'a\\'b'",
    "a=b",
    "'*.txt'",
    '"a*b"',
    "a\\*b",
    "'!x'",
    "x\\ ~y",
  ];
  const refused = [
    "a;b",
    "a&b",
    "a|b",
    "a>b",
    "a<b",
    "`id`",
    "$(id)",
    "${x}",
    "(x)",
    "{a,b}",
    "a\nb",
    '"$(id)"',
    '"${x}"',
    '"`id`"',
    "'unclosed",
    '"unclosed',
    "trailing\\",
    "$'a\\'b'; rm x",
    "*.txt",
    "a?b",
    "[ab]",
    "a!b",
    "~user",
    "x ~",
    "=cmd",
    "#x",
    "^x",
    '"a!b"',
    "$[1]",
    '"$[1]"',
  ];

  it.each(accepted)("accepts %j", (value) => {
    expect(isSafeInsertValue(value)).toBe(true);
  });

  it.each(refused)("refuses %j", (value) => {
    expect(isSafeInsertValue(value)).toBe(false);
  });
});

describe("hasUnsafeControlChars", () => {
  const controls = ["\r", "\n", "\x1b", "\x7f", "\x00", "\x9b"];

  it.each(controls)("drops a name holding %j", (char) => {
    expect(hasUnsafeControlChars({ name: `a${char}b` })).toBe(true);
    expect(hasUnsafeControlChars({ name: ["ok", `a${char}`] })).toBe(true);
  });

  it.each(controls)("drops an insertValue holding %j", (char) => {
    const suggestion = { name: "a", insertValue: `a${char}b` };
    expect(hasUnsafeControlChars(suggestion)).toBe(true);
  });

  it("keeps plain suggestions", () => {
    const suggestion = { name: "café", insertValue: "a b" };
    expect(hasUnsafeControlChars(suggestion)).toBe(false);
  });

  it("keeps a static insertValue that ends in a newline", () => {
    expect(hasUnsafeControlChars({ name: "-", insertValue: "-\n" })).toBe(false);
  });

  it("drops a generator insertValue that ends in a newline", () => {
    const suggestion = { name: "x", insertValue: "x\n", fromGenerator: true };
    expect(hasUnsafeControlChars(suggestion)).toBe(true);
  });

  const bidi = ["\u061c", "\u200f", "\u202e", "\u2066"];

  it.each(bidi)("drops a name holding the bidi control %j", (char) => {
    expect(hasUnsafeControlChars({ name: `a${char}b` })).toBe(true);
  });

  it("keeps a name with a zero-width joiner", () => {
    expect(hasUnsafeControlChars({ name: "👩\u200d💻" })).toBe(false);
  });
});

describe("withoutUnsafeSuggestions", () => {
  it("drops a suggestion with a control character and keeps a clean one", () => {
    const clean = { name: "ok" };
    expect(withoutUnsafeSuggestions([{ name: "a\x1bb" }, clean])).toEqual([
      clean,
    ]);
  });
});

describe("replaceTypedSuffix", () => {
  const cases: [
    string,
    string,
    { length: number; closingQuote: string } | undefined,
  ][] = [
    ["my\\ fi", "my fi", { length: 6, closingQuote: "" }],
    ["a\\ b\\ c", "a b c", { length: 7, closingQuote: "" }],
    ["'my fi", "my fi", { length: 6, closingQuote: "" }],
    ["'my fi'", "my fi", { length: 7, closingQuote: "" }],
    ['"my fi', "my fi", { length: 6, closingQuote: "" }],
    ["'my dir'/fi", "fi", { length: 2, closingQuote: "" }],
    ["my\\ dir/a\\ b", "a b", { length: 4, closingQuote: "" }],
    ["abc", "", { length: 0, closingQuote: "" }],
    ["abc", "xyz", { length: 3, closingQuote: "" }],
    ["ab", "a b c", { length: 2, closingQuote: "" }],
    ['"dir/', "", { length: 0, closingQuote: '"' }],
    ["'dir/", "", { length: 0, closingQuote: "'" }],
    ["$'dir/", "", { length: 0, closingQuote: "'" }],
    ['ab"cd', "cd", { length: 2, closingQuote: '"' }],
    ["'dir/'f", "f", { length: 1, closingQuote: "" }],
    ["'ab'cd", "bcd", { length: 4, closingQuote: "'" }],
    ["dir/\\", "", { length: 1, closingQuote: "" }],
    ['"dir/\\', "", { length: 1, closingQuote: '"' }],
    ["$'a\\'", "", { length: 0, closingQuote: "'" }],
    ["$'a\\'b", "'b", undefined],
    ['"ab', "zz", undefined],
  ];

  it.each(cases)("typed %j replacing %j", (typed, suffix, expected) => {
    expect(replaceTypedSuffix(typed, suffix)).toEqual(expected);
  });
});
