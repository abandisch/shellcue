import fs from "node:fs/promises";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";

const ALLOWED_COMMANDS_FILE = fileURLToPath(
  new URL("../allowed-commands.txt", import.meta.url),
);
const SHELL_STRINGS_FILE = fileURLToPath(
  new URL("../reviewed-shell-strings.json", import.meta.url),
);

// Shells run only reviewed strings, so they never go on the allow-list.
const SHELLS = new Set([
  "ash",
  "bash",
  "csh",
  "dash",
  "fish",
  "ksh",
  "sh",
  "tcsh",
  "zsh",
]);
// Network clients, launchers and project runners.
const NEVER_ALLOWED = new Set([
  ...SHELLS,
  "bun",
  "bundle",
  "bunx",
  "cargo",
  "command",
  "composer",
  "curl",
  "deno",
  "env",
  "eval",
  "exec",
  "gradle",
  "just",
  "make",
  "mask",
  "mvn",
  "nc",
  "nice",
  "node",
  "nohup",
  "npm",
  "npx",
  "nx",
  "open",
  "osascript",
  "perl",
  "php",
  "pnpm",
  "pnpx",
  "python",
  "python3",
  "rails",
  "rake",
  "ruby",
  "sudo",
  "task",
  "time",
  "timeout",
  "uvx",
  "wget",
  "xargs",
  "xcrun",
  "yarn",
]);
const FORBIDDEN_GLOBALS = new Set([
  "EventSource",
  "Function",
  "Image",
  "SharedWorker",
  "WebSocket",
  "Worker",
  "XMLHttpRequest",
  "document",
  "eval",
  "fetch",
  "frames",
  "globalThis",
  "navigator",
  "parent",
  "self",
  "top",
  "window",
]);
// Which parameter of these functions receives the command executor.
const EXECUTOR_PARAMS = new Map([
  ["alias", 1],
  ["custom", 1],
  ["generateSpec", 1],
  ["getVersionCommand", 0],
  ["loadSpec", 1],
]);
// find's own actions run programs or write files.
const FIND_ACTIONS = new Set([
  "-delete",
  "-exec",
  "-execdir",
  "-fls",
  "-fprint",
  "-fprint0",
  "-fprintf",
  "-ok",
  "-okdir",
]);
const ASSIGNMENTS = new Set([
  "=",
  "+=",
  "-=",
  "*=",
  "/=",
  "%=",
  "**=",
  "<<=",
  ">>=",
  ">>>=",
  "&=",
  "|=",
  "^=",
  "&&=",
  "||=",
  "??=",
]);
const KNOWN_EXECUTORS = ["executeCommand", "executeShellCommand"];
const KEYWORDS_BEFORE_EXPRESSION = new Set([
  "await",
  "case",
  "delete",
  "do",
  "else",
  "in",
  "instanceof",
  "new",
  "of",
  "return",
  "throw",
  "typeof",
  "void",
  "yield",
]);
// A "/" after the ")" of these starts a regular expression.
const CONDITION_KEYWORDS = new Set(["for", "if", "while", "with"]);
const PUNCTUATORS = [
  ">>>=",
  "...",
  "===",
  "!==",
  "**=",
  "<<=",
  ">>=",
  ">>>",
  "&&=",
  "||=",
  "??=",
  "=>",
  "==",
  "!=",
  "<=",
  ">=",
  "&&",
  "||",
  "??",
  "?.",
  "++",
  "--",
  "+=",
  "-=",
  "*=",
  "/=",
  "%=",
  "&=",
  "|=",
  "^=",
  "**",
  "<<",
  ">>",
];
const SINGLE_PUNCTUATORS = "{}()[];,<>+-*/%&|^!~?:=.@#";
const OPENERS = new Map([
  [")", "("],
  ["]", "["],
  ["}", "{"],
]);
const SIMPLE_ESCAPES = {
  b: "\b",
  f: "\f",
  n: "\n",
  r: "\r",
  t: "\t",
  v: "\v",
  0: "\0",
};
const NUMBER =
  /(?:0[xX][\da-fA-F_]+|0[oO][0-7_]+|0[bB][01_]+|\d[\d_]*(?:\.[\d_]*)?(?:[eE][+-]?\d[\d_]*)?|\.\d[\d_]*(?:[eE][+-]?\d[\d_]*)?)n?/y;
