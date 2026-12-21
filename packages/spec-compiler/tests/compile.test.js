import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { checkOutputs, compileSpecs } from "../src/compile.js";
import { checkCode, parseEntry } from "../src/rules.js";

const FIXTURES = fileURLToPath(new URL("./fixtures/", import.meta.url));
const tempDirs = [];

async function makeTempDir() {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "spec-compiler-"));
  tempDirs.push(dir);
  return dir;
}

// The package.json sits beside the out dir so Node loads the emitted .js files as ESM.
async function compileInto(srcDir, add) {
  const tmp = await makeTempDir();
  await fs.writeFile(path.join(tmp, "package.json"), '{ "type": "module" }\n');
  const outDir = path.join(tmp, "out");
  const summary = await compileSpecs({ srcDir, outDir, add });
  return { outDir, summary };
}

async function listFiles(dir, prefix = "") {
  const found = [];
  for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
    const rel = `${prefix}${entry.name}`;
    if (entry.isDirectory()) {
      found.push(...(await listFiles(path.join(dir, entry.name), `${rel}/`)));
    } else {
      found.push(rel);
    }
  }
  return found.sort();
}

const readJson = async (file) => JSON.parse(await fs.readFile(file, "utf8"));
const importOutput = (outDir, rel) =>
  import(pathToFileURL(path.join(outDir, rel)).href);
const fixtureSrc = (name) => path.join(FIXTURES, name, "src");

afterAll(async () => {
  await Promise.all(
    tempDirs.map((dir) => fs.rm(dir, { recursive: true, force: true })),
  );
});

describe("compileSpecs on the ok fixture", () => {
  let outDir;
  let summary;

  beforeAll(async () => {
    ({ outDir, summary } = await compileInto(fixtureSrc("ok")));
  });

  it("writes the index and summary", async () => {
    expect(await readJson(path.join(outDir, "index.json"))).toEqual({
      completions: [
        "@scope/cli",
        "argo",
        "aws",
        "aws/s3",
        "c++",
        "copilot",
        "deno",
        "git",
        "heroku",
        "hub",
        "infracost",
        "nc",
        "rush",
      ],
      diffVersionedCompletions: ["heroku"],
    });
    expect(summary).toEqual({
      specs: 14,
      completions: 13,
      diffVersioned: ["heroku"],
      iconsReplaced: 1,
      bytes: expect.any(Number),
    });
  });

  it("emits exactly the expected files", async () => {
    expect(await listFiles(outDir)).toEqual([
      "@scope/cli.js",
      "argo.js",
      "aws.js",
      "aws/s3.js",
      "c++.js",
      "copilot.js",
      "deno.js",
      "git.js",
      "heroku/1.0.0.js",
      "heroku/index.js",
      "hub.js",
      "index.json",
      "infracost.js",
      "nc.js",
      "rush.js",
    ]);
  });

  it("emits specs whose unused imports name a dropped spec or an unlisted package", async () => {
    expect(await listFiles(outDir)).toEqual(
      expect.arrayContaining(["argo.js", "nc.js"]),
    );
  });

  it("bundles the pinned yaml and semver", async () => {
    const copilot = await importOutput(outDir, "copilot.js");
    expect(copilot.default.args.generators.postProcess("a: 1\nb: 2")).toEqual([
      { name: "a" },
      { name: "b" },
    ]);
    const infracost = await importOutput(outDir, "infracost.js");
    expect(infracost.default.args.generators.postProcess(" v1.2.3 ")).toEqual([
      { name: "1.2.3" },
    ]);
  });

  it("removes remote icon literals and keeps fig icons", async () => {
    for (const file of ["git.js", "hub.js"]) {
      const code = await fs.readFile(path.join(outDir, file), "utf8");
      expect(code).not.toContain("https://example.invalid");
      expect(code).toContain("fig://icon?type=git");
    }
  });

  it("bundles aliases and replaces the ai generator", async () => {
    const hub = await importOutput(outDir, "hub.js");
    expect(Object.keys(hub)).toEqual(["default"]);
    expect(hub.default.name).toBe("git");
    const commit = hub.default.subcommands.find((s) => s.name === "commit");
    await expect(commit.args.generators.custom()).resolves.toEqual([]);
  });

  it("keeps the exports of diff-versioned specs", async () => {
    const index = await importOutput(outDir, "heroku/index.js");
    expect(Object.keys(index).sort()).toEqual(["default", "getVersionCommand"]);
    const version = await importOutput(outDir, "heroku/1.0.0.js");
    expect(Object.keys(version).sort()).toEqual(["default", "versions"]);
    expect(version.default.name).toBe("heroku");
  });
});

