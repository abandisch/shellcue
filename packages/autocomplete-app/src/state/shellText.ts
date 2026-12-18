import { Suggestion } from "@shellcue/shared/internal";
import { makeArray } from "@shellcue/shared/utils";

// C0, DEL and C1.
const isControlCode = (code: number) =>
  code <= 0x1f || (code >= 0x7f && code <= 0x9f);

// Bidirectional controls can make shown text differ from what runs; the zero-width joiner is not one.
const isBidiControl = (code: number) =>
  code === 0x061c ||
  code === 0x200e ||
  code === 0x200f ||
  (code >= 0x202a && code <= 0x202e) ||
  (code >= 0x2066 && code <= 0x2069);

export const hasControlChars = (text: string): boolean => {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (isControlCode(code) || isBidiControl(code)) return true;
  }
  return false;
};

// Dropped rather than cleaned: a name with control characters cannot be inserted as it is.
export const hasUnsafeControlChars = (suggestion: Suggestion): boolean => {
  if (makeArray(suggestion.name ?? []).some(hasControlChars)) return true;
  const { insertValue } = suggestion;
  if (insertValue === undefined) return false;
  // Trailing newlines in a static insertValue mean "run it", as they always have.
  const text = suggestion.fromGenerator
    ? insertValue
    : insertValue.replace(/\n+$/, "");
  return hasControlChars(text);
};

export const withoutUnsafeSuggestions = (suggestions: Suggestion[]) =>
  suggestions.filter((suggestion) => !hasUnsafeControlChars(suggestion));

const WORD_CHARS = "\\p{L}\\p{M}\\p{Nd}_@%+:,./\\-";
const BARE_WORD = new RegExp(`^[${WORD_CHARS}][${WORD_CHARS}=]*$`, "u");
const BARE_WORD_WITH_SPACES = new RegExp(
  `^[ ${WORD_CHARS}][ ${WORD_CHARS}=]*$`,
  "u",
);

const singleQuote = (text: string) => `'${text.replace(/'/g, "'\"'\"'")}'`;

export const escapeInsertion = (str: string, isFolder: boolean): string => {
  if (!str || BARE_WORD.test(str)) return str;
  if (BARE_WORD_WITH_SPACES.test(str)) return str.replace(/ /g, "\\ ");
  if (isFolder && str.endsWith("/")) {
    return `${singleQuote(str.slice(0, -1))}/`;
  }
  return singleQuote(str);
};

// Characters that start shell syntax or a glob outside quotes.
const ACTIVE_OUTSIDE_QUOTES = ";&|<>`(){}\n*?[!";
// Characters that expand at the start of a word outside quotes.
const ACTIVE_AT_WORD_START = "~=#^";

type Quote = "" | "'" | '"' | "$'";

// Accepts a generator's insertValue only if the shell reads it as plain words.
export const isSafeInsertValue = (value: string): boolean => {
  let quote: Quote = "";
  let wordStart = true;
  for (let i = 0; i < value.length; i += 1) {
    const c = value.charAt(i);
    const next = value.charAt(i + 1);
    const opensSubstitution =
      c === "$" && (next === "(" || next === "{" || next === "[");
    const startsWord = wordStart;
    wordStart = false;
    if (quote === "'") {
      if (c === "'") quote = "";
    } else if (quote === "$'") {
      if (c === "\\") i += 1;
      else if (c === "'") quote = "";
    } else if (quote === '"') {
      if (c === "\\") i += 1;
      else if (c === '"') quote = "";
      else if (c === "`" || c === "!" || opensSubstitution) return false;
    } else if (c === " ") {
      wordStart = true;
    } else if (startsWord && ACTIVE_AT_WORD_START.includes(c)) {
      return false;
    } else if (c === "\\") {
      // A trailing backslash would escape whatever the page appends.
      if (!next) return false;
      i += 1;
    } else if (c === "'") {
      quote = "'";
    } else if (c === '"') {
      quote = '"';
    } else if (c === "$" && next === "'") {
      quote = "$'";
      i += 1;
    } else if (opensSubstitution || ACTIVE_OUTSIDE_QUOTES.includes(c)) {
      return false;
    }
  }
  return quote === "";
};

// Each character the shell reads from a typed word, with its typed offset, and the state the word ends in.
const readTypedWord = (typed: string) => {
  const chars: { char: string; start: number }[] = [];
  let quote: Quote = "";
  let trailingBackslash = false;
  for (let i = 0; i < typed.length; i += 1) {
    const c = typed.charAt(i);
    const next = typed.charAt(i + 1);
    const start = i;
    if (quote === "'") {
      if (c === "'") quote = "";
      else chars.push({ char: c, start });
    } else if (quote === "$'") {
      if (c === "'") {
        quote = "";
      } else {
        // The parser keeps $'...' escapes as typed; "\'" does not close the quote.
        chars.push({ char: c, start });
        if (c === "\\" && !next) {
          trailingBackslash = true;
        } else if (c === "\\") {
          i += 1;
          chars.push({ char: next, start: i });
        }
      }
    } else if (quote === '"') {
      if (c === '"') {
        quote = "";
      } else if (c === "\\" && !next) {
        trailingBackslash = true;
      } else if (c === "\\" && '$`"\\\n'.includes(next)) {
        i += 1;
        chars.push({ char: next, start });
      } else {
        chars.push({ char: c, start });
      }
    } else if (c === "\\") {
      if (next) {
        i += 1;
        chars.push({ char: next, start });
      } else {
        trailingBackslash = true;
      }
    } else if (c === "'") {
      quote = "'";
    } else if (c === '"') {
      quote = '"';
    } else if (c === "$" && next === "'") {
      quote = "$'";
      i += 1;
    } else {
      chars.push({ char: c, start });
    }
  }
  return { chars, quote, trailingBackslash };
};

// Typed characters to delete for `suffix` and the quote left open before them; undefined if unsafe.
export const replaceTypedSuffix = (
  typed: string,
  suffix: string,
): { length: number; closingQuote: string } | undefined => {
  const { chars, quote, trailingBackslash } = readTypedWord(typed);
  let start: number;
  if (!suffix) {
    start = typed.length - (trailingBackslash ? 1 : 0);
  } else if (chars.map(({ char }) => char).join("").endsWith(suffix)) {
    const first = chars.length - suffix.length;
    // Replacing the whole word also replaces its opening quote.
    start = first === 0 ? 0 : chars[first].start;
  } else {
    // Inside a quote the typed form of the suffix cannot be guessed.
    if (quote) return undefined;
    // Assume spaces were escaped with a backslash.
    start = Math.max(
      0,
      typed.length -
        suffix.replace(/\s/g, "\\ ").length -
        (trailingBackslash ? 1 : 0),
    );
  }
  const kept = readTypedWord(typed.slice(0, start));
  // A backslash left at the end would escape the inserted text.
  if (kept.trailingBackslash) return undefined;
  return { length: typed.length - start, closingQuote: kept.quote.slice(-1) };
};
