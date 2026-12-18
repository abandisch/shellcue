import { executeLoginShell } from "@shellcue/api-bindings-wrappers";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  clearHistory,
  effectiveHistoryMode,
  getFullHistorySuggestions,
  isHistoryEnabled,
  syncHistoryWithSetting,
} from "../index";

vi.mock("@shellcue/api-bindings-wrappers", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  executeLoginShell: vi.fn(),
}));

vi.mock("@shellcue/autocomplete-parser", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  loadSubcommandCached: vi.fn().mockRejectedValue(new Error("no spec")),
  parseArguments: vi.fn().mockRejectedValue(new Error("no spec")),
}));

const shownNames = () =>
  getFullHistorySuggestions("", null, "/bin/zsh").map((s) => s.name);

describe("zsh history follows the history setting", () => {
  afterEach(() => {
    clearHistory();
    vi.mocked(executeLoginShell).mockReset();
  });

  it("treats unset and off as disabled", () => {
    expect(isHistoryEnabled(undefined)).toBe(false);
    expect(isHistoryEnabled("off")).toBe(false);
    expect(isHistoryEnabled("show")).toBe(true);
    expect(isHistoryEnabled("history_only")).toBe(true);
  });

  it("lets the history toggle do nothing while history is off", () => {
    expect(effectiveHistoryMode(undefined, true)).toBe("off");
    expect(effectiveHistoryMode("off", true)).toBe("off");
    expect(effectiveHistoryMode("show", false)).toBe("show");
    expect(effectiveHistoryMode("show", true)).toBe("history_only");
    expect(effectiveHistoryMode("history_only", false)).toBe("history_only");
    expect(effectiveHistoryMode("history_only", true)).toBe("off");
  });

  it("never runs the shell while the setting is unset or off", () => {
    syncHistoryWithSetting(undefined);
    syncHistoryWithSetting("off");
    expect(executeLoginShell).not.toHaveBeenCalled();
    expect(shownNames()).toEqual([]);
  });

  it("reads zsh history once when turned on and forgets it when turned off", async () => {
    vi.mocked(executeLoginShell).mockResolvedValue("ls -la\ngit status");

    syncHistoryWithSetting("show");
    syncHistoryWithSetting("show");
    expect(executeLoginShell).toHaveBeenCalledTimes(1);
    expect(executeLoginShell).toHaveBeenCalledWith({
      command: "fc -R; fc -ln -5000",
      shell: "zsh",
    });
    await vi.waitFor(() =>
      expect(shownNames()).toEqual(["ls -la", "git status"]),
    );

    syncHistoryWithSetting("off");
    expect(shownNames()).toEqual([]);
  });

  it("drops a load that finishes after the setting was turned off", async () => {
    let resolveShell: (value: string) => void = () => {};
    vi.mocked(executeLoginShell).mockReturnValue(
      new Promise<string>((resolve) => {
        resolveShell = resolve;
      }),
    );

    syncHistoryWithSetting("history_only");
    syncHistoryWithSetting("off");
    resolveShell("ls -la");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(shownNames()).toEqual([]);
  });
});
