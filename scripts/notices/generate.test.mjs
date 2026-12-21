import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  MAX_TEXT_BYTES,
  NoticesError,
  VENDORED,
  cargoPackages,
  evaluateLicense,
  generateNotices,
  main,
  parseSpdx,
  pnpmPackages,
} from "./generate.mjs";

const REGISTRY = "registry+https://github.com/rust-lang/crates.io-index";

function tempDir(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "notices-test-"));
  fs.chmodSync(dir, 0o700);
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return fs.realpathSync(dir);
}

function writeFile(file, text) {
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o755 });
  fs.writeFileSync(file, text, { mode: 0o644 });
  fs.chmodSync(file, 0o644);
}

function crate(root, name, version, { license = "MIT", files = { LICENSE: `Copyright ${name} authors\n` } } = {}) {
  const dir = path.join(root, "registry", `${name}-${version}`);
  fs.mkdirSync(dir, { recursive: true, mode: 0o755 });
  for (const [file, text] of Object.entries(files)) writeFile(path.join(dir, file), text);
  return {
    id: `${REGISTRY}#${name}@${version}`,
    name,
    version,
    license,
    license_file: null,
    manifest_path: path.join(dir, "Cargo.toml"),
    source: REGISTRY,
    authors: [`${name} author`],
    repository: `https://example.invalid/${name}`,
  };
}

function member(root, name) {
  const dir = path.join(root, "ws", name);
  return {
    id: `path+file://${dir}#${name}@0.1.0`,
    name,
    version: "0.1.0",
    license: "MIT OR Apache-2.0",
    license_file: null,
    manifest_path: path.join(dir, "Cargo.toml"),
    source: null,
    authors: [],
    repository: null,
  };
}

const dep = (pkg, ...kinds) => ({
  name: pkg.name,
  pkg: pkg.id,
  dep_kinds: kinds.map((kind) => ({ kind, target: null })),
});

function npmPackage(root, name, version, files = { LICENSE: `Copyright ${name} authors\n` }) {
  const dir = path.join(root, "node_modules", ".pnpm", `${name}@${version}`, "node_modules", name);
  fs.mkdirSync(dir, { recursive: true, mode: 0o755 });
  for (const [file, text] of Object.entries(files)) writeFile(path.join(dir, file), text);
  return dir;
}

// app -> serde (normal) -> both (normal); app -> both (build); app -> cc (build);
// app -> pretty (dev) -> transdev (normal); app -> mixed (build and normal); app -> vend (member).
function fixture(t, { serdeLicense = "MIT", serdeFiles } = {}) {
  const root = tempDir(t);
  writeFile(path.join(root, "LICENSE.MIT"), "MIT License\n\nCopyright (c) 2024 Amazon.com, Inc. or its affiliates.\n");
  writeFile(path.join(root, "LICENSE.APACHE"), "Apache License\nVersion 2.0, January 2004\n");
  const app = member(root, "app");
  const vend = member(root, "vend");
  const unused = member(root, "unused");
  const serde = crate(root, "serde", "1.0.0", { license: serdeLicense, ...(serdeFiles ? { files: serdeFiles } : {}) });
  const both = crate(root, "both", "2.0.0", { license: "MIT OR Apache-2.0" });
  const cc = crate(root, "cc", "1.2.0");
  const pretty = crate(root, "pretty", "0.3.0");
  const transdev = crate(root, "transdev", "0.1.0");
  const mixed = crate(root, "mixed", "0.5.0");
  const packages = [app, vend, unused, serde, both, cc, pretty, transdev, mixed];
  const edges = {
    app: [dep(serde, null), dep(both, "build"), dep(cc, "build"), dep(pretty, "dev"), dep(mixed, "build", null), dep(vend, null)],
    serde: [dep(both, null)],
    pretty: [dep(transdev, null)],
  };
  const cargoMetadata = {
    packages,
    workspace_members: [app.id, vend.id, unused.id],
    resolve: {
      nodes: packages.map((pkg) => ({ id: pkg.id, dependencies: [], deps: edges[pkg.name] ?? [] })),
      root: null,
    },
  };
  const leftPad = npmPackage(root, "left-pad", "1.3.0");
  const yaml = npmPackage(root, "yaml", "2.9.1");
  const semver = npmPackage(root, "semver", "7.8.6");
  const pnpmLicenses = {
    MIT: [
      { name: "left-pad", versions: ["1.3.0"], paths: [leftPad], license: "MIT", author: "Pad Author", homepage: "https://example.invalid/left-pad" },
      { name: "yaml", versions: ["2.9.1"], paths: [yaml], license: "ISC" },
      { name: "semver", versions: ["7.8.6"], paths: [semver], license: "ISC" },
      { name: "@shellcue/shared", versions: ["0.1.0"], paths: [path.join(root, "packages", "shared")], license: "MIT OR Apache-2.0" },
    ],
  };
  return { root, cargoMetadata, pnpmLicenses, crates: { serde, both, cc, pretty, transdev, mixed } };
}

