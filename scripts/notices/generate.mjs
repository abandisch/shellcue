// Writes THIRD-PARTY-NOTICES.txt: the licence texts of the third-party code in ShellCue's packages.
//
// Run from the repository root, with the inputs made in the build VM by:
//   cargo metadata --format-version 1 --locked --offline --filter-platform <target triple> > cargo-metadata.json
//   pnpm licenses list --json --filter "@shellcue/autocomplete-app..." --filter "@shellcue/spec-compiler" > pnpm-licenses.json
//   node scripts/notices/generate.mjs --cargo-metadata cargo-metadata.json --pnpm-licenses pnpm-licenses.json --out <file>
//
// The pnpm listing has no --prod on purpose: Vite and esbuild bundle whatever is imported, and the
// popup imports workspace packages from devDependencies while the compiled specs inline yaml, semver,
// strip-json-comments and the @fig helpers, all devDependencies of the spec compiler. A --prod listing
// would leave shipped code out; this one lists build tools as well, except those fallbacks.json names
// as not shipped, and the file's header says so.
// Assumed pnpm output (not checked against pnpm 12): an object keyed by licence name whose values are
// arrays of { name, versions | version, paths | path, license, author, homepage }; anything else fails.

import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

// Fixed allow-list: adding an id is the owner's decision.
export const ALLOWED_LICENSES = [
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSL-1.0",
  "CC-PDDC",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MPL-2.0",
  "NCSA",
  "OpenSSL",
  "Unicode-3.0",
  "Zlib",
  "CDLA-Permissive-2.0",
];

// Public-domain-like: no licence text has to travel with the binaries.
export const NO_TEXT_LICENSES = ["0BSD", "CC-PDDC", "CC0-1.0", "Unlicense"];

// The crates whose programs ship (scripts/vm/guest.sh and mac-guest.sh build these).
export const ROOT_CRATES = ["fig_desktop", "fig_input_method", "figterm", "q_cli"];

// ShellCue's own workspace packages, skipped only when they sit in the repository outside any
// node_modules; @shellcue/fuzzysort is third-party code and comes from VENDORED.
export const OWN_NPM_PACKAGES = [
  "root",
  "shellcue-gnome-integration",
  "@shellcue/api-bindings",
  "@shellcue/api-bindings-wrappers",
  "@shellcue/autocomplete-app",
  "@shellcue/autocomplete-parser",
  "@shellcue/fuzzysort",
  "@shellcue/proto",
  "@shellcue/shared",
  "@shellcue/shell-parser",
  "@shellcue/spec-compiler",
  "@shellcue/tsconfig",
  "@shellcue/types",
];

// Third-party code kept in the ShellCue tree. A cargo entry is listed when the crate named in
// includedWith is compiled in; an npm entry is always listed. Every file must exist.
export const VENDORED = [
  {
    ecosystem: "cargo",
    name: "accessibility",
    version: "0.1.6",
    includedWith: "accessibility",
    upstream: "https://github.com/eiz/accessibility",
    license: "MIT OR Apache-2.0",
    files: ["crates/macos-utils/accessibility-master/LICENSE-MIT"],
  },
  {
    ecosystem: "cargo",
    name: "accessibility-sys",
    version: "0.1.3",
    includedWith: "accessibility-sys",
    upstream: "https://github.com/eiz/accessibility",
    license: "MIT OR Apache-2.0",
    files: ["crates/macos-utils/accessibility-master/LICENSE-MIT"],
  },
  {
    ecosystem: "cargo",
    name: "alacritty_terminal",
    version: "in-tree copy",
    includedWith: "alacritty_terminal",
    upstream: "https://github.com/alacritty/alacritty",
    license: "Apache-2.0",
    files: ["crates/alacritty_terminal/LICENSE-APACHE"],
  },
  {
    ecosystem: "cargo",
    name: "termwiz (input parsing in figterm)",
    version: "in-tree copy",
    includedWith: "figterm",
    upstream: "https://github.com/wez/wezterm",
    license: "MIT",
    files: ["crates/figterm/src/input/LICENSE.termwiz"],
  },
  {
    ecosystem: "cargo",
    name: "zbus",
    version: "4.4.0",
    includedWith: "zbus",
    upstream: "https://github.com/dbus2/zbus",
    license: "MIT",
    files: ["crates/zbus/LICENSE"],
  },
  {
    ecosystem: "cargo",
    name: "zbus_names",
    version: "3.0.0",
    includedWith: "zbus_names",
    upstream: "https://github.com/dbus2/zbus",
    license: "MIT",
    files: ["crates/zbus_names/LICENSE"],
  },
  {
    ecosystem: "npm",
    name: "fuzzysort",
    version: "in-tree copy",
    includedWith: null,
    upstream: "https://github.com/farzher/fuzzysort",
    license: "MIT",
    files: ["packages/fuzzysort/LICENSE"],
  },
];

