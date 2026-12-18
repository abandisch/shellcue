import { Shell } from "@shellcue/api-bindings";
import { executeCommandTimeout } from "@shellcue/api-bindings-wrappers";
import { ArgumentParserResult } from "@shellcue/autocomplete-parser";
import { Suggestion } from "@shellcue/shared/internal";
import { getCommand } from "@shellcue/shell-parser";
import { afterEach, describe, expect, it, vi } from "vitest";
import { GeneratorState } from "../../generators/helpers";
import { createGeneratorState } from "../generators";
import { createInsertionState } from "../insertion";
import { AutocompleteState, NamedSetState } from "../types";

vi.mock("@shellcue/api-bindings", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  Shell: { insert: vi.fn() },
}));

vi.mock("@shellcue/api-bindings-wrappers", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  executeCommandTimeout: vi.fn(),
}));

const makeState = (buffer: string, suggestions: Suggestion[] = []) => {
  const command = getCommand(buffer, {});
  const tokens = command?.tokens ?? [];
  return {
    figState: { buffer, cursorLocation: buffer.length },
    command,
    parserResult: {
      searchTerm: tokens[tokens.length - 1]?.text ?? "",
      commandIndex: 0,
    },
    settings: {},
    fuzzySearchEnabled: false,
    suggestions,
    selectedIndex: 0,
    updateVisibilityPostInsert: vi.fn(),
  } as unknown as AutocompleteState;
};

const lastInsert = () => {
  const { calls } = vi.mocked(Shell.insert).mock;
  return calls[calls.length - 1]?.[0];
};

const insert = (buffer: string, item: Suggestion, execute = false) => {
  const state = makeState(buffer);
  createInsertionState(vi.fn(), () => state).insertTextForItem(item, execute);
  return lastInsert();
};

const insertCommonPrefix = (buffer: string, suggestions: Suggestion[]) => {
  const state = makeState(buffer, suggestions);
  const insertion = createInsertionState(vi.fn(), () => state);
  state.insertTextForItem = insertion.insertTextForItem;
  insertion.insertCommonPrefix();
  return lastInsert();
};

const fromFiles = (name: string, type: "file" | "folder" = "file") => ({
  name,
  type,
  fromGenerator: true,
});

const inFolder = (name: string) => ({
  ...fromFiles(name),
  getQueryTerm: (term: string) => term.slice(term.lastIndexOf("/") + 1),
});

const autoExecute: Suggestion = {
  name: "dir",
  type: "auto-execute",
  insertValue: "\n",
  fromGenerator: true,
};

afterEach(() => {
  vi.clearAllMocks();
});

describe("inserting names", () => {
  it("quotes a generated file name with shell syntax", () => {
    expect(insert("cat ", fromFiles("a;rm -rf ~"))).toBe("'a;rm -rf ~'");
  });

  it("keeps a folder's slash outside the quotes", () => {
    expect(insert("cd ", fromFiles("a$b/", "folder"))).toBe("'a$b'/");
  });

  it("does not honour {cursor} in a file name", () => {
    expect(insert("cat ", fromFiles("a{cursor}b"))).toBe("'a{cursor}b'");
  });

  it("does not honour {cursor} in a generator's insertValue", () => {
    const item = { name: "x", insertValue: "x{cursor}", fromGenerator: true };
    expect(insert("cmd ", item)).toBe("'x{cursor}'");
  });

  it("honours {cursor} in a spec's static insertValue", () => {
    const item = { name: "-s", insertValue: '-s "{cursor}"' };
    expect(insert("seq ", item)).toBe('-s ""\x1b[D');
  });

  it("keeps {cursor} in a history entry as typed", () => {
    const item: Suggestion = {
      name: "echo {cursor}",
      type: "history",
      insertValue: "echo {cursor}",
    };
    expect(insert("ec", item)).toBe("ho {cursor}");
  });

  it("puts the cursor after an option's separator", () => {
    const item: Suggestion = {
      name: "--foo",
      type: "option",
      separatorToAdd: "=",
      shouldAddSpace: true,
    };
    expect(insert("cmd --f", item)).toBe("oo= \x1b[D");
    expect(insert("cmd --f", item, true)).toBe("oo=\n");
  });

  it("keeps a spec's own ~ bare", () => {
    expect(insert("cd ", { name: "~", type: "arg" })).toBe("~");
  });

  it("keeps a spec's own ~/ unquoted so it still expands", () => {
    expect(insert("cd ", { name: "~/my dir", type: "arg" })).toBe(
      "~/'my dir'",
    );
    expect(insert("cd ", { name: "~/docs", type: "arg" })).toBe("~/docs");
  });

  it("quotes a generated name starting with ~", () => {
    const item = { name: "~user", type: "arg" as const, fromGenerator: true };
    expect(insert("cd ", item)).toBe("'~user'");
  });

  it("inserts a file starting with - as ./-name", () => {
    expect(insert("rm -", fromFiles("-rf"))).toBe("\b./-rf");
  });

  it("adds no ./ when the name follows a folder", () => {
    const item = {
      ...fromFiles("-rf"),
      getQueryTerm: (term: string) => term.slice(term.lastIndexOf("/") + 1),
    };
    expect(insert("rm dir/-", item)).toBe("rf");
  });

  it("keeps a static insertValue ending in a newline", () => {
    expect(insert("nr ", { name: "-", insertValue: "-\n" })).toBe("-\n");
  });

  it("escapes a common prefix of generated names", () => {
    const suggestions = [fromFiles("x;rm a"), fromFiles("x;rm b")];
    expect(insertCommonPrefix("cat x", suggestions)).toBe("\b'x;rm '");
  });

  it("runs a generated auto-execute item with a bare newline", () => {
    expect(insert("cd dir", autoExecute)).toBe("\n");
  });

  it("adds no separator to a generated name", () => {
    const item: Suggestion = {
      name: "--foo",
      type: "option",
      separatorToAdd: "=",
      fromGenerator: true,
    };
    expect(insert("cmd --f", item)).toBe("oo");
  });
});