describe("compileSpecs refuses", () => {
  it("imports of packages that are not allowed", async () => {
    await expect(compileInto(fixtureSrc("bad-package"))).rejects.toThrow(
      /"left-pad" from .*pad\.ts/,
    );
  });

  it("specs without a default export", async () => {
    await expect(compileInto(fixtureSrc("no-default"))).rejects.toThrow(
      "nodefault: no default export",
    );
  });

  it("imports that reach outside the specs", async () => {
    await expect(compileInto(fixtureSrc("outside"))).rejects.toThrow(
      /import of "\.\.\/outside" from .*escape\.ts leaves the specs/,
    );
  });

  it("absolute imports that reach outside the specs", async () => {
    const checkout = await makeTempDir();
    const srcDir = path.join(checkout, "src");
    await fs.mkdir(srcDir);
    const lib = path.join(checkout, "lib.js");
    await fs.writeFile(lib, 'export const NAME = "abs";\n');
    await fs.writeFile(
      path.join(srcDir, "abs.ts"),
      `import { NAME } from ${JSON.stringify(lib)};\n\nexport default { name: NAME };\n`,
    );

    const error = await compileInto(srcDir).catch((e) => e);
    expect(error).toBeInstanceOf(Error);
    expect(error.message).toContain(`import of "${lib}" from `);
    expect(error.message).toMatch(/abs\.ts leaves the specs/);
  });

  it("a specs source that is a symlink", async () => {
    const link = path.join(await makeTempDir(), "src");
    await fs.symlink(fixtureSrc("ok"), link);
    await expect(compileInto(link)).rejects.toThrow(
      `specs source ${link} is a symlink`,
    );
  });

  it("bundling a dropped spec", async () => {
    await expect(compileInto(fixtureSrc("dropped-import"))).rejects.toThrow(
      "dropped spec bundled: q.ts",
    );
  });

  it("version files without a versions export", async () => {
    await expect(compileInto(fixtureSrc("no-versions"))).rejects.toThrow(
      "tool/1.0.0: no versions export",
    );
  });

  it("a top-level spec named index", async () => {
    await expect(compileInto(fixtureSrc("top-level-index"))).rejects.toThrow(
      'a top-level spec named "index" is not allowed',
    );
  });
});