const run = (fx, options = {}) =>
  generateNotices({
    cargoMetadata: fx.cargoMetadata,
    pnpmLicenses: fx.pnpmLicenses,
    fallbacks: {},
    repoRoot: fx.root,
    vendored: [],
    roots: ["app"],
    ...options,
  });

test("dev-only and build-only crates are left out, crates reachable through a normal edge are kept", (t) => {
  const fx = fixture(t);
  const { records, reachableMemberNames } = cargoPackages(fx.cargoMetadata, ["app"]);
  assert.deepEqual(records.map((r) => r.name).sort(), ["both", "mixed", "serde"]);
  assert.deepEqual([...reachableMemberNames].sort(), ["app", "vend"]);
  const text = run(fx);
  assert.match(text, /serde 1\.0\.0 \(Rust crates\)/);
  assert.doesNotMatch(text, /\bcc 1\.2\.0/);
  assert.doesNotMatch(text, /pretty|transdev/);
});

test("a shipped crate missing from the workspace fails", (t) => {
  const fx = fixture(t);
  assert.match(cargoPackages(fx.cargoMetadata, ["app", "nope"]).errors.join("\n"), /shipped crate nope/);
});

test("a path dependency outside the workspace fails", (t) => {
  const fx = fixture(t);
  const stray = { ...member(fx.root, "stray"), id: "path+file:///elsewhere#stray@0.1.0" };
  fx.cargoMetadata.packages.push(stray);
  fx.cargoMetadata.resolve.nodes.push({ id: stray.id, dependencies: [], deps: [] });
  fx.cargoMetadata.resolve.nodes.find((n) => n.id.endsWith("#serde@1.0.0")).deps.push(dep(stray, null));
  assert.throws(() => run(fx), /stray@0\.1\.0 is a path dependency outside the workspace/);
});

test("vendored entries are listed when their crate ships and fail when their file is missing", (t) => {
  const fx = fixture(t);
  writeFile(path.join(fx.root, "ws", "vend", "LICENSE"), "Copyright vendored upstream\n");
  writeFile(path.join(fx.root, "npmvend", "LICENSE"), "Copyright npm vendored upstream\n");
  const entry = (over) => ({ ecosystem: "cargo", version: "in-tree copy", upstream: "https://example.invalid/up", license: "MIT", ...over });
  const vendored = [
    entry({ name: "vend-up", includedWith: "vend", files: ["ws/vend/LICENSE"] }),
    entry({ name: "unused-up", includedWith: "unused", files: ["ws/vend/LICENSE"] }),
    entry({ ecosystem: "npm", name: "npm-up", includedWith: null, files: ["npmvend/LICENSE"] }),
  ];
  const text = run(fx, { vendored });
  assert.match(text, /vend-up in-tree copy \(Rust crates\)\nLicence: MIT\nSource: in the ShellCue source tree, from https:\/\/example\.invalid\/up/);
  assert.match(text, /Copyright vendored upstream/);
  assert.match(text, /npm-up in-tree copy \(npm packages\)/);
  assert.doesNotMatch(text, /unused-up/);

  assert.throws(
    () => run(fx, { vendored: [...vendored, entry({ name: "gone", includedWith: "unused", files: ["ws/unused/LICENSE"] })] }),
    /vendored gone: licence file ws\/unused\/LICENSE does not exist/,
  );
  assert.throws(
    () => run(fx, { vendored: [entry({ name: "stale", includedWith: "renamed", files: ["ws/vend/LICENSE"] })] }),
    /vendored stale: renamed is not a workspace member/,
  );
  assert.throws(
    () => run(fx, { vendored: [entry({ name: "escape", includedWith: "vend", files: ["../LICENSE"] })] }),
    /vendored escape: licence file \.\.\/LICENSE is outside its directory/,
  );
});