// Inlined into the compiled specs: a listing without them did not cover the spec compiler.
export const REQUIRED_NPM_PACKAGES = ["yaml", "semver"];

export const MAX_TEXT_BYTES = 1024 * 1024;

const REPO_ROOT = path.resolve(import.meta.dirname, "..", "..");
const FALLBACKS_FILE = path.join(import.meta.dirname, "fallbacks.json");
const EXCEPTION_TABLES = ["no-licence-text", "licence-file-only", "not-shipped"];
const EXACT_VERSION = /^[0-9][0-9A-Za-z.+-]*$/;
// Only these count as a package's licence text; notice files are printed too but are not enough.
const LICENSE_NAME = /^(LICEN[CS]E|COPYING|UNLICENSE)/i;
const NOTICE_NAME = /^(NOTICE|COPYRIGHT)/i;
const SOURCE_EXTENSION = /\.(js|mjs|cjs|ts|json|rs|py|sh|toml|yml|yaml)$/i;
const ECOSYSTEM_TITLES = { cargo: "Rust crates", npm: "npm packages" };
const RULE = "=".repeat(78);
// C0 and C1 controls and bidirectional formatting characters.
const UNSAFE_IN_TEXT =
  /[\u0000-\u0008\u000B-\u001F\u007F-\u009F\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/g;
const UNSAFE_IN_FIELD =
  /[\u0000-\u001F\u007F-\u009F\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/g;

export class NoticesError extends Error {
  constructor(offenders) {
    super(
      `refusing to write the notices; ${offenders.length} problem(s):\n  - ${offenders.join("\n  - ")}`,
    );
    this.offenders = offenders;
  }
}

const isObject = (value) =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const isNonEmptyString = (value) => typeof value === "string" && value !== "";

export const cleanField = (value) => String(value).replace(UNSAFE_IN_FIELD, "\uFFFD");

export function cleanText(bytes) {
  const text = new TextDecoder("utf-8")
    .decode(bytes)
    .replace(/\r\n/g, "\n")
    .replace(UNSAFE_IN_TEXT, "\uFFFD");
  return text === "" || text.endsWith("\n") ? text : `${text}\n`;
}

export function parseSpdx(expression) {
  if (typeof expression !== "string") throw new Error("not a string");
  const tokens = expression.replace(/([()/])/g, " $1 ").trim().split(/\s+/).filter(Boolean);
  let pos = 0;
  const peek = () => tokens[pos];
  const isOperator = (token, op) => token === op || token === op.toLowerCase();
  const identifier = () => {
    const token = tokens[pos++];
    if (token === undefined) throw new Error("unexpected end of expression");
    if (
      !/^[A-Za-z0-9][A-Za-z0-9.+:-]*$/.test(token) ||
      ["AND", "OR", "WITH"].includes(token.toUpperCase())
    ) {
      throw new Error(`unexpected "${token}"`);
    }
    return token;
  };
  const primary = () => {
    if (peek() === "(") {
      pos++;
      const inner = orExpression();
      if (tokens[pos++] !== ")") throw new Error('missing ")"');
      return inner;
    }
    const id = identifier();
    if (peek() !== undefined && isOperator(peek(), "WITH")) {
      pos++;
      return { type: "license", id, exception: identifier() };
    }
    return { type: "license", id, exception: null };
  };
  const andExpression = () => {
    const items = [primary()];
    while (peek() !== undefined && isOperator(peek(), "AND")) {
      pos++;
      items.push(primary());
    }
    return items.length === 1 ? items[0] : { type: "and", items };
  };
  const orExpression = () => {
    const items = [andExpression()];
    while (peek() !== undefined && (isOperator(peek(), "OR") || peek() === "/")) {
      pos++;
      items.push(andExpression());
    }
    return items.length === 1 ? items[0] : { type: "or", items };
  };
  const tree = orExpression();
  if (pos !== tokens.length) throw new Error(`unexpected "${tokens[pos]}"`);
  return tree;
}

export function evaluateLicense(expression, allowList = ALLOWED_LICENSES) {
  const allowed = new Set(allowList.map((id) => id.toLowerCase()));
  const noText = new Set(NO_TEXT_LICENSES.map((id) => id.toLowerCase()));
  const walk = (node) => {
    if (node.type === "license") {
      const key = node.exception === null ? node.id : `${node.id} WITH ${node.exception}`;
      const ok = allowed.has(key.toLowerCase());
      return {
        allowed: ok,
        needsText: node.exception !== null || !noText.has(node.id.toLowerCase()),
        disallowed: ok ? [] : [key],
      };
    }
    const parts = node.items.map(walk);
    if (node.type === "and") {
      return {
        allowed: parts.every((part) => part.allowed),
        needsText: parts.some((part) => part.needsText),
        disallowed: parts.flatMap((part) => part.disallowed),
      };
    }
    const usable = parts.filter((part) => part.allowed);
    if (usable.length > 0) {
      return { allowed: true, needsText: usable.every((part) => part.needsText), disallowed: [] };
    }
    return { allowed: false, needsText: true, disallowed: parts.flatMap((part) => part.disallowed) };
  };
  const result = walk(parseSpdx(expression));
  return { ...result, disallowed: [...new Set(result.disallowed)] };
}

function shapeError(where, what) {
  return new Error(`${cleanField(where)}: unexpected shape (${cleanField(what)})`);
}

export function cargoPackages(metadata, roots = ROOT_CRATES) {
  const where = "cargo metadata";
  if (!isObject(metadata)) throw shapeError(where, "not a JSON object");
  if (!Array.isArray(metadata.packages)) throw shapeError(where, "no packages array");
  if (!Array.isArray(metadata.workspace_members)) throw shapeError(where, "no workspace_members array");
  if (!isObject(metadata.resolve) || !Array.isArray(metadata.resolve.nodes)) {
    throw shapeError(where, "no resolve.nodes array; was it made with --no-deps?");
  }
  const byId = new Map();
  for (const pkg of metadata.packages) {
    if (
      !isObject(pkg) ||
      !isNonEmptyString(pkg.id) ||
      !isNonEmptyString(pkg.name) ||
      !isNonEmptyString(pkg.version) ||
      !isNonEmptyString(pkg.manifest_path) ||
      !(pkg.source === null || typeof pkg.source === "string") ||
      !(pkg.license === null || pkg.license === undefined || typeof pkg.license === "string") ||
      !(pkg.license_file === null || pkg.license_file === undefined || typeof pkg.license_file === "string") ||
      !(pkg.authors === undefined || (Array.isArray(pkg.authors) && pkg.authors.every((a) => typeof a === "string")))
    ) {
      throw shapeError(where, `package entry ${JSON.stringify(pkg?.id ?? null)}`);
    }
    byId.set(pkg.id, pkg);
  }
  const members = new Set();
  for (const id of metadata.workspace_members) {
    if (!byId.has(id)) throw shapeError(where, `workspace member ${JSON.stringify(id)} is not in packages`);
    members.add(id);
  }
  const nodes = new Map();
  for (const node of metadata.resolve.nodes) {
    if (!isObject(node) || !isNonEmptyString(node.id) || !Array.isArray(node.deps)) {
      throw shapeError(where, "resolve node");
    }
    for (const dep of node.deps) {
      if (
        !isObject(dep) ||
        !isNonEmptyString(dep.pkg) ||
        !Array.isArray(dep.dep_kinds) ||
        dep.dep_kinds.length === 0 ||
        !dep.dep_kinds.every((k) => isObject(k) && (k.kind === null || typeof k.kind === "string"))
      ) {
        throw shapeError(where, `dependency entry of ${node.id}`);
      }
    }
    nodes.set(node.id, node);
  }

  const errors = [];
  const reachable = new Set();
  for (const name of roots) {
    const ids = [...members].filter((id) => byId.get(id).name === name);
    if (ids.length !== 1) errors.push(`cargo: shipped crate ${name} is not exactly one workspace member`);
    else reachable.add(ids[0]);
  }
  const queue = [...reachable];
  while (queue.length > 0) {
    const id = queue.pop();
    const node = nodes.get(id);
    if (node === undefined) {
      errors.push(`cargo: no resolve node for ${id}`);
      continue;
    }
    for (const dep of node.deps) {
      if (dep.dep_kinds.some((k) => k.kind === null) && !reachable.has(dep.pkg)) {
        reachable.add(dep.pkg);
        queue.push(dep.pkg);
      }
    }
  }

  const records = [];
  const reachableMemberNames = new Set();
  for (const id of reachable) {
    const pkg = byId.get(id);
    if (pkg === undefined) {
      errors.push(`cargo: resolve names ${id}, which is not in packages`);
    } else if (pkg.source !== null) {
      records.push({
        ecosystem: "cargo",
        name: pkg.name,
        version: pkg.version,
        license: pkg.license ?? null,
        licenseFile: pkg.license_file ?? null,
        dir: path.dirname(pkg.manifest_path),
        source: pkg.source,
        repository: typeof pkg.repository === "string" ? pkg.repository : null,
        authors: pkg.authors ?? [],
      });
    } else if (members.has(id)) {
      reachableMemberNames.add(pkg.name);
    } else {
      errors.push(
        `cargo: ${cleanField(pkg.name)}@${cleanField(pkg.version)} is a path dependency outside the workspace; add it to VENDORED or the workspace`,
      );
    }
  }
  const memberNames = new Set([...members].map((id) => byId.get(id).name));
  return { records, memberNames, reachableMemberNames, errors };
}

function pluralField(item, plural, singular, where) {
  if (Object.hasOwn(item, plural)) {
    const values = item[plural];
    if (!Array.isArray(values) || !values.every(isNonEmptyString)) {
      throw shapeError(where, `${plural} is not an array of strings`);
    }
    return values;
  }
  if (Object.hasOwn(item, singular)) {
    if (!isNonEmptyString(item[singular])) throw shapeError(where, `${singular} is not a string`);
    return [item[singular]];
  }
  throw shapeError(where, `neither ${plural} nor ${singular}`);
}

function authorOf(author, where) {
  if (author === undefined || author === null) return [];
  if (typeof author === "string") return author === "" ? [] : [author];
  if (isObject(author) && typeof author.name === "string") return [author.name];
  throw shapeError(where, "author");
}

// Inside the repository and under no node_modules folder, after resolving links.
function isOwnPath(root, dir) {
  let real;
  try {
    real = fs.realpathSync(dir);
  } catch {
    real = path.resolve(dir);
  }
  const rel = path.relative(root, real);
  return (rel === "" || isWithin(root, real)) && !rel.split(path.sep).includes("node_modules");
}

export function pnpmPackages(listing, repoRoot = REPO_ROOT) {
  if (!isObject(listing)) throw shapeError("pnpm licence listing", "not a JSON object keyed by licence");
  const root = fs.realpathSync(repoRoot);
  const own = new Set(OWN_NPM_PACKAGES);
  const byKey = new Map();
  for (const [group, items] of Object.entries(listing)) {
    if (!Array.isArray(items)) throw shapeError("pnpm licence listing", `"${group}" is not an array`);
    items.forEach((item, index) => {
      const where = `pnpm licence listing, "${group}" entry ${index}`;
      if (!isObject(item) || !isNonEmptyString(item.name)) throw shapeError(where, "no name");
      const versions = pluralField(item, "versions", "version", where);
      const paths = pluralField(item, "paths", "path", where);
      if (versions.length === 0 || versions.length !== paths.length) {
        throw shapeError(where, "versions and paths differ in length");
      }
      const license = Object.hasOwn(item, "license") ? item.license : group;
      if (typeof license !== "string") throw shapeError(where, "license is not a string");
      if (!(item.homepage === undefined || item.homepage === null || typeof item.homepage === "string")) {
        throw shapeError(where, "homepage is not a string");
      }
      const authors = authorOf(item.author, where);
      versions.forEach((version, i) => {
        if (own.has(item.name) && isOwnPath(root, paths[i])) return;
        const key = `${item.name}@${version}`;
        const previous = byKey.get(key);
        if (previous !== undefined && compare(previous.dir, paths[i]) <= 0) return;
        byKey.set(key, {
          ecosystem: "npm",
          name: item.name,
          version,
          license: license === "" ? null : license,
          licenseFile: null,
          dir: paths[i],
          source: item.homepage || null,
          repository: null,
          authors,
        });
      });
    });
  }
  return [...byKey.values()];
}

function isWithin(root, file) {
  const rel = path.relative(root, file);
  return rel !== "" && rel !== ".." && !rel.startsWith(`..${path.sep}`) && !path.isAbsolute(rel);
}

// root must already be a real path; only the last component may not be a directory.
function resolveInside(root, relPath) {
  const target = path.resolve(root, relPath);
  let parent;
  try {
    parent = fs.realpathSync(path.dirname(target));
  } catch {
    return { error: `${relPath} does not exist` };
  }
  const file = path.join(parent, path.basename(target));
  if (!isWithin(root, file)) return { error: `${relPath} is outside its directory` };
  let stat;
  try {
    stat = fs.lstatSync(file);
  } catch {
    return { error: `${relPath} does not exist` };
  }
  if (!stat.isFile()) return { error: `${relPath} is not a regular file` };
  return { file, rel: path.relative(root, file).split(path.sep).join("/") };
}

function readCapped(file) {
  const { O_RDONLY, O_NOFOLLOW, O_NONBLOCK } = fs.constants;
  const fd = fs.openSync(file, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
  try {
    const stat = fs.fstatSync(fd);
    if (!stat.isFile()) throw new Error("not a regular file");
    if (stat.size > MAX_TEXT_BYTES) throw new Error(`larger than ${MAX_TEXT_BYTES} bytes`);
    const buffer = Buffer.alloc(stat.size);
    let offset = 0;
    while (offset < buffer.length) {
      const read = fs.readSync(fd, buffer, offset, buffer.length - offset, offset);
      if (read === 0) break;
      offset += read;
    }
    return buffer.subarray(0, offset);
  } finally {
    fs.closeSync(fd);
  }
}

// `licence` marks a text that can satisfy a licence's need for one; blank texts are never kept.
function readPicked(picked, errors) {
  const texts = [];
  const blank = [];
  for (const [file, { abs, licence }] of [...picked].sort((a, b) => compare(a[0], b[0]))) {
    let bytes;
    try {
      bytes = readCapped(abs);
    } catch (err) {
      errors.push(`${file}: ${err.code ?? err.message}`);
      continue;
    }
    if (cleanText(bytes).trim() === "") blank.push(file);
    else texts.push({ file, bytes, licence });
  }
  return { texts, blank };
}

export function findLicenseTexts(dir, licenseFile = null) {
  const errors = [];
  let root;
  try {
    root = fs.realpathSync(dir);
    if (!fs.lstatSync(root).isDirectory()) throw new Error("not a directory");
  } catch (err) {
    return { texts: [], errors: [`package directory cannot be read (${err.code ?? err.message})`] };
  }
  const picked = new Map();
  for (const name of fs.readdirSync(root).sort(compare)) {
    const licence = LICENSE_NAME.test(name);
    if ((!licence && !NOTICE_NAME.test(name)) || SOURCE_EXTENSION.test(name)) continue;
    const abs = path.join(root, name);
    try {
      if (fs.lstatSync(abs).isFile()) picked.set(name, { abs, licence });
    } catch {
      // Gone since readdir: not a text we can ship.
    }
  }
  let declared = null;
  if (licenseFile !== null) {
    const found = resolveInside(root, licenseFile);
    if (found.error) errors.push(`license_file ${found.error}`);
    else {
      picked.set(found.rel, { abs: found.file, licence: true });
      declared = found.rel;
    }
  }
  const { texts, blank } = readPicked(picked, errors);
  return { texts, errors, declaredBlank: declared !== null && blank.includes(declared) };
}

// Every listed file must be a non-blank regular file.
function vendoredTexts(root, files) {
  const errors = [];
  const picked = new Map();
  for (const rel of files) {
    const found = resolveInside(root, rel);
    if (found.error) errors.push(found.error);
    else picked.set(found.rel, { abs: found.file, licence: true });
  }
  const { texts, blank } = readPicked(picked, errors);
  errors.push(...blank.map((file) => `${file} is blank`));
  return { texts, errors };
}

const declaresLicence = (record) => isNonEmptyString(record.license) && record.license.trim() !== "";

function checkLicense(record) {
  if (!declaresLicence(record)) {
    return {
      errors: [
        record.licenseFile === null
          ? "declares no licence and no licence file"
          : `declares only a licence file (${record.licenseFile}), so the allow-list cannot be checked; once checked, add "${record.ecosystem}:${record.name}@${record.version}" with a reason to the licence-file-only table of scripts/notices/fallbacks.json`,
      ],
      needsText: true,
    };
  }
  let verdict;
  try {
    verdict = evaluateLicense(record.license);
  } catch (err) {
    return { errors: [`licence "${record.license}" cannot be parsed: ${err.message}`], needsText: true };
  }
  if (!verdict.allowed) {
    return {
      errors: [`licence "${record.license}" is not allowed (not on the allow-list: ${verdict.disallowed.join(", ")})`],
      needsText: verdict.needsText,
    };
  }
  return { errors: [], needsText: verdict.needsText };
}

// A not-shipped name ending in "*" is a literal prefix; at least one character must follow it.
const nameMatches = (entry, name) =>
  entry.prefix === null
    ? name === entry.name
    : name.length > entry.prefix.length && name.startsWith(entry.prefix);

function checkFallbacks(fallbacks) {
  if (!isObject(fallbacks)) {
    throw new Error(`fallbacks.json must be a JSON object holding only the tables ${EXCEPTION_TABLES.join(", ")}`);
  }
  for (const table of Object.keys(fallbacks)) {
    if (!EXCEPTION_TABLES.includes(table)) throw new Error(`fallbacks.json: unknown table "${cleanField(table)}"`);
  }
  const tables = {};
  for (const table of EXCEPTION_TABLES) {
    const entries = Object.hasOwn(fallbacks, table) ? fallbacks[table] : {};
    if (!isObject(entries)) throw new Error(`fallbacks.json: ${table} must map name@version to a reason`);
    tables[table] = new Map();
    for (const [key, reason] of Object.entries(entries)) {
      const fail = (why) => new Error(`fallbacks.json: ${table} entry "${cleanField(key)}" ${why}`);
      if (!isNonEmptyString(reason) || reason.trim() === "") throw fail("needs a non-empty reason");
      const at = key.lastIndexOf("@");
      const name = at > 0 ? key.slice(0, at) : "";
      const version = at > 0 ? key.slice(at + 1) : "";
      if (name === "" || !EXACT_VERSION.test(version)) throw fail("must be name@version with an exact version");
      if (table === "not-shipped") {
        if (!/^[^\s:*]+\*?$/.test(name)) throw fail("must be an npm name, or a name prefix ending in * after / or -");
        const prefix = name.endsWith("*") ? name.slice(0, -1) : null;
        if (prefix !== null && !prefix.endsWith("/") && !prefix.endsWith("-")) throw fail("may hold * only directly after / or -");
        const entry = { name, prefix, version, reason };
        const clash = [...REQUIRED_NPM_PACKAGES, ...OWN_NPM_PACKAGES].find((other) => nameMatches(entry, other));
        if (clash !== undefined) throw fail(`matches ${clash}, which must never be left out`);
        tables[table].set(key, entry);
      } else {
        if (name.includes("*")) throw fail("may not hold a wildcard; only not-shipped entries may");
        if (!/^(cargo|npm):[^\s]+$/.test(name)) throw fail('must start with "cargo:" or "npm:"');
        if (table === "licence-file-only" && !name.startsWith("cargo:")) throw fail("must be a cargo package");
        tables[table].set(key, { reason });
      }
    }
  }
  return tables;
}

function compareRecords(a, b) {
  return (
    compare(a.ecosystem, b.ecosystem) ||
    compare(a.name, b.name) ||
    compare(a.version, b.version) ||
    compare(a.source ?? "", b.source ?? "")
  );
}

export function generateNotices({
  cargoMetadata,
  pnpmLicenses,
  fallbacks = {},
  repoRoot = REPO_ROOT,
  vendored = VENDORED,
  roots = ROOT_CRATES,
  report = () => {},
}) {
  const exceptions = checkFallbacks(fallbacks);
  const used = new Set();
  const root = fs.realpathSync(repoRoot);
  const cargo = cargoPackages(cargoMetadata, roots);
  const listed = pnpmPackages(pnpmLicenses, root);
  const errors = [...cargo.errors];
  if (cargo.records.length === 0) errors.push("cargo metadata: no third-party crates reach the shipped crates");
  if (listed.length === 0) errors.push("pnpm licence listing: no third-party packages");
  for (const name of REQUIRED_NPM_PACKAGES) {
    if (!listed.some((record) => record.name === name)) {
      errors.push(
        `pnpm licence listing: ${name} is missing, but the compiled specs inline it; was the listing made without the spec compiler's devDependencies?`,
      );
    }
  }
  const leftOut = [];
  const npm = listed.filter((record) => {
    const keys = [...exceptions["not-shipped"]]
      .filter(([, entry]) => entry.version === record.version && nameMatches(entry, record.name))
      .map(([key]) => key);
    for (const key of keys) used.add(`not-shipped ${key}`);
    if (keys.length > 0) leftOut.push(record);
    return keys.length === 0;
  });

  const own = vendoredTexts(root, ["LICENSE.MIT", "LICENSE.APACHE"]);
  errors.push(...own.errors.map((e) => `ShellCue: ${e}`));

  const records = [...cargo.records, ...npm];
  for (const entry of vendored) {
    const label = `vendored ${entry.name}`;
    const found = vendoredTexts(root, entry.files);
    if (entry.files.length === 0) errors.push(`${label}: no licence file listed`);
    errors.push(...found.errors.map((e) => `${label}: licence file ${e}`));
    if (entry.ecosystem === "cargo" && !cargo.memberNames.has(entry.includedWith)) {
      errors.push(`${label}: ${entry.includedWith} is not a workspace member`);
      continue;
    }
    if (entry.ecosystem === "npm" || cargo.reachableMemberNames.has(entry.includedWith)) {
      records.push({
        ecosystem: entry.ecosystem,
        name: entry.name,
        version: entry.version,
        license: entry.license,
        licenseFile: null,
        source: `in the ShellCue source tree, from ${entry.upstream}`,
        repository: null,
        authors: [],
        texts: found.texts,
      });
    }
  }

  records.sort(compareRecords);
  for (const record of records) {
    const label = `${record.ecosystem} ${cleanField(record.name)}@${cleanField(record.version)}`;
    const key = `${record.ecosystem}:${record.name}@${record.version}`;
    const fileOnly =
      record.ecosystem === "cargo" &&
      record.licenseFile !== null &&
      !declaresLicence(record) &&
      exceptions["licence-file-only"].has(key);
    const verdict = fileOnly ? { errors: [], needsText: false } : checkLicense(record);
    if (fileOnly) {
      used.add(`licence-file-only ${key}`);
      record.license = "see licence file";
    }
    errors.push(...verdict.errors.map((e) => `${label}: ${cleanField(e)}`));
    if (record.texts === undefined) {
      const found = findLicenseTexts(record.dir, record.licenseFile);
      record.texts = found.texts;
      errors.push(...found.errors.map((e) => `${label}: ${cleanField(e)}`));
      if (fileOnly && found.declaredBlank) {
        errors.push(`${label}: ${cleanField(`license_file ${record.licenseFile} is blank`)}`);
      }
    }
    if (verdict.needsText && !record.texts.some((text) => text.licence)) {
      if (exceptions["no-licence-text"].has(key)) {
        used.add(`no-licence-text ${key}`);
        record.fallback = exceptions["no-licence-text"].get(key).reason;
      } else {
        errors.push(
          `${label}: no licence text file found (a non-blank LICENSE*, LICENCE*, COPYING* or UNLICENSE* file; NOTICE and COPYRIGHT files are not enough) and its licence requires one; once checked, add "${cleanField(key)}" with a reason to the no-licence-text table of scripts/notices/fallbacks.json`,
        );
      }
    }
  }
  if (errors.length > 0) throw new NoticesError(errors);
  const unused = EXCEPTION_TABLES.flatMap((table) =>
    [...exceptions[table].keys()].map((key) => `${table} ${key}`).filter((entry) => !used.has(entry)),
  );
  report({
    leftOut: leftOut.sort(compareRecords).map((r) => `${cleanField(r.name)}@${cleanField(r.version)}`),
    unused: unused.sort(compare).map(cleanField),
  });
  return render(records, own.texts);
}

function render(records, ownTexts) {
  const out = [];
  const line = (text = "") => out.push(text);
  const seen = new Map();
  const emitText = (owner, file, bytes) => {
    const key = bytes.toString("latin1");
    const earlier = seen.get(key);
    if (earlier !== undefined) {
      line(`--- ${cleanField(file)}: byte for byte the same text as ${earlier}, printed above ---`);
      return;
    }
    seen.set(key, `${owner}, ${cleanField(file)}`);
    line(`--- ${cleanField(file)} ---`);
    line(cleanText(bytes).replace(/\n$/, ""));
    line(`--- end of ${cleanField(file)} ---`);
  };

  line("ShellCue third-party notices");
  line("============================");
  line();
  line("This file holds the copyright notices and licence texts of the third-party");
  line("software in ShellCue, as the licences of that software require.");
  line();
  line("ShellCue itself is licensed under MIT OR Apache-2.0; both licence texts follow.");
  line("ShellCue is a fork of Amazon Q Developer CLI autocomplete");
  line("(https://github.com/aws/amazon-q-developer-cli-autocomplete), which grew out of");
  line("Fig (https://github.com/withfig/autocomplete). It is an independent project and");
  line("is not affiliated with, endorsed by or supported by Amazon or AWS.");
  line();
  line("Rust crates: the crates compiled into the ShellCue programs for the platform");
  line("this file was made for. Crates used only to build or test ShellCue are left out;");
  line("procedural macro crates, which run only while building, are listed.");
  line();
  line("npm packages: the packages that the popup and the completion-spec compiler");
  line("depend on, including build and test tools, many of which are not part of the");
  line("shipped files. Build and test tools that scripts/notices/fallbacks.json in the");
  line("ShellCue source names as not shipped are left out.");
  line();
  line("Code that ShellCue's source tree copied from other projects is listed with");
  line("the ecosystem it belongs to.");
  line();
  for (const text of ownTexts) emitText("ShellCue", text.file, text.bytes);

  line();
  line("Summary");
  line("-------");
  for (const ecosystem of Object.keys(ECOSYSTEM_TITLES)) {
    const rows = records
      .filter((r) => r.ecosystem === ecosystem)
      .map((r) => [cleanField(r.name), cleanField(r.version), cleanField(r.license)]);
    line();
    line(`${ECOSYSTEM_TITLES[ecosystem]} (${rows.length})`);
    const widths = [0, 1].map((i) => Math.max(i === 0 ? 4 : 7, ...rows.map((row) => row[i].length)));
    const format = (row) => `  ${row[0].padEnd(widths[0])}  ${row[1].padEnd(widths[1])}  ${row[2]}`;
    line(format(["name", "version", "licence"]));
    for (const row of rows) line(format(row));
  }

  for (const record of records) {
    const name = cleanField(record.name);
    const version = cleanField(record.version);
    line();
    line(RULE);
    line(`${name} ${version} (${ECOSYSTEM_TITLES[record.ecosystem]})`);
    line(`Licence: ${cleanField(record.license)}`);
    if (record.source !== null) line(`Source: ${cleanField(record.source)}`);
    if (record.repository !== null) line(`Repository: ${cleanField(record.repository)}`);
    if (record.authors.length > 0) line(`Authors: ${record.authors.map(cleanField).join("; ")}`);
    line();
    if (record.fallback !== undefined) {
      line("This package publishes no licence file; its manifest declares the licence above.");
      line(`Note: ${cleanField(record.fallback)}`);
    } else if (record.texts.length === 0) {
      line("No licence text file was found in this package; its licence does not require one.");
    }
    for (const text of record.texts) emitText(`${name} ${version}`, text.file, text.bytes);
  }
  line();
  return out.join("\n");
}

function readJson(file, label) {
  let raw;
  try {
    raw = fs.readFileSync(file, "utf8");
  } catch (err) {
    throw new Error(`${label}: cannot read ${file} (${err.code ?? err.message})`);
  }
  try {
    return JSON.parse(raw);
  } catch (err) {
    throw new Error(`${label}: ${file} is not valid JSON (${err.message})`);
  }
}

export function writeAtomic(file, text) {
  const target = path.resolve(file);
  const temp = path.join(path.dirname(target), `.${path.basename(target)}.${process.pid}.tmp`);
  let created = false;
  try {
    fs.writeFileSync(temp, text, { flag: "wx", mode: 0o644 });
    created = true;
    fs.renameSync(temp, target);
  } catch (err) {
    if (created) fs.rmSync(temp, { force: true });
    throw err;
  }
}

export function main(
  argv = process.argv.slice(2),
  {
    repoRoot = REPO_ROOT,
    fallbacksFile = FALLBACKS_FILE,
    vendored = VENDORED,
    roots = ROOT_CRATES,
    stdout = process.stdout,
    stderr = process.stderr,
  } = {},
) {
  const { values } = parseArgs({
    args: argv,
    strict: true,
    allowPositionals: false,
    options: {
      "cargo-metadata": { type: "string" },
      "pnpm-licenses": { type: "string" },
      out: { type: "string" },
    },
  });
  for (const name of ["cargo-metadata", "pnpm-licenses", "out"]) {
    if (!isNonEmptyString(values[name])) throw new Error(`--${name} <file> is required`);
  }
  let summary;
  const text = generateNotices({
    cargoMetadata: readJson(values["cargo-metadata"], "--cargo-metadata"),
    pnpmLicenses: readJson(values["pnpm-licenses"], "--pnpm-licenses"),
    fallbacks: readJson(fallbacksFile, "fallbacks.json"),
    repoRoot,
    vendored,
    roots,
    report: (result) => {
      summary = result;
    },
  });
  writeAtomic(values.out, text);
  const { leftOut, unused } = summary;
  stdout.write(`left out as not shipped: ${leftOut.length}${leftOut.length > 0 ? ` (${leftOut.join(", ")})` : ""}\n`);
  if (unused.length > 0) {
    stderr.write(`unused exceptions in fallbacks.json (no package in this run matches them): ${unused.join(", ")}\n`);
  }
}

const isMain =
  import.meta.main ??
  (process.argv[1] !== undefined && path.resolve(process.argv[1]) === import.meta.filename);
if (isMain) {
  try {
    main();
  } catch (err) {
    process.stderr.write(`generate.mjs: ${err.message}\n`);
    process.exitCode = 1;
  }
}