const PROGRAM_NAME = /^[A-Za-z0-9][A-Za-z0-9._+-]*$/;
// A word that holds a space is written in double quotes.
const ENTRY_WORD = /"[^"]+"|[^\s"]+/g;
// Only these may take literal arguments an open entry does not list.
const PLAIN_READERS = new Set(["cat", "echo", "find", "grep", "ls"]);

const parseHex = (text, length) => {
  if (
    (length !== undefined && text.length !== length) ||
    !/^[\da-fA-F]+$/.test(text)
  ) {
    throw new Error(`bad escape "${text}"`);
  }
  return parseInt(text, 16);
};

function decodeEscapes(raw) {
  let out = "";
  for (let i = 0; i < raw.length; i += 1) {
    const c = raw[i];
    if (c !== "\\") {
      out += c;
      continue;
    }
    i += 1;
    const next = raw[i];
    if (next === undefined) throw new Error("dangling escape");
    if (next === "\r") {
      if (raw[i + 1] === "\n") i += 1;
    } else if (next === "\n" || next === "\u2028" || next === "\u2029") {
      // A line continuation adds nothing.
    } else if (next === "x") {
      out += String.fromCharCode(parseHex(raw.slice(i + 1, i + 3), 2));
      i += 2;
    } else if (next === "u" && raw[i + 1] === "{") {
      const close = raw.indexOf("}", i + 2);
      if (close < 0) throw new Error("bad escape");
      out += String.fromCodePoint(parseHex(raw.slice(i + 2, close)));
      i = close;
    } else if (next === "u") {
      out += String.fromCharCode(parseHex(raw.slice(i + 1, i + 5), 4));
      i += 4;
    } else {
      out += Object.hasOwn(SIMPLE_ESCAPES, next) ? SIMPLE_ESCAPES[next] : next;
    }
  }
  return out;
}

function readString(code, start) {
  const quote = code[start];
  let i = start + 1;
  while (i < code.length) {
    const c = code[i];
    if (c === "\\") {
      i += 2;
    } else if (c === quote) {
      return { value: decodeEscapes(code.slice(start + 1, i)), end: i + 1 };
    } else if (c === "\n" || c === "\r") {
      break;
    } else {
      i += 1;
    }
  }
  throw new Error("unterminated string");
}

// Reads from just after "`" or after the "}" that closes a substitution.
function readTemplatePart(code, start) {
  let i = start;
  while (i < code.length) {
    const c = code[i];
    if (c === "\\") {
      i += 2;
    } else if (c === "`") {
      return {
        value: decodeEscapes(code.slice(start, i)),
        end: i + 1,
        open: false,
      };
    } else if (c === "$" && code[i + 1] === "{") {
      return { value: null, end: i + 2, open: true };
    } else {
      i += 1;
    }
  }
  throw new Error("unterminated template");
}

function readRegex(code, start) {
  let i = start + 1;
  let inClass = false;
  while (i < code.length) {
    const c = code[i];
    if (c === "\\") {
      i += 2;
      continue;
    }
    if (c === "\n" || c === "\r") break;
    if (c === "[") {
      inClass = true;
    } else if (c === "]") {
      inClass = false;
    } else if (c === "/" && !inClass) {
      i += 1;
      while (i < code.length && /[\w$]/.test(code[i])) i += 1;
      return i;
    }
    i += 1;
  }
  throw new Error("unterminated regular expression");
}

function readName(code, start) {
  let i = start;
  while (i < code.length) {
    const c = code[i];
    if (/[\w$]/.test(c) || c.charCodeAt(0) > 0x7f) {
      i += 1;
    } else if (c === "\\" && code[i + 1] === "u") {
      if (code[i + 2] === "{") {
        const close = code.indexOf("}", i);
        if (close < 0) throw new Error("bad escape in a name");
        i = close + 1;
      } else {
        i += 6;
      }
    } else {
      break;
    }
  }
  if (i === start) throw new Error(`unexpected "${code[start]}"`);
  return { value: decodeEscapes(code.slice(start, i)), end: i };
}