test("the shipped vendored table is well formed", () => {
  for (const entry of VENDORED) {
    assert.ok(["cargo", "npm"].includes(entry.ecosystem), entry.name);
    assert.ok(entry.files.length > 0, entry.name);
    assert.equal(entry.ecosystem === "npm", entry.includedWith === null, entry.name);
    assert.ok(evaluateLicense(entry.license).allowed, entry.name);
    for (const file of entry.files) {
      const text = fs.readFileSync(path.join(import.meta.dirname, "..", "..", file), "utf8");
      assert.notEqual(text.trim(), "", file);
    }
  }
});

test("SPDX expressions parse", () => {
  const lic = (id, exception = null) => ({ type: "license", id, exception });
  assert.deepEqual(parseSpdx("MIT OR Apache-2.0"), { type: "or", items: [lic("MIT"), lic("Apache-2.0")] });
  assert.deepEqual(parseSpdx("MIT/Apache-2.0"), { type: "or", items: [lic("MIT"), lic("Apache-2.0")] });
  assert.deepEqual(parseSpdx("(MIT OR Apache-2.0) AND Unicode-3.0"), {
    type: "and",
    items: [{ type: "or", items: [lic("MIT"), lic("Apache-2.0")] }, lic("Unicode-3.0")],
  });
  assert.deepEqual(parseSpdx("Apache-2.0 WITH LLVM-exception"), lic("Apache-2.0", "LLVM-exception"));
  for (const bad of ["", "MIT OR", "(MIT", "MIT)", "MIT Apache-2.0", "OR MIT", "(MIT) WITH LLVM-exception"]) {
    assert.throws(() => parseSpdx(bad), Error, bad);
  }
});

test("licence expressions are checked against the allow-list", () => {
  for (const ok of [
    "MIT OR Apache-2.0",
    "MIT/Apache-2.0",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "Apache-2.0 WITH LLVM-exception",
    "Unlicense OR MIT",
    "MIT OR GPL-3.0-only",
  ]) {
    assert.equal(evaluateLicense(ok).allowed, true, ok);
  }
  for (const bad of ["GPL-3.0-only", "MIT AND GPL-3.0-only", "MIT WITH LLVM-exception", "Unlicense"]) {
    assert.equal(evaluateLicense(bad).allowed, false, bad);
  }
  assert.deepEqual(evaluateLicense("MIT AND (GPL-3.0-only OR LGPL-2.1-only)").disallowed, ["GPL-3.0-only", "LGPL-2.1-only"]);
  assert.equal(evaluateLicense("CC0-1.0").needsText, false);
  assert.equal(evaluateLicense("MIT OR CC0-1.0").needsText, false);
  assert.equal(evaluateLicense("Unlicense OR MIT").needsText, true);
  assert.equal(evaluateLicense("MIT AND CC0-1.0").needsText, true);
});

test("a disallowed licence fails and names the package", (t) => {
  const fx = fixture(t, { serdeLicense: "GPL-3.0-only" });
  assert.throws(() => run(fx), (err) => {
    assert.ok(err instanceof NoticesError);
    assert.match(err.message, /cargo serde@1\.0\.0: licence "GPL-3\.0-only" is not allowed/);
    return true;
  });
});

test("a crate without a licence or with only a licence file fails", (t) => {
  const fx = fixture(t, { serdeLicense: null });
  assert.throws(() => run(fx), /serde@1\.0\.0: declares no licence and no licence file/);
  fx.crates.serde.license_file = "LICENSE";
  assert.throws(() => run(fx), /serde@1\.0\.0: declares only a licence file \(LICENSE\)/);
});

test("a missing licence text fails unless fallbacks.json names the package", (t) => {
  const fx = fixture(t, { serdeFiles: { "README.md": "no licence here\n" } });
  assert.throws(() => run(fx), /cargo serde@1\.0\.0: no licence text file found/);
  assert.throws(() => run(fx, { fallbacks: { "serde@9.9.9": "other version" } }), /serde@1\.0\.0: no licence text/);
  const text = run(fx, { fallbacks: { "serde@1.0.0": "checked upstream by the owner" } });
  assert.match(text, /No licence text file was found in this package\.\nNote: checked upstream by the owner/);
  assert.throws(() => run(fx, { fallbacks: { "serde@1.0.0": "" } }), /fallbacks\.json/);
  assert.throws(() => run(fx, { fallbacks: [] }), /fallbacks\.json/);
});

