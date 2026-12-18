import { afterEach, describe, expect, it, vi } from "vitest";
import {
  MAX_INDEXED_COMMANDS,
  MAX_INDEXED_NAMES,
  updateAutocompleteIndexFromUserInsert,
} from "../sorting";

const stored = (key: string) =>
  JSON.parse(localStorage.getItem(key) || "{}") as Record<
    string,
    Record<string, number>
  >;

let now = 1;

describe("the index of inserted names", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("keeps only the most recent names per command", () => {
    vi.spyOn(Date, "now").mockImplementation(() => (now += 1));
    for (let i = 0; i <= MAX_INDEXED_NAMES; i += 1) {
      updateAutocompleteIndexFromUserInsert("git", `name${i}`);
    }
    for (const key of [
      "term_frequency_index_fig_only",
      "term_frequency_index_fig_only_recency",
    ]) {
      const names = Object.keys(stored(key).git);
      expect(names).toHaveLength(MAX_INDEXED_NAMES);
      expect(names).not.toContain("name0");
      expect(names).toContain(`name${MAX_INDEXED_NAMES}`);
    }
  });

  it("keeps only the most recently used commands", () => {
    vi.spyOn(Date, "now").mockImplementation(() => (now += 1));
    for (let i = 0; i <= MAX_INDEXED_COMMANDS; i += 1) {
      updateAutocompleteIndexFromUserInsert(`cmd${i}`, "x");
    }
    for (const key of [
      "term_frequency_index_fig_only",
      "term_frequency_index_fig_only_recency",
    ]) {
      const cmds = Object.keys(stored(key));
      expect(cmds).toHaveLength(MAX_INDEXED_COMMANDS);
      expect(cmds).not.toContain("git");
      expect(cmds).toContain(`cmd${MAX_INDEXED_COMMANDS}`);
    }
  });

  it("copes with a huge stored index", async () => {
    const huge: Record<string, number> = {};
    for (let i = 0; i < 500_000; i += 1) huge[`n${i}`] = i;
    const recency: Record<string, Record<string, number>> = { big: huge };
    for (let i = 0; i < MAX_INDEXED_COMMANDS; i += 1) recency[`c${i}`] = {};
    localStorage.setItem(
      "term_frequency_index_fig_only_recency",
      JSON.stringify(recency),
    );
    localStorage.setItem("term_frequency_index_fig_only", "{}");
    vi.resetModules();
    const sorting = await import("../sorting");

    expect(() =>
      sorting.updateAutocompleteIndexFromUserInsert("new", "x"),
    ).not.toThrow();
    const kept = Object.keys(stored("term_frequency_index_fig_only_recency"));
    expect(kept).toContain("big");
  });
});