function regexAllowed(prev) {
  if (prev === undefined) return true;
  if (prev.type === "name") return KEYWORDS_BEFORE_EXPRESSION.has(prev.value);
  if (isPunct(prev, ")")) return prev.closesCondition;
  if (prev.type === "punct") return !["]", "++", "--"].includes(prev.value);
  if (prev.type === "template") return prev.open;
  return false;
}

// A template with substitutions gives "template" tokens; one without, a string.
export function tokenize(code) {
  const tokens = [];
  const braces = [];
  const parens = [];
  let i = 0;
  while (i < code.length) {
    const c = code[i];
    if (/\s/.test(c)) {
      i += 1;
    } else if (c === "/" && code[i + 1] === "/") {
      const newline = code.indexOf("\n", i);
      i = newline < 0 ? code.length : newline;
    } else if (c === "/" && code[i + 1] === "*") {
      const close = code.indexOf("*/", i + 2);
      if (close < 0) throw new Error("unterminated comment");
      i = close + 2;
    } else if (c === '"' || c === "'") {
      const { value, end } = readString(code, i);
      tokens.push({ type: "string", value });
      i = end;
    } else if (c === "`" || (c === "}" && braces.at(-1) === "${")) {
      const head = c === "`";
      if (!head) braces.pop();
      const part = readTemplatePart(code, i + 1);
      if (head && !part.open) {
        tokens.push({ type: "string", value: part.value });
      } else {
        tokens.push({ type: "template", value: null, open: part.open });
      }
      if (part.open) braces.push("${");
      i = part.end;
    } else if (/\d/.test(c) || (c === "." && /\d/.test(code[i + 1] ?? ""))) {
      NUMBER.lastIndex = i;
      const found = NUMBER.exec(code);
      if (found === null) throw new Error("bad number");
      tokens.push({ type: "number", value: found[0] });
      i += found[0].length;
    } else if (/[A-Za-z_$\\]/.test(c) || c.charCodeAt(0) > 0x7f) {
      const { value, end } = readName(code, i);
      tokens.push({ type: "name", value });
      i = end;
    } else if (c === "/" && regexAllowed(tokens.at(-1))) {
      const end = readRegex(code, i);
      tokens.push({ type: "regex", value: code.slice(i, end) });
      i = end;
    } else {
      let punct = PUNCTUATORS.find((p) => code.startsWith(p, i));
      // "?.5" is a conditional followed by a number.
      if (punct === "?." && /\d/.test(code[i + 2] ?? "")) punct = undefined;
      if (punct === undefined && SINGLE_PUNCTUATORS.includes(c)) punct = c;
      if (punct === undefined) throw new Error(`unexpected "${c}"`);
      if (punct === "{") braces.push("{");
      if (punct === "}") braces.pop();
      const token = { type: "punct", value: punct };
      if (punct === "(") parens.push(tokens.length);
      if (punct === ")") {
        const open = parens.pop();
        const before = open === undefined ? undefined : tokens[open - 1];
        token.closesCondition =
          before !== undefined &&
          before.type === "name" &&
          CONDITION_KEYWORDS.has(before.value);
      }
      tokens.push(token);
      i += punct.length;
    }
  }
  if (braces.length > 0) throw new Error("unbalanced braces");
  return tokens;
}

function matchBrackets(tokens) {
  const match = new Array(tokens.length).fill(-1);
  const parent = new Array(tokens.length).fill(-1);
  const stack = [];
  tokens.forEach((token, i) => {
    parent[i] = stack.length > 0 ? stack.at(-1) : -1;
    if (token.type !== "punct") return;
    if (token.value === "(" || token.value === "[" || token.value === "{") {
      stack.push(i);
    } else if (OPENERS.has(token.value)) {
      const open = stack.pop();
      if (
        open === undefined ||
        tokens[open].value !== OPENERS.get(token.value)
      ) {
        throw new Error("unbalanced brackets");
      }
      match[open] = i;
      match[i] = open;
      parent[i] = stack.length > 0 ? stack.at(-1) : -1;
    }
  });
  if (stack.length > 0) throw new Error("unbalanced brackets");
  return { match, parent };
}

const isPunct = (token, value) =>
  token !== undefined && token.type === "punct" && token.value === value;
const isOpener = (token) =>
  isPunct(token, "(") || isPunct(token, "[") || isPunct(token, "{");
const isName = (token, value) =>
  token !== undefined && token.type === "name" && token.value === value;