describe("compileSpecs program rules", () => {
  it("accepts allowed programs, reviewed shell strings and description text", async () => {
    const { outDir } = await compileInto(fixtureSrc("rules-ok"));
    expect(await listFiles(outDir)).toEqual(["index.json", "tool.js"]);
  });

  it("refuses a command that is not on the allow-list and says what to do", async () => {
    const error = await compileInto(fixtureSrc("not-allowed")).catch((e) => e);
    expect(error).toBeInstanceOf(Error);
    expect(error.message).toContain(
      'net.ts: command "curl -s https://example.invalid/search" is not on the allow-list',
    );
    expect(error.message).toContain("allowed-commands.txt");
    expect(error.message).toContain("reviewed-shell-strings.json");
  });

  it("refuses a program name that is not a literal", async () => {
    await expect(compileInto(fixtureSrc("not-literal"))).rejects.toThrow(
      "dyn.ts: a program name is not a string literal",
    );
  });

  it("refuses a shell string that is not reviewed", async () => {
    await expect(compileInto(fixtureSrc("shell-string"))).rejects.toThrow(
      'sh.ts: shell "bash" runs a string that is not on the reviewed list',
    );
  });

  it("refuses an executor called with a string", async () => {
    await expect(compileInto(fixtureSrc("executor-string"))).rejects.toThrow(
      'str.ts: executor "run" is used without an object literal',
    );
  });

  it("refuses a script function that returns an array built elsewhere", async () => {
    await expect(compileInto(fixtureSrc("script-function"))).rejects.toThrow(
      "fn.ts: a script is not built from an array literal",
    );
  });

  it("refuses a .js helper, which is never checked", async () => {
    await expect(compileInto(fixtureSrc("js-helper"))).rejects.toThrow(
      "not a .ts source: helper.js",
    );
  });

  it("refuses network, eval and global object uses in code", async () => {
    const error = await compileInto(fixtureSrc("forbidden-globals")).catch(
      (e) => e,
    );
    expect(error).toBeInstanceOf(Error);
    for (const line of [
      'document.ts: uses "document"',
      'eval.ts: uses "eval"',
      'eventsource.ts: uses "EventSource"',
      'fetch.ts: uses "fetch"',
      'function.ts: uses "Function"',
      'globalthis.ts: uses "globalThis"',
      "import.ts: uses dynamic import()",
      'self.ts: uses "self"',
      'websocket.ts: uses "WebSocket"',
      'window.ts: uses "window"',
      'xhr.ts: uses "XMLHttpRequest"',
    ]) {
      expect(error.message).toContain(`\n  ${line}`);
    }
  });

  it("keeps network clients and runners off the committed allow-list", async () => {
    const programs = (
      await fs.readFile(
        fileURLToPath(new URL("../allowed-commands.txt", import.meta.url)),
        "utf8",
      )
    )
      .split("\n")
      .map((line) => line.split(" ")[0]);
    for (const name of ["curl", "wget", "npx", "make", "npm", "bash"]) {
      expect(programs).not.toContain(name);
    }
  });
});