describe("deleting what the user typed", () => {
  it("counts every escaped space", () => {
    expect(insert("cat a\\ b\\ c", fromFiles("a b c;d"))).toBe(
      `${"\b".repeat(7)}'a b c;d'`,
    );
  });

  it("replaces backslash-escaped spaces with a quoted name", () => {
    expect(insert("cat a\\ b\\ c", fromFiles("a b c d"))).toBe(
      `${"\b".repeat(7)}'a b c d'`,
    );
    expect(insert("cd a\\ b", fromFiles("a b/", "folder"))).toBe(
      `${"\b".repeat(4)}'a b'/`,
    );
  });

  it("keeps a typed opening quote the quoted name starts with", () => {
    expect(insert("cat 'my fi", fromFiles("my file"))).toBe("le'");
    expect(insert("cd 'a b", fromFiles("a b/", "folder"))).toBe("'/");
  });

  it("deletes a closed quoted word", () => {
    expect(insert("cat 'my fi'", fromFiles("my file;"))).toBe(
      `${"\b".repeat(7)}'my file;'`,
    );
  });

  it("deletes an opening double quote", () => {
    expect(insert('cat "my fi', fromFiles("my file"))).toBe(
      `${"\b".repeat(6)}'my file'`,
    );
  });

  it("keeps the quote a history entry carries", () => {
    const item: Suggestion = {
      name: 'hello world"',
      type: "history",
      insertValue: 'hello world"',
    };
    expect(insert('echo "hello wor', item)).toBe('ld"');
  });

  it("counts an emoji as one backspace", () => {
    expect(insert("cat 😀a", fromFiles("😀ab;"))).toBe("\b\b'😀ab;'");
  });

  it("counts an emoji as one backspace when guessing", () => {
    const item = { ...fromFiles("😀c;"), getQueryTerm: () => "😀c" };
    expect(insert("cat 😀b", item)).toBe("\b\b'😀c;'");
  });
});

describe("inserting after an open quote", () => {
  const hostile = "y\" ; touch pwned ; echo '";
  const names = [
    [hostile, `'y" ; touch pwned ; echo '"'"''`],
    ["$(x)", "'$(x)'"],
  ];
  const quotes = [
    ['cat "dir/', '"'],
    ["cat 'dir/", "'"],
    ["cat $'dir/", "'"],
  ];
  const cases = quotes.flatMap(([typed, closing]) =>
    names.map(([name, escaped]) => [typed, name, closing, escaped]),
  );

  it.each(cases)("closes %s before %j", (typed, name, closing, escaped) => {
    expect(insert(typed, inFolder(name))).toBe(`${closing}${escaped}`);
  });

  it("escapes a name after the closing quote", () => {
    expect(insert('cat "dir/', inFolder("a b"))).toBe("\"'a b'");
  });

  it("deletes a lone trailing backslash", () => {
    expect(insert("cat dir/\\", inFolder("a b"))).toBe("\b'a b'");
    expect(insert('cat "dir/\\', inFolder("a b"))).toBe("\b\"'a b'");
  });

  it("inserts nothing when the quoted word cannot be matched", () => {
    const item = { ...fromFiles("x"), getQueryTerm: () => "zz" };
    expect(insert('cat "ab', item)).toBeUndefined();
  });

  it("closes the quote before a common prefix", () => {
    const suggestions = [inFolder("x;rm a"), inFolder("x;rm b")];
    expect(insertCommonPrefix('cat "dir/x', suggestions)).toBe(
      "\b\"'x;rm '",
    );
  });

  it("closes the quote before an auto-execute newline", () => {
    expect(insert('cd "dir', autoExecute)).toBe('"\n');
  });
});