const afterDot = (tokens, i) =>
  isPunct(tokens[i - 1], ".") ||
  isPunct(tokens[i - 1], "?.") ||
  isPunct(tokens[i - 1], "#");
const inObjectSlot = (tokens, i) =>
  isPunct(tokens[i - 1], "{") || isPunct(tokens[i - 1], ",");
const isPropertyKey = (tokens, i) =>
  inObjectSlot(tokens, i) && isPunct(tokens[i + 1], ":");

function valueEnd(tokens, match, start) {
  let j = start;
  while (j < tokens.length) {
    const token = tokens[j];
    if (isOpener(token)) {
      j = match[j] + 1;
      continue;
    }
    if (
      token.type === "punct" &&
      [",", ";", ")", "]", "}"].includes(token.value)
    ) {
      break;
    }
    j += 1;
  }
  return j;
}

// The [start, end) tokens of the value of the property at tokens[i], or null.
function propertyValue(tokens, match, parent, i) {
  if (isPropertyKey(tokens, i)) {
    return [i + 2, valueEnd(tokens, match, i + 2)];
  }
  const asyncMethod =
    isName(tokens[i - 1], "async") && inObjectSlot(tokens, i - 1);
  if (
    (inObjectSlot(tokens, i) || asyncMethod) &&
    isPunct(tokens[i + 1], "(") &&
    isPunct(tokens[match[i + 1] + 1], "{")
  ) {
    return [i + 1, match[match[i + 1] + 1] + 1];
  }
  if (
    inObjectSlot(tokens, i) &&
    (isPunct(tokens[i + 1], ",") || isPunct(tokens[i + 1], "}")) &&
    isPunct(tokens[parent[i]], "{")
  ) {
    return [i, i + 1];
  }
  return null;
}

function splitElements(tokens, match, open) {
  const close = match[open];
  const elements = [];
  let from = open + 1;
  for (let j = open + 1; j < close; j += 1) {
    if (isOpener(tokens[j])) {
      j = match[j];
    } else if (isPunct(tokens[j], ",")) {
      elements.push([from, j]);
      from = j + 1;
    }
  }
  if (from < close) elements.push([from, close]);
  return elements;
}

const literalAt = (tokens, range) =>
  range !== undefined &&
  range[1] - range[0] === 1 &&
  tokens[range[0]].type === "string"
    ? tokens[range[0]].value
    : null;

function isArrayLiteral(tokens, k) {
  if (!isPunct(tokens[k], "[")) return false;
  const prev = tokens[k - 1];
  if (prev === undefined) return true;
  if (prev.type === "name") return KEYWORDS_BEFORE_EXPRESSION.has(prev.value);
  if (prev.type === "punct") return ![")", "]", "?."].includes(prev.value);
  if (prev.type === "template") return prev.open;
  return false;
}

function programProblem(program, argRanges, tokens, rules) {
  if (program === null) return "a program name is not a string literal";
  if (SHELLS.has(program)) {
    const flag = argRanges === null ? null : literalAt(tokens, argRanges[0]);
    const text = argRanges === null ? null : literalAt(tokens, argRanges[1]);
    if (flag !== "-c" || text === null || !rules.shellStrings.has(text)) {
      return `shell "${program}" runs a string that is not on the reviewed list`;
    }
    return null;
  }
  const args = (argRanges ?? []).map((range) => literalAt(tokens, range));
  const action =
    program === "find" && args.find((arg) => FIND_ACTIONS.has(arg));
  if (action) return `find runs or writes with "${action}"`;
  const firstOther = args.indexOf(null);
  const literals = firstOther < 0 ? args : args.slice(0, firstOther);
  const words = [program, ...literals];
  const open = argRanges === null || firstOther >= 0;
  const allowed = rules.commands.some(
    (entry) =>
      entry.words.every((w, k) => w === words[k]) &&
      (entry.open
        ? open || PLAIN_READERS.has(program)
        : !open && entry.words.length === words.length),
  );
  if (!allowed) {
    const shown = `${words.join(" ")}${open ? " ..." : ""}`;
    return `command "${shown}" is not on the allow-list`;
  }
  return null;
}

function checkArray(tokens, match, open, rules, report) {
  const elements = splitElements(tokens, match, open);
  if (elements.length === 0) return;
  const problem = programProblem(
    literalAt(tokens, elements[0]),
    elements.slice(1),
    tokens,
    rules,
  );
  if (problem !== null) report(problem);
}