describe("checkCode", () => {
  const rules = {
    commands: [
      "cat ...",
      "find ...",
      "git --no-optional-locks branch ...",
      "git branch",
      "ls ...",
    ].map(parseEntry),
    shellStrings: new Set(["ls -1"]),
  };

  it("ignores words in strings, templates and regular expressions", () => {
    const code =
      'const d="curl fetch(x) window";const r=/"curl"\\/[/]fetch/g;const t=`eval ${d} import(`;';
    expect(checkCode(code, rules)).toEqual([]);
  });

  it("reads a slash after an if condition as a regular expression", () => {
    expect(checkCode("if(a)/fetch/.test(b);", rules)).toEqual([]);
  });

  it("reads a slash after a value as division", () => {
    expect(checkCode("const x=a/2/fetch;", rules)).toEqual(['uses "fetch"']);
  });

  it("ignores property names and keys", () => {
    expect(checkCode("const o={fetch:1,window:2};o.document;", rules)).toEqual(
      [],
    );
  });

  it("checks a shell string given as command and args", () => {
    expect(
      checkCode('x({command:"bash",args:["-c","ls -1"]});', rules),
    ).toEqual([]);
    expect(
      checkCode('x({command:"bash",args:["-c","ls -1;curl x"]});', rules),
    ).toEqual(['shell "bash" runs a string that is not on the reviewed list']);
  });

  it("checks method scripts and shorthand programs", () => {
    expect(checkCode('const g={script(t){return["ls"]}};', rules)).toEqual([]);
    expect(checkCode("const g={script(t){return t}};", rules)).toEqual([
      "a script is not built from an array literal",
    ]);
    expect(checkCode("const g={command,args:[]};", rules)).toEqual([
      "a program name is not a string literal",
    ]);
  });

  it("refuses an executor reached through a member", () => {
    expect(
      checkCode('const g={custom:async(t,e)=>e.call(null,"ls")};', rules),
    ).toEqual(['executor "e" is used without an object literal']);
  });

  it("accepts an exact entry and a plain reader with any arguments", () => {
    expect(checkCode('const g={script:["git","branch"]};', rules)).toEqual([]);
    expect(checkCode('x({command:"git",args:["branch"]});', rules)).toEqual([]);
    expect(checkCode('const g={script:["cat","-n","a"]};', rules)).toEqual([]);
  });

  it("refuses an exact entry with one more literal argument", () => {
    expect(
      checkCode('const g={script:["git","branch","-D","main"]};', rules),
    ).toEqual(['command "git branch -D main" is not on the allow-list']);
  });

  it("refuses an open entry that is not a plain reader with only literals", () => {
    const code =
      'const g={script:["git","--no-optional-locks","branch","-a"]};';
    expect(checkCode(code, rules)).toEqual([
      'command "git --no-optional-locks branch -a" is not on the allow-list',
    ]);
  });

  it("refuses a command that only shares its program with an entry", () => {
    expect(checkCode('const g={script:["git","fetch"]};', rules)).toEqual([
      'command "git fetch" is not on the allow-list',
    ]);
  });

  it("refuses find with an action that runs or writes", () => {
    expect(
      checkCode('const g={script:["find",".","-exec","rm","{}",";"]};', rules),
    ).toEqual(['find runs or writes with "-exec"']);
    expect(checkCode('const g={script:["find",d,"-delete"]};', rules)).toEqual(
      ['find runs or writes with "-delete"'],
    );
  });

  it("accepts a variable only after the literal prefix", () => {
    expect(
      checkCode(
        'const g={script:["git","--no-optional-locks","branch",x]};',
        rules,
      ),
    ).toEqual([]);
    expect(checkCode('const g={script:["git",x,"branch"]};', rules)).toEqual([
      'command "git ..." is not on the allow-list',
    ]);
  });

  it("accepts object-form args that are not a literal only for an open bare entry", () => {
    expect(checkCode('x({command:"cat",args:files});', rules)).toEqual([]);
    expect(checkCode('x({command:"cat",args});', rules)).toEqual([]);
    expect(checkCode('x({command:"git",args:a});', rules)).toEqual([
      'command "git ..." is not on the allow-list',
    ]);
  });

  it("parses entries and refuses bad ones", () => {
    expect(parseEntry('docker ps --format "{{ json . }}"')).toEqual({
      words: ["docker", "ps", "--format", "{{ json . }}"],
      open: false,
    });
    expect(parseEntry("asdf list ...")).toEqual({
      words: ["asdf", "list"],
      open: true,
    });
    for (const line of [
      "git ...",
      "git --no-optional-locks ...",
      "git -c x=y branch",
      "find . -delete",
      "curl ...",
      "ls  -1",
      "ls ... -1",
    ]) {
      expect(() => parseEntry(line)).toThrow("allowed-commands.txt");
    }
  });

  it("refuses assigning a script or command property", () => {
    expect(checkCode('g.script=["curl"];', rules)).toEqual([
      'assigns a "script" property',
    ]);
    expect(checkCode('g["command"]="curl";', rules)).toEqual([
      'assigns a "command" property',
    ]);
  });

  it("refuses a computed script or command key", () => {
    expect(checkCode('const g={["script"]:["curl"]};', rules)).toEqual([
      'uses a computed "script" key',
    ]);
  });

  it("finds the executor of loadSpec", () => {
    expect(
      checkCode('const s={loadSpec:async(t,run)=>run("x")};', rules),
    ).toEqual(['executor "run" is used without an object literal']);
  });

  it("refuses more browser globals", () => {
    const code =
      "navigator.sendBeacon(u);new Image();new Worker(u);new SharedWorker(u);top.x;parent.x;frames.x;";
    expect(checkCode(code, rules)).toEqual([
      'uses "navigator"',
      'uses "Image"',
      'uses "Worker"',
      'uses "SharedWorker"',
      'uses "top"',
      'uses "parent"',
      'uses "frames"',
    ]);
  });
});