test("a public-domain-like licence needs no text", (t) => {
  const fx = fixture(t, { serdeLicense: "CC0-1.0", serdeFiles: {} });
  assert.match(run(fx), /serde 1\.0\.0[^\n]*\nLicence: CC0-1\.0[\s\S]*?its licence does not require one/);
});

test("a symlinked licence file is not followed", (t) => {
  const fx = fixture(t, { serdeFiles: {} });
  const secret = path.join(fx.root, "secret.txt");
  writeFile(secret, "TOP SECRET CONTENT\n");
  const dir = path.dirname(fx.crates.serde.manifest_path);
  fs.symlinkSync(secret, path.join(dir, "LICENSE"));
  assert.throws(() => run(fx), (err) => {
    assert.match(err.message, /serde@1\.0\.0: no licence text file found/);
    assert.doesNotMatch(err.message, /TOP SECRET/);
    return true;
  });
  writeFile(path.join(dir, "LICENSE-MIT"), "Copyright serde for real\n");
  const text = run(fx);
  assert.match(text, /Copyright serde for real/);
  assert.doesNotMatch(text, /TOP SECRET/);
  fx.crates.serde.license_file = "LICENSE";
  assert.throws(() => run(fx), /serde@1\.0\.0: license_file LICENSE is not a regular file/);
});

test("a licence file outside the package directory is refused", (t) => {
  const fx = fixture(t);
  writeFile(path.join(fx.root, "registry", "outside", "LICENSE"), "outside text\n");
  fx.crates.serde.license_file = "../outside/LICENSE";
  assert.throws(() => run(fx), /serde@1\.0\.0: license_file \.\.\/outside\/LICENSE is outside its directory/);
  fx.crates.serde.license_file = path.join(fx.root, "registry", "outside", "LICENSE");
  assert.throws(() => run(fx), /serde@1\.0\.0: license_file .* is outside its directory/);
  const dir = path.dirname(fx.crates.serde.manifest_path);
  fs.symlinkSync(path.join(fx.root, "registry", "outside"), path.join(dir, "sub"));
  fx.crates.serde.license_file = "sub/LICENSE";
  assert.throws(() => run(fx), /serde@1\.0\.0: license_file sub\/LICENSE is outside its directory/);
});

test("a license_file inside the package is included once", (t) => {
  const fx = fixture(t, { serdeFiles: { LICENSE: "top\n", "docs/TERMS.txt": "terms of serde\n" } });
  fx.crates.serde.license_file = "docs/TERMS.txt";
  const text = run(fx);
  assert.match(text, /--- docs\/TERMS\.txt ---\nterms of serde\n--- end of docs\/TERMS\.txt ---/);
  fx.crates.serde.license_file = "LICENSE";
  assert.equal(run(fx).match(/--- LICENSE ---\ntop\n/g).length, 1);
});

test("an oversized licence file fails", (t) => {
  const fx = fixture(t, { serdeFiles: { LICENSE: "x".repeat(MAX_TEXT_BYTES + 1) } });
  assert.throws(() => run(fx), /serde@1\.0\.0: LICENSE: larger than/);
});