// A function-valued script is judged by every array literal in it.
function checkScript(tokens, match, [start, end], rules, report) {
  if (isOpener(tokens[start]) && match[start] === end - 1) {
    if (isPunct(tokens[start], "[")) {
      checkArray(tokens, match, start, rules, report);
      return;
    }
    // An object script is checked by its "command" key.
    if (isPunct(tokens[start], "{")) return;
  }
  let arrays = 0;
  for (let k = start; k < end; k += 1) {
    if (isArrayLiteral(tokens, k)) {
      arrays += 1;
      checkArray(tokens, match, k, rules, report);
      k = match[k];
    }
  }
  if (arrays === 0) report("a script is not built from an array literal");
}

// An object command's argument ranges: [] for none, null if not an array literal.
function argsOf(tokens, match, open) {
  if (!isPunct(tokens[open], "{")) return null;
  let spread = false;
  for (let j = open + 1; j < match[open]; j += 1) {
    const token = tokens[j];
    if (isOpener(token)) {
      j = match[j];
    } else if (isPunct(token, "...")) {
      spread = true;
    } else if (
      isName(token, "args") &&
      inObjectSlot(tokens, j) &&
      (isPunct(tokens[j + 1], ",") || isPunct(tokens[j + 1], "}"))
    ) {
      return null;
    } else if (
      (token.type === "name" || token.type === "string") &&
      token.value === "args" &&
      isPropertyKey(tokens, j)
    ) {
      const end = valueEnd(tokens, match, j + 2);
      if (isPunct(tokens[j + 2], "[") && match[j + 2] === end - 1) {
        return splitElements(tokens, match, j + 2);
      }
      return null;
    }
  }
  return spread ? null : [];
}

function checkCommand(tokens, match, parent, [start, end], i, rules, report) {
  const program =
    end - start === 1 && tokens[start].type === "string"
      ? tokens[start].value
      : null;
  // Args that are not an array literal match only an open entry of the bare program.
  const args = program === null ? null : argsOf(tokens, match, parent[i]);
  const problem = programProblem(program, args, tokens, rules);
  if (problem !== null) report(problem);
}

function functionParams(tokens, match, start) {
  let k = start;
  if (isName(tokens[k], "async")) k += 1;
  if (isName(tokens[k], "function")) {
    k += 1;
    if (tokens[k] !== undefined && tokens[k].type === "name") k += 1;
  }
  if (tokens[k] !== undefined && tokens[k].type === "name") {
    return isPunct(tokens[k + 1], "=>") ? [[k, k + 1]] : null;
  }
  return isPunct(tokens[k], "(") ? splitElements(tokens, match, k) : null;
}

function executorNames(tokens, match, parent) {
  const names = new Set(KNOWN_EXECUTORS);
  tokens.forEach((token, i) => {
    if (token.type !== "name" || !EXECUTOR_PARAMS.has(token.value)) return;
    if (afterDot(tokens, i)) return;
    let start = null;
    const value = propertyValue(tokens, match, parent, i);
    if (value !== null) {
      [start] = value;
    } else if (isPunct(tokens[i + 1], "=")) {
      start = i + 2;
    } else if (isName(tokens[i - 1], "function")) {
      start = i + 1;
    }
    if (start === null) return;
    const params = functionParams(tokens, match, start);
    const range =
      params === null ? undefined : params[EXECUTOR_PARAMS.get(token.value)];
    if (range !== undefined && tokens[range[0]].type === "name") {
      names.add(tokens[range[0]].value);
    }
  });
  return names;
}