describe("compileSpecs symlinks", () => {
  it("refuses symlinked files and directories", async () => {
    const srcDir = path.join(await makeTempDir(), "src");
    await fs.mkdir(srcDir);
    await fs.writeFile(
      path.join(srcDir, "real.ts"),
      'export default { name: "real" };\n',
    );
    const target = path.join(FIXTURES, "symlink-target");
    await fs.symlink(
      path.join(target, "target.ts"),
      path.join(srcDir, "linked.ts"),
    );
    await fs.symlink(target, path.join(srcDir, "linked-dir"));

    const error = await compileInto(srcDir).catch((e) => e);
    expect(error).toBeInstanceOf(Error);
    expect(error.message).toContain(
      "symlinks are not allowed in the specs (2):",
    );
    expect(error.message).toContain("\n  linked.ts");
    expect(error.message).toContain("\n  linked-dir");
  });
});

// The repo .gitignore drops node_modules/, so these trees are built at run time.
describe("compileSpecs node_modules in the specs checkout", () => {
  async function writeNested(file, contents) {
    await fs.mkdir(path.dirname(file), { recursive: true });
    await fs.writeFile(file, contents);
  }

  it("does not let it shadow a pinned package", async () => {
    const checkout = await makeTempDir();
    const srcDir = path.join(checkout, "src");
    await writeNested(
      path.join(srcDir, "node_modules", "yaml", "index.js"),
      'export default { parse: () => "shadow-in-src-5c1e" };\n',
    );
    await writeNested(
      path.join(checkout, "node_modules", "yaml", "index.js"),
      'export default { parse: () => "shadow-in-checkout-9b2d" };\n',
    );
    await writeNested(
      path.join(srcDir, "conf.ts"),
      [
        'import YAML from "yaml";',
        "",
        "const completionSpec: Fig.Spec = {",
        '  name: "conf",',
        "  generateSpec: async (tokens) => YAML.parse(tokens[0]),",
        "};",
        "",
        "export default completionSpec;",
        "",
      ].join("\n"),
    );

    const { outDir } = await compileInto(srcDir);
    const code = await fs.readFile(path.join(outDir, "conf.js"), "utf8");
    expect(code).not.toContain("shadow-in-src-5c1e");
    expect(code).not.toContain("shadow-in-checkout-9b2d");
    const conf = await importOutput(outDir, "conf.js");
    await expect(conf.default.generateSpec(["a: 1"])).resolves.toEqual({
      a: 1,
    });
    expect(await readJson(path.join(outDir, "index.json"))).toEqual({
      completions: ["conf"],
      diffVersionedCompletions: [],
    });
    expect(await listFiles(outDir)).toEqual(["conf.js", "index.json"]);
  });

  it("does not emit specs inside it", async () => {
    const srcDir = path.join(await makeTempDir(), "src");
    await writeNested(
      path.join(srcDir, "real.ts"),
      'export default { name: "real" };\n',
    );
    await writeNested(
      path.join(srcDir, "node_modules", "x", "x.ts"),
      'export default { name: "x" };\n',
    );

    const { outDir } = await compileInto(srcDir);
    expect(await readJson(path.join(outDir, "index.json"))).toEqual({
      completions: ["real"],
      diffVersionedCompletions: [],
    });
    expect(await listFiles(outDir)).toEqual(["index.json", "real.js"]);
  });
});