const runGenerator = async (generator: Fig.Generator) => {
  let generatorStates: GeneratorState[] = [];
  const setNamed: NamedSetState<AutocompleteState> = (_name, partial) => {
    const update =
      typeof partial === "function"
        ? partial({ generatorStates } as AutocompleteState)
        : partial;
    generatorStates = update.generatorStates ?? generatorStates;
  };
  const state = {
    parserResult: { currentArg: null, searchTerm: "" },
    generatorStates: [],
    figState: { cwd: "/", processUserIsIn: "zsh" },
    command: null,
  } as unknown as AutocompleteState;
  const { triggerGenerators } = createGeneratorState(setNamed, () => state);
  generatorStates = triggerGenerators({
    currentArg: { generators: [generator] },
    searchTerm: "",
    annotations: [],
    commandIndex: 0,
  } as unknown as ArgumentParserResult);
  await generatorStates[0].request;
  const { result } = generatorStates[0];
  expect(result.length).toBeGreaterThan(0);
  expect(result.every((suggestion) => suggestion.fromGenerator)).toBe(true);
  return result;
};

const insertAll = (suggestions: Suggestion[]) =>
  suggestions.map((suggestion) => insert("cmd ", suggestion));

describe("generator results are data", () => {
  it("escapes plain strings from a script", async () => {
    vi.mocked(executeCommandTimeout).mockResolvedValue({
      status: 0,
      stdout: "my file\n~user\n$(id)",
      stderr: "",
    });
    const result = await runGenerator({ script: ["ls"], splitOn: "\n" });
    const hasInsertValue = result.some((s) => "insertValue" in s);
    expect(hasInsertValue).toBe(false);
    expect(insertAll(result)).toEqual(["'my file'", "'~user'", "'$(id)'"]);
  });

  it("checks insertValues from a script's postProcess", async () => {
    vi.mocked(executeCommandTimeout).mockResolvedValue({
      status: 0,
      stdout: "",
      stderr: "",
    });
    const postProcess = () => [
      { name: "main", insertValue: "origin/main" },
      { name: "evil", insertValue: "x; rm -rf ~" },
    ];
    const result = await runGenerator({ script: ["git"], postProcess });
    expect(insertAll(result)).toEqual(["origin/main", "'x; rm -rf ~'"]);
  });

  it("checks insertValues from a custom generator", async () => {
    const custom = async () => [{ name: "id", insertValue: "`id`" }];
    const result = await runGenerator({ custom });
    expect(insertAll(result)).toEqual(["'`id`'"]);
  });

  it("escapes filepaths results", async () => {
    const custom = async () => [
      {
        type: "file" as const,
        name: "-rf",
        insertValue: "-rf",
        context: { templateType: "filepaths" as const },
      },
      {
        type: "folder" as const,
        name: "a b;c/",
        insertValue: "a b;c/",
        context: { templateType: "folders" as const },
      },
    ];
    const result = await runGenerator({
      custom,
      filterTemplateSuggestions: (suggestions) => suggestions,
    });
    expect(insertAll(result)).toEqual(["./-rf", "'a b;c'/"]);
  });

  it("escapes history template results", async () => {
    const result = await runGenerator({
      template: "history",
      filterTemplateSuggestions: () => [
        { name: "x|y", type: "arg", context: { templateType: "history" } },
      ],
    });
    expect(insertAll(result)).toEqual(["'x|y'"]);
  });

  it("escapes cached results", async () => {
    const custom = vi.fn(async () => [{ name: "a;b" }]);
    const generator: Fig.Generator = {
      custom,
      cache: { strategy: "max-age", ttl: 60_000, cacheKey: "insertion-test" },
    };
    await runGenerator(generator);
    const result = await runGenerator(generator);
    expect(custom).toHaveBeenCalledTimes(1);
    expect(insertAll(result)).toEqual(["'a;b'"]);
  });
});
