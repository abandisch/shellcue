import { executeCommand } from "@shellcue/api-bindings-wrappers";
import { Annotation } from "@shellcue/autocomplete-parser";
import { describe, expect, it, vi } from "vitest";
import { getCustomSuggestions } from "../customSuggestionsGenerator";
import { keepWholeNames, withWholeNameListing } from "../directoryListing";

vi.mock("@shellcue/api-bindings-wrappers", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  executeCommand: vi.fn(),
}));

const output = (stdout: string) => ({ status: 0, stdout, stderr: "" });

// What `ls -1ApL` and `find -print0` print for a folder holding "x\ny", "real/" and "file".
const LS = "file\nreal/\nx\ny";
const FIND = "./x\ny\0./real\0./file\0";

describe("keepWholeNames", () => {
  it("drops the pieces of a name with a line break", () => {
    expect(keepWholeNames(LS, FIND)).toBe("file\nreal/");
  });

  it("keeps a real file that shares a piece's name, once", () => {
    expect(keepWholeNames("x\nx\ny", "./x\0./x\ny\0")).toBe("x");
  });

  it("keeps names with spaces, quotes and question marks", () => {
    const names = "./a b\0./it's\0./a?b\0./café\0";
    expect(keepWholeNames("a b\nit's\na?b\ncafé", names)).toBe(
      "a b\nit's\na?b\ncafé",
    );
  });

  it("lists nothing when the names cannot be read", () => {
    expect(keepWholeNames(LS, "")).toBe("");
  });
});

describe("withWholeNameListing", () => {
  it("checks a directory listing against NUL-separated names", async () => {
    const execute = vi.fn(async ({ command }: Fig.ExecuteCommandInput) =>
      output(command === "ls" ? LS : FIND),
    );
    const listing = await withWholeNameListing(execute)({
      command: "ls",
      args: ["-1ApL"],
      cwd: "/dir",
    });
    expect(listing.stdout).toBe("file\nreal/");
    expect(execute).toHaveBeenCalledWith({
      command: "find",
      args: ["-L", ".", "-mindepth", "1", "-maxdepth", "1", "-print0"],
      cwd: "/dir",
    });
  });

  it("passes other commands through untouched", async () => {
    const execute = vi.fn(async () => output("x\ny"));
    const wrapped = withWholeNameListing(execute);
    const result = await wrapped({ command: "git", args: ["branch"] });
    expect(result.stdout).toBe("x\ny");
    expect(execute).toHaveBeenCalledTimes(1);
  });
});

describe("custom generators", () => {
  it("get a listing without the pieces of a name with a line break", async () => {
    vi.mocked(executeCommand).mockImplementation(async ({ command }) =>
      output(command === "ls" ? LS : FIND),
    );
    const custom = async (
      _tokens: string[],
      execute: Fig.ExecuteCommandFunction,
    ) => {
      const { stdout } = await execute({ command: "ls", args: ["-1ApL"] });
      return stdout.split("\n").map((name) => ({ name }));
    };
    const context = {
      annotations: [] as Annotation[],
      tokenArray: [] as string[],
      currentWorkingDirectory: "/",
      currentProcess: "zsh",
      sshPrefix: "",
      searchTerm: "",
      environmentVariables: {},
    };
    const names = (await getCustomSuggestions({ custom }, context)).map(
      (suggestion) => suggestion.name,
    );
    expect(names).toEqual(["file", "real/"]);
  });
});