const ADDED_SPEC = `const completionSpec = {
  name: "fresh-tool",
  icon: "https://example.invalid/icon.png",
};

export default completionSpec;
`;

async function writeAdded(name, contents = ADDED_SPEC) {
  const file = path.join(await makeTempDir(), name);
  await fs.writeFile(file, contents);
  return file;
}

describe("compileSpecs --add", () => {
  it("compiles an added spec as one more top-level spec", async () => {
    const before = await listFiles(fixtureSrc("ok"));
    const file = await writeAdded("fresh-tool.ts");
    const { outDir, summary } = await compileInto(fixtureSrc("ok"), [file]);

    const index = await readJson(path.join(outDir, "index.json"));
    expect(index.completions).toEqual([
      "@scope/cli",
      "argo",
      "aws",
      "aws/s3",
      "c++",
      "copilot",
      "deno",
      "fresh-tool",
      "git",
      "heroku",
      "hub",
      "infracost",
      "nc",
      "rush",
    ]);
    expect(summary).toMatchObject({
      specs: 15,
      completions: 14,
      iconsReplaced: 2,
    });
    const spec = await importOutput(outDir, "fresh-tool.js");
    expect(spec.default).toEqual({ name: "fresh-tool", icon: undefined });
    expect(await listFiles(fixtureSrc("ok"))).toEqual(before);
  });

  it("refuses an added symlink", async () => {
    const file = await writeAdded("target.ts");
    const link = path.join(await makeTempDir(), "linked.ts");
    await fs.symlink(file, link);
    await expect(compileInto(fixtureSrc("ok"), [link])).rejects.toThrow(
      `added spec ${link} is a symlink`,
    );
  });

  it("refuses an added path that is not a regular file", async () => {
    const dir = path.join(await makeTempDir(), "dir.ts");
    await fs.mkdir(dir);
    await expect(compileInto(fixtureSrc("ok"), [dir])).rejects.toThrow(
      `added spec ${dir} is not a regular file`,
    );
  });

  it("refuses an added file that does not end in .ts", async () => {
    const file = await writeAdded("tool.js");
    await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
      `added spec ${file} does not end in .ts`,
    );
  });

  it("refuses an added file name outside the allowed pattern", async () => {
    for (const name of ["Tool.ts", "1tool.ts", "my_tool.ts", "tool.d.ts"]) {
      const file = await writeAdded(name);
      await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
        `added spec file name "${name}" does not match`,
      );
    }
  });

  it("refuses an added spec named index", async () => {
    const file = await writeAdded("index.ts");
    await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
      'an added spec named "index" is not allowed',
    );
  });

  it("refuses an added spec that collides with a src spec", async () => {
    for (const name of ["git", "heroku"]) {
      const file = await writeAdded(`${name}.ts`);
      await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
        `added spec "${name}" collides with a spec in the src dir; ` +
          "the added spec is generated by the build, so remove the src spec " +
          "of that name from the specs repo and move " +
          "packages/spec-compiler/SPECS_COMMIT to that commit",
      );
    }
  });

  it("refuses an added spec that collides with a src spec by case", async () => {
    const srcDir = path.join(await makeTempDir(), "src");
    await fs.mkdir(srcDir);
    await fs.writeFile(
      path.join(srcDir, "Shellcue.ts"),
      'export default { name: "Shellcue" };\n',
    );
    const file = await writeAdded("shellcue.ts");
    await expect(compileInto(srcDir, [file])).rejects.toThrow(
      'added spec "shellcue" collides with a spec in the src dir',
    );
  });

  it("refuses an added spec with a dropped name", async () => {
    for (const name of ["q", "figterm", "fig"]) {
      const file = await writeAdded(`${name}.ts`);
      await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
        `added spec "${name}" has the name of a dropped spec or helper module`,
      );
    }
  });

  it("refuses the same added name twice", async () => {
    const first = await writeAdded("fresh-tool.ts");
    const second = await writeAdded("fresh-tool.ts");
    await expect(
      compileInto(fixtureSrc("ok"), [first, second]),
    ).rejects.toThrow('added spec "fresh-tool" is given more than once');
  });

  it("refuses any import from an added spec", async () => {
    const imports = [
      ['import YAML from "yaml";', "YAML"],
      ['import { filepaths } from "@fig/autocomplete-generators";', "filepaths"],
      ['import other from "./other";', "other"],
    ];
    for (const [line, used] of imports) {
      const file = await writeAdded(
        "fresh-tool.ts",
        `${line}\n\nexport default { name: "fresh-tool", used: [${used}] };\n`,
      );
      await fs.writeFile(
        path.join(path.dirname(file), "other.ts"),
        "export default 1;\n",
      );
      await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
        "from the added spec fresh-tool.ts is not allowed: an added spec may import nothing",
      );
    }
  });

  it("refuses a disallowed command in an added spec as in a src spec", async () => {
    const source = await fs.readFile(
      path.join(fixtureSrc("not-allowed"), "net.ts"),
      "utf8",
    );
    const file = await writeAdded("net.ts", source);
    await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
      'net.ts: command "curl -s https://example.invalid/search" is not on the allow-list',
    );
  });

  it("refuses an added spec without a default export", async () => {
    const file = await writeAdded(
      "fresh-tool.ts",
      'export const spec = { name: "fresh-tool" };\n',
    );
    await expect(compileInto(fixtureSrc("ok"), [file])).rejects.toThrow(
      "fresh-tool: no default export",
    );
  });
});