export function checkCode(code, rules) {
  const problems = [];
  const report = (message) => {
    if (!problems.includes(message)) problems.push(message);
  };
  let tokens;
  let match;
  let parent;
  try {
    tokens = tokenize(code);
    ({ match, parent } = matchBrackets(tokens));
  } catch (error) {
    return [`could not be scanned: ${error.message}`];
  }
  const executors = executorNames(tokens, match, parent);
  tokens.forEach((token, i) => {
    if (token.type === "name" && !afterDot(tokens, i)) {
      if (FORBIDDEN_GLOBALS.has(token.value) && !isPropertyKey(tokens, i)) {
        report(`uses "${token.value}"`);
      }
      if (token.value === "import" && isPunct(tokens[i + 1], "(")) {
        report("uses dynamic import()");
      }
      if (
        executors.has(token.value) &&
        !isPropertyKey(tokens, i) &&
        (isPunct(tokens[i + 1], ".") ||
          isPunct(tokens[i + 1], "?.") ||
          (isPunct(tokens[i + 1], "(") && !isPunct(tokens[i + 2], "{")))
      ) {
        report(`executor "${token.value}" is used without an object literal`);
      }
    }
    if (
      (token.type === "name" || token.type === "string") &&
      (token.value === "script" || token.value === "command")
    ) {
      const computed =
        token.type === "string" &&
        isPunct(tokens[i - 1], "[") &&
        isPunct(tokens[i + 1], "]");
      const next = tokens[computed ? i + 2 : i + 1];
      if (
        (computed || (token.type === "name" && afterDot(tokens, i))) &&
        next?.type === "punct" &&
        ASSIGNMENTS.has(next.value)
      ) {
        report(`assigns a "${token.value}" property`);
      }
      if (
        computed &&
        inObjectSlot(tokens, i - 1) &&
        isPunct(tokens[parent[i - 1]], "{")
      ) {
        report(`uses a computed "${token.value}" key`);
      }
      const value = propertyValue(tokens, match, parent, i);
      if (value === null) return;
      if (token.value === "script") {
        checkScript(tokens, match, value, rules, report);
      } else {
        checkCommand(tokens, match, parent, value, i, rules, report);
      }
    }
  });
  return problems;
}

export async function checkSource(source, rules) {
  let code;
  try {
    ({ code } = await esbuild.transform(source, {
      loader: "ts",
      format: "esm",
      target: "es2020",
      minifyWhitespace: true,
      legalComments: "none",
    }));
  } catch (error) {
    return [`could not be checked: ${error.message}`];
  }
  return checkCode(code, rules);
}

// An entry is a whole command, or its leading words followed by " ...".
export function parseEntry(line) {
  const tokens = line.match(ENTRY_WORD) ?? [];
  const open = tokens.at(-1) === "...";
  const words = (open ? tokens.slice(0, -1) : tokens).map((word) =>
    word.startsWith('"') ? word.slice(1, -1) : word,
  );
  const [program] = words;
  if (
    tokens.join(" ") !== line ||
    words.length === 0 ||
    !PROGRAM_NAME.test(program) ||
    words.includes("...")
  ) {
    throw new Error(`allowed-commands.txt: bad entry "${line}"`);
  }
  if (NEVER_ALLOWED.has(program)) {
    throw new Error(`allowed-commands.txt: "${program}" may never be allowed`);
  }
  // git -c sets any config, an alias or a hook included.
  const gitArgs = words.slice(1);
  if (
    program === "git" &&
    (gitArgs.every((w) => w.startsWith("-")) || gitArgs.includes("-c"))
  ) {
    throw new Error(
      `allowed-commands.txt: "${line}" must name a git subcommand and no -c`,
    );
  }
  if (program === "find" && words.some((w) => FIND_ACTIONS.has(w))) {
    throw new Error(`allowed-commands.txt: "${line}" runs or writes`);
  }
  return { words, open };
}

export async function loadRules() {
  const text = await fs.readFile(ALLOWED_COMMANDS_FILE, "utf8");
  if (!text.endsWith("\n")) {
    throw new Error("allowed-commands.txt must end with a newline");
  }
  const lines = text.slice(0, -1).split("\n");
  const commands = lines.map((line, i) => {
    if (i > 0 && !(lines[i - 1] < line)) {
      throw new Error(
        `allowed-commands.txt must be sorted and without duplicates (at "${line}")`,
      );
    }
    return parseEntry(line);
  });
  const shellStrings = JSON.parse(
    await fs.readFile(SHELL_STRINGS_FILE, "utf8"),
  );
  if (
    !Array.isArray(shellStrings) ||
    shellStrings.some((item) => typeof item !== "string") ||
    new Set(shellStrings).size !== shellStrings.length
  ) {
    throw new Error(
      "reviewed-shell-strings.json must be an array of distinct strings",
    );
  }
  return { commands, shellStrings: new Set(shellStrings) };
}