test("control characters in texts and fields are replaced", (t) => {
  const fx = fixture(t, { serdeFiles: { LICENSE: "Copyright \u001b[31mred\u001b[0m\r\nline\u202Etwo\r\n" } });
  fx.crates.serde.authors = ["evil\u001b]0;title\u0007\nAuthor"];
  const text = run(fx);
  assert.match(text, /Copyright \uFFFD\[31mred\uFFFD\[0m\nline\uFFFDtwo\n/);
  assert.match(text, /Authors: evil\uFFFD\]0;title\uFFFD\uFFFDAuthor/);
  assert.doesNotMatch(text, /[\u0000-\u0008\u000B-\u001F\u007F-\u009F\u202E]/);
});

test("identical texts are printed once, texts that differ in any byte are kept", (t) => {
  const fx = fixture(t);
  const mit = "MIT text, same in both\n";
  writeFile(path.join(path.dirname(fx.crates.serde.manifest_path), "LICENSE"), mit);
  writeFile(path.join(path.dirname(fx.crates.both.manifest_path), "LICENSE"), mit);
  writeFile(path.join(path.dirname(fx.crates.mixed.manifest_path), "LICENSE"), "MIT text, same in both \n");
  const text = run(fx);
  assert.equal(text.split(mit).length - 1, 1);
  assert.match(text, /--- LICENSE: byte for byte the same text as both 2\.0\.0, LICENSE, printed above ---/);
  assert.match(text, /MIT text, same in both \n/);
});

test("output is the same across runs and input orders and holds no absolute paths", (t) => {
  const fx = fixture(t);
  const other = npmPackage(fx.root, "abc", "2.0.0");
  fx.pnpmLicenses.ISC = [{ name: "abc", versions: ["2.0.0"], paths: [other], license: "ISC" }];
  const first = run(fx);
  assert.equal(run(fx), first);
  const shuffled = {
    cargoMetadata: {
      ...fx.cargoMetadata,
      packages: [...fx.cargoMetadata.packages].reverse(),
      workspace_members: [...fx.cargoMetadata.workspace_members].reverse(),
      resolve: {
        ...fx.cargoMetadata.resolve,
        nodes: fx.cargoMetadata.resolve.nodes.map((n) => ({ ...n, deps: [...n.deps].reverse() })).reverse(),
      },
    },
    pnpmLicenses: Object.fromEntries(Object.entries(fx.pnpmLicenses).reverse().map(([k, v]) => [k, [...v].reverse()])),
  };
  assert.equal(run(fx, shuffled), first);
  assert.ok(!first.includes(fx.root));
  assert.ok(!first.includes(os.tmpdir()));
  assert.ok(!first.includes("\r"));
  assert.ok(first.indexOf("both 2.0.0 (Rust") < first.indexOf("serde 1.0.0 (Rust"));
  assert.ok(first.indexOf("serde 1.0.0 (Rust") < first.indexOf("abc 2.0.0 (npm"));
  assert.ok(first.indexOf("abc 2.0.0 (npm") < first.indexOf("left-pad 1.3.0 (npm"));
});

test("pnpm listings with plural and singular fields give the same packages", (t) => {
  const root = tempDir(t);
  const a = npmPackage(root, "a", "1.0.0");
  const b = npmPackage(root, "b", "2.0.0");
  const plural = pnpmPackages({ MIT: [{ name: "a", versions: ["1.0.0"], paths: [a], license: "MIT" }], ISC: [{ name: "b", versions: ["2.0.0"], paths: [b], license: "ISC", author: { name: "B" } }] });
  const singular = pnpmPackages({ MIT: [{ name: "a", version: "1.0.0", path: a, license: "MIT" }], ISC: [{ name: "b", version: "2.0.0", path: b, license: "ISC", author: { name: "B" } }] });
  assert.deepEqual(singular, plural);
  assert.deepEqual(plural.map((p) => `${p.name}@${p.version} ${p.license}`), ["a@1.0.0 MIT", "b@2.0.0 ISC"]);
  assert.deepEqual(pnpmPackages({ MIT: [{ name: "c", versions: ["1", "2"], paths: [a, b] }] }).map((p) => `${p.version} ${p.license}`), ["1 MIT", "2 MIT"]);
});

test("an own package name is skipped only inside the repository and outside node_modules", (t) => {
  const fx = fixture(t);
  const inRepo = path.join(fx.root, "packages", "shared");
  fs.mkdirSync(inRepo, { recursive: true, mode: 0o755 });
  const inNodeModules = npmPackage(fx.root, "@shellcue/shared", "9.0.0");
  const outside = path.join(tempDir(t), "shared");
  fs.mkdirSync(outside, { mode: 0o755 });
  const listing = {
    MIT: [{ name: "@shellcue/shared", versions: ["0.1.0", "9.0.0", "8.0.0"], paths: [inRepo, inNodeModules, outside] }],
  };
  assert.deepEqual(pnpmPackages(listing, fx.root).map((p) => `${p.name}@${p.version}`), ["@shellcue/shared@9.0.0", "@shellcue/shared@8.0.0"]);
  assert.deepEqual(pnpmPackages({ MIT: [{ name: "root", versions: ["0.0.0"], paths: [fx.root] }] }, fx.root), []);
  assert.equal(pnpmPackages({ MIT: [{ name: "left-pad", versions: ["1.3.0"], paths: [inRepo] }] }, fx.root).length, 1);

  fx.pnpmLicenses.MIT.push({ name: "@shellcue/shared", versions: ["9.0.0"], paths: [inNodeModules], license: "MIT" });
  assert.match(run(fx), /@shellcue\/shared 9\.0\.0 \(npm packages\)/);
});

test("a listing without yaml or semver fails", (t) => {
  for (const name of ["yaml", "semver"]) {
    const fx = fixture(t);
    fx.pnpmLicenses.MIT = fx.pnpmLicenses.MIT.filter((item) => item.name !== name);
    assert.throws(() => run(fx), new RegExp(`pnpm licence listing: ${name} is missing`));
  }
});

test("only a non-blank LICENSE, LICENCE, COPYING or UNLICENSE file is a licence text", (t) => {
  for (const serdeFiles of [
    { NOTICE: "Copyright serde notice\n" },
    { COPYRIGHT: "Copyright serde\n" },
    { "license.js": "module.exports = 'MIT';\n" },
    { "licenses.json": "[]\n" },
    { LICENSE: " \n\t\n" },
    { LICENSE: "" },
  ]) {
    const fx = fixture(t, { serdeFiles });
    assert.throws(() => run(fx), /cargo serde@1\.0\.0: no licence text file found/, JSON.stringify(serdeFiles));
  }
});

test("notice files are printed beside the licence text, source files and blank files never", (t) => {
  const fx = fixture(t, {
    serdeFiles: { "LICENSE-MIT": "MIT text of serde\n", NOTICE: "Notice of serde\n", "license.js": "code of serde\n", COPYING: "\n" },
  });
  const text = run(fx);
  assert.match(text, /--- LICENSE-MIT ---\nMIT text of serde\n--- end of LICENSE-MIT ---/);
  assert.match(text, /--- NOTICE ---\nNotice of serde\n--- end of NOTICE ---/);
  assert.doesNotMatch(text, /code of serde|license\.js|--- COPYING/);
});

test("a blank vendored licence file fails", (t) => {
  const fx = fixture(t);
  writeFile(path.join(fx.root, "ws", "vend", "LICENSE"), " \n");
  const vendored = [
    { ecosystem: "cargo", name: "vend-up", version: "in-tree copy", includedWith: "vend", upstream: "https://example.invalid/up", license: "MIT", files: ["ws/vend/LICENSE"] },
  ];
  assert.throws(() => run(fx, { vendored }), /vendored vend-up: licence file ws\/vend\/LICENSE is blank/);
});

test("untrusted names in shape and path errors are cleaned", (t) => {
  assert.throws(() => pnpmPackages({ "MIT\u001b]0;x\u0007": "nope" }), (err) => {
    assert.match(err.message, /"MIT\uFFFD\]0;x\uFFFD" is not an array/);
    assert.doesNotMatch(err.message, /[\u0000-\u001F]/);
    return true;
  });
  const fx = fixture(t);
  const stray = { ...member(fx.root, "stray\u001b[2J"), id: "path+file:///elsewhere#stray@0.1.0" };
  fx.cargoMetadata.packages.push(stray);
  fx.cargoMetadata.resolve.nodes.push({ id: stray.id, dependencies: [], deps: [] });
  fx.cargoMetadata.resolve.nodes.find((n) => n.id.endsWith("#serde@1.0.0")).deps.push(dep(stray, null));
  const errors = cargoPackages(fx.cargoMetadata, ["app"]).errors.join("\n");
  assert.match(errors, /stray\uFFFD\[2J@0\.1\.0 is a path dependency/);
  assert.doesNotMatch(errors, /\u001b/);
});

test("an unexpected pnpm shape fails", () => {
  for (const bad of [
    [],
    null,
    { MIT: { name: "a" } },
    { MIT: [{ versions: ["1.0.0"], paths: ["/x"] }] },
    { MIT: [{ name: "a", paths: ["/x"] }] },
    { MIT: [{ name: "a", versions: ["1.0.0"] }] },
    { MIT: [{ name: "a", versions: ["1.0.0", "2.0.0"], paths: ["/x"] }] },
    { MIT: [{ name: "a", versions: "1.0.0", paths: ["/x"] }] },
    { MIT: [{ name: "a", versions: ["1.0.0"], paths: ["/x"], license: 3 }] },
    { MIT: [{ name: "a", versions: ["1.0.0"], paths: ["/x"], author: 7 }] },
  ]) {
    assert.throws(() => pnpmPackages(bad), /pnpm licence listing.*unexpected shape/, JSON.stringify(bad));
  }
});

test("an unexpected cargo metadata shape fails", (t) => {
  const fx = fixture(t);
  for (const bad of [
    [],
    { ...fx.cargoMetadata, resolve: null },
    { ...fx.cargoMetadata, packages: [{ name: "x" }] },
    { ...fx.cargoMetadata, workspace_members: ["missing"] },
    { ...fx.cargoMetadata, resolve: { nodes: [{ id: "x", deps: [{ pkg: "y" }] }] } },
    { ...fx.cargoMetadata, resolve: { nodes: [{ id: "x", deps: [{ pkg: "y", dep_kinds: [] }] }] } },
  ]) {
    assert.throws(() => cargoPackages(bad, ["app"]), /cargo metadata: unexpected shape/);
  }
});

test("the command line writes the file atomically and writes nothing on failure", (t) => {
  const fx = fixture(t);
  const cargoFile = path.join(fx.root, "cargo.json");
  const pnpmFile = path.join(fx.root, "pnpm.json");
  const fallbacksFile = path.join(fx.root, "fallbacks.json");
  const outDir = path.join(fx.root, "out");
  const out = path.join(outDir, "THIRD-PARTY-NOTICES.txt");
  fs.mkdirSync(outDir, { mode: 0o755 });
  writeFile(cargoFile, JSON.stringify(fx.cargoMetadata));
  writeFile(pnpmFile, JSON.stringify(fx.pnpmLicenses));
  writeFile(fallbacksFile, "{}");
  const args = ["--cargo-metadata", cargoFile, "--pnpm-licenses", pnpmFile, "--out", out];

  // The real VENDORED table needs files the fixture does not have.
  assert.throws(() => main(args, { repoRoot: fx.root, fallbacksFile }), /vendored zbus: licence file crates\/zbus\/LICENSE does not exist/);
  assert.equal(fs.existsSync(out), false);
  assert.throws(() => main(["--cargo-metadata", path.join(fx.root, "nope.json"), "--pnpm-licenses", pnpmFile, "--out", out], { repoRoot: fx.root, fallbacksFile }), /--cargo-metadata: cannot read/);
  writeFile(path.join(fx.root, "broken.json"), "{");
  assert.throws(() => main(["--cargo-metadata", cargoFile, "--pnpm-licenses", path.join(fx.root, "broken.json"), "--out", out], { repoRoot: fx.root, fallbacksFile }), /--pnpm-licenses: .* is not valid JSON/);
  assert.throws(() => main(["--cargo-metadata", cargoFile, "--out", out], { repoRoot: fx.root, fallbacksFile }), /--pnpm-licenses <file> is required/);
  assert.throws(() => main([...args, "extra"], { repoRoot: fx.root, fallbacksFile }));
  assert.equal(fs.existsSync(out), false);
  assert.deepEqual(fs.readdirSync(outDir), []);

  main(args, { repoRoot: fx.root, fallbacksFile, vendored: [], roots: ["app"] });
  assert.deepEqual(fs.readdirSync(outDir), ["THIRD-PARTY-NOTICES.txt"]);
  const written = fs.readFileSync(out, "utf8");
  assert.equal(written, run(fx));
  assert.match(written, /^ShellCue third-party notices\n/);
  assert.match(written, /--- LICENSE\.MIT ---\nMIT License\n\nCopyright \(c\) 2024 Amazon\.com, Inc\. or its affiliates\.\n--- end of LICENSE\.MIT ---/);
  assert.match(written, /--- LICENSE\.APACHE ---/);

  writeFile(path.join(fx.root, "LICENSE.MIT"), "changed\n");
  fs.rmSync(path.join(fx.root, "LICENSE.APACHE"));
  assert.throws(() => main(args, { repoRoot: fx.root, fallbacksFile, vendored: [], roots: ["app"] }), /ShellCue: LICENSE\.APACHE does not exist/);
  assert.equal(fs.readFileSync(out, "utf8"), written);
});

test("the shipped fallbacks file is an empty object", () => {
  const file = path.join(import.meta.dirname, "fallbacks.json");
  assert.deepEqual(JSON.parse(fs.readFileSync(file, "utf8")), {});
});