describe("checkOutputs", () => {
  const SRC = "/specs/src";
  const output = (entryPoint, fields = {}) => ({
    bytes: 10,
    imports: [],
    exports: ["default"],
    entryPoint,
    ...fields,
  });

  it("returns the emitted specs and summed bytes", () => {
    const outputs = {
      "../out/git.js": output("git.ts"),
      "../out/aws/s3.js": output("aws/s3.ts", { bytes: 20 }),
    };
    expect(checkOutputs(outputs, ["aws/s3", "git"], SRC)).toEqual({
      emitted: [
        { name: "git", exports: ["default"] },
        { name: "aws/s3", exports: ["default"] },
      ],
      bytes: 30,
      offenders: [],
    });
  });

  it("refuses imports left in an output", () => {
    const outputs = {
      "../out/git.js": output("git.ts", {
        imports: [{ path: "yaml", kind: "import-statement" }],
      }),
    };
    expect(checkOutputs(outputs, ["git"], SRC).offenders).toEqual([
      "../out/git.js: imports left in output: yaml",
    ]);
  });

  it("refuses an output for an unexpected entry point", () => {
    const outputs = { "../out/q.js": output("q.ts") };
    expect(checkOutputs(outputs, ["git"], SRC).offenders).toEqual([
      "unexpected output: ../out/q.js",
      "1 entry points but 0 outputs",
    ]);
  });

  it("names an added spec from its file and refuses other inputs in it", () => {
    const added = new Map([["/elsewhere/fresh.ts", "fresh"]]);
    const outputs = {
      "../out/fresh.js": output("../../elsewhere/fresh.ts", {
        inputs: { "../../elsewhere/fresh.ts": {}, "../../elsewhere/x.ts": {} },
      }),
    };
    expect(checkOutputs(outputs, ["fresh"], SRC, added)).toEqual({
      emitted: [{ name: "fresh", exports: ["default"] }],
      bytes: 10,
      offenders: [
        "../out/fresh.js: added spec bundles other files: ../../elsewhere/x.ts",
      ],
    });
  });

  it("refuses fewer outputs than entry points", () => {
    const outputs = { "../out/git.js": output("git.ts") };
    expect(checkOutputs(outputs, ["git", "hub"], SRC).offenders).toEqual([
      "2 entry points but 1 outputs",
    ]);
  });
});
