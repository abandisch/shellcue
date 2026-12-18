import logger from "loglevel";
import { StoreApi } from "zustand";
import { Shell } from "@shellcue/api-bindings";
import { Suggestion } from "@shellcue/shared/internal";
import {
  makeArray,
  longestCommonPrefix,
  ensureTrailingSlash,
} from "@shellcue/shared/utils";
import { SETTINGS } from "@shellcue/api-bindings-wrappers";
import { NamedSetState, AutocompleteState, Visibility } from "./types";
import {
  isMatchingType,
  getNameMatch,
  getQueryTermForSuggestion,
} from "../suggestions/helpers";
import { updateAutocompleteIndexFromUserInsert } from "../suggestions/sorting";
import { InsertPrefixError } from "./errors";
import {
  escapeInsertion,
  isSafeInsertValue,
  replaceTypedSuffix,
} from "./shellText";

// `cursor` is where the cursor ends up in `text`; only the app and static spec text set it.
type Insertion = { text: string; cursor?: number };

const CURSOR_MARKER = "{cursor}";

const placeCursor = (text: string): Insertion => {
  const index = text.indexOf(CURSOR_MARKER);
  if (index === -1) return { text };
  return {
    text: text.slice(0, index) + text.slice(index + CURSOR_MARKER.length),
    cursor: index,
  };
};

const sendTextToTerminal = (
  state: AutocompleteState,
  item: Suggestion,
  insertion: Insertion,
  isFullCompletion: boolean,
  rootCommand: string,
) => {
  const {
    parserResult: { searchTerm },
    figState: { buffer, cursorLocation },
    command,
  } = state;
  const queryTerm = getQueryTermForSuggestion(item, searchTerm);
  // See if we need to move the cursor
  let valToInsert = insertion.text;
  const { cursor } = insertion;
  let moveCursor = "";
  // After a newline runs the command, cursor keys would go to the program.
  if (
    cursor !== undefined &&
    cursor <= valToInsert.length &&
    !valToInsert.endsWith("\n")
  ) {
    moveCursor = "\x1b[D".repeat(valToInsert.length - cursor);
  }

  // Get the number of characters the user has already input so we can delete them
  let numCharsToDelete = 0;
  const tokens = command?.tokens ?? [];
  const typedNode = tokens[tokens.length - 1]?.originalNode;

  if (item.type === "history") {
    // The entry replaces the word's unquoted text, as getFullHistorySuggestions cut it.
    numCharsToDelete = typedNode?.innerText.length ?? 0;
  } else {
    const replacesTypedText =
      (item.type !== "auto-execute" && item.type !== "special") ||
      !isFullCompletion;
    const replacement = replaceTypedSuffix(
      typedNode?.text ?? "",
      replacesTypedText ? queryTerm : "",
    );
    if (!replacement) {
      logger.warn("Not inserting: the typed word cannot be replaced safely");
      return undefined;
    }
    numCharsToDelete = replacement.length;
    if (valToInsert) valToInsert = replacement.closingQuote + valToInsert;
  }

  if (item.type === "shortcut" && searchTerm.startsWith("?")) {
    numCharsToDelete += 1;
  }

  if (rootCommand === "?") {
    numCharsToDelete += 2;
  }

  // Don't delete characters if we don't have to
  const typedBeforeCursor = buffer.slice(0, cursorLocation);
  const deletedText = typedBeforeCursor.slice(
    Math.max(0, typedBeforeCursor.length - numCharsToDelete),
  );
  // A backspace deletes a code point; numCharsToDelete counts UTF-16 units.
  let numBackspaces =
    [...deletedText].length + numCharsToDelete - deletedText.length;
  if (
    deletedText.length === numCharsToDelete &&
    valToInsert.startsWith(deletedText)
  ) {
    numBackspaces = 0;
    valToInsert = valToInsert.slice(deletedText.length);
  }

  const finalStringToInsert =
    "\b".repeat(numBackspaces) + valToInsert + moveCursor;

  logger.info("inserting", { length: finalStringToInsert.length });

  Shell.insert(
    finalStringToInsert,
    { insertionBuffer: buffer },
    state.figState.shellContext?.sessionId,
  );
  return {
    insertedChars: valToInsert.length,
    insertedCharsFull: finalStringToInsert.length,
  };
};

const insertString = (
  state: AutocompleteState,
  item: Suggestion,
  insertion: Insertion,
  isFullCompletion: boolean,
) => {
  const { command, updateVisibilityPostInsert, parserResult } = state;
  const { commandIndex } = parserResult;
  const rootCommand = command?.tokens[commandIndex]?.text || "";

  const sent = sendTextToTerminal(
    state,
    item,
    insertion,
    isFullCompletion,
    rootCommand,
  );
  if (!sent) return;

  if (isFullCompletion) {
    const suggestionName = makeArray(item.name)[0] || "";
    updateAutocompleteIndexFromUserInsert(rootCommand, suggestionName);
  }

  logger.info("Inserted string, updating visibility");
  updateVisibilityPostInsert(item, isFullCompletion);
};

const escapeName = (name: string, item: Suggestion, startsWord: boolean) => {
  const isFolder = item.type === "folder";
  // A spec's own "~" or "~/..." is meant to expand.
  if (!item.fromGenerator && name === "~") return name;
  // Bash and zsh expand "~" only when nothing up to the first "/" is quoted.
  if (!item.fromGenerator && name.startsWith("~/")) {
    return `~/${escapeInsertion(name.slice(2), isFolder)}`;
  }
  const isFileOrFolder = item.type === "file" || isFolder;
  // A path starting with "-" would be read as an option.
  const path =
    isFileOrFolder && startsWord && name.startsWith("-") ? `./${name}` : name;
  return escapeInsertion(path, isFolder);
};

const getFullInsertion = (
  item: Suggestion,
  searchTerm: string,
  fuzzySearch: boolean,
  preferVerboseSuggestions: boolean,
): Insertion => {
  if (item.type === "auto-execute") return { text: "\n" };
  const queryTerm = getQueryTermForSuggestion(item, searchTerm);

  const isFolder = item.type === "folder";
  const isFileOrFolder = item.type === "file" || isFolder;

  if (item.insertValue && !isFileOrFolder) {
    const { insertValue } = item;
    if (item.fromGenerator) {
      return {
        text: isSafeInsertValue(insertValue)
          ? insertValue
          : escapeInsertion(insertValue, false),
      };
    }
    // A history entry is the user's own text: kept as typed, marker included.
    if (item.type === "history") return { text: insertValue };
    return placeCursor(insertValue);
  }

  const match = getNameMatch(
    item,
    queryTerm,
    fuzzySearch,
    preferVerboseSuggestions,
  );
  if (!match) return { text: "" };
  const text = escapeName(match, item, queryTerm === searchTerm);
  if (!item.separatorToAdd || item.fromGenerator) return { text };
  const withSeparator = `${text}${item.separatorToAdd}`;
  return { text: withSeparator, cursor: withSeparator.length };
};

const makeInsertTextForItem =
  (get: StoreApi<AutocompleteState>["getState"]) =>
  (item: Suggestion, execute = false) => {
    const state = get();
    const {
      parserResult: { searchTerm },
      fuzzySearchEnabled,
      settings,
    } = state;
    const { text: fullText, cursor } = getFullInsertion(
      item,
      searchTerm,
      fuzzySearchEnabled,
      settings[SETTINGS.PREFER_VERBOSE_SUGGESTIONS] as boolean,
    );
    let text = fullText;

    if (execute && item.type !== "auto-execute") {
      text += "\n";
    }
    // Replace multiple newlines at the end of string with just one.
    text = text.replace(/\n+$/g, "\n");

    if (
      !text.endsWith("\n") &&
      item.shouldAddSpace &&
      (settings[SETTINGS.INSERT_SPACE_AUTOMATICALLY] ?? true)
    ) {
      text += " ";
    }

    return insertString(state, item, { text, cursor }, true);
  };

const makeInsertCommonPrefix =
  (get: StoreApi<AutocompleteState>["getState"]) => () => {
    const state = get();
    const {
      suggestions,
      selectedIndex,
      parserResult: { searchTerm },
      fuzzySearchEnabled,
      settings,
      insertTextForItem,
    } = state;
    const selectedItem = suggestions[selectedIndex];

    const queryTerm = getQueryTermForSuggestion(selectedItem, searchTerm);
    if (suggestions.length === 1) {
      return insertTextForItem(selectedItem);
    }

    let { type: itemType } = selectedItem;

    if (itemType === "auto-execute") {
      itemType = selectedItem.originalType;
    }

    if (itemType && ["special", "auto-execute"].includes(itemType)) {
      throw new InsertPrefixError(
        `Cannot insert common prefix for type ${itemType}`,
      );
    }

    const typeFilterItem = {
      ...selectedItem,
      type: itemType,
      name:
        selectedItem.type === "auto-execute" &&
        selectedItem.originalType === "folder"
          ? makeArray(selectedItem.name ?? []).map(ensureTrailingSlash)
          : selectedItem.name,
    };

    const sameTypeSuggestionNames = suggestions
      .filter((suggestion) => isMatchingType(suggestion, typeFilterItem))
      .map((suggestion) =>
        (makeArray(suggestion.name || [])[0] ?? "").toLowerCase(),
      )
      .filter((name) => name.startsWith(queryTerm.toLowerCase()));

    if (sameTypeSuggestionNames.length === 1) {
      if (selectedItem.type === "auto-execute") {
        throw new InsertPrefixError(`Cannot auto-execute using common prefix`);
      }
      return insertTextForItem(selectedItem);
    }

    const uncasedSharedPrefix = longestCommonPrefix(sameTypeSuggestionNames);
    const sharedPrefix = makeArray(selectedItem.name || [])[0].slice(
      0,
      uncasedSharedPrefix.length,
    );
    if (!sharedPrefix || sharedPrefix === queryTerm) {
      throw new InsertPrefixError("No remaining prefix to insert");
    }
    const text = escapeName(
      sharedPrefix,
      typeFilterItem,
      queryTerm === searchTerm,
    );
    if (
      text ===
      getFullInsertion(
        selectedItem,
        searchTerm,
        fuzzySearchEnabled,
        settings[SETTINGS.PREFER_VERBOSE_SUGGESTIONS] as boolean,
      ).text
    ) {
      if (selectedItem.type === "auto-execute") {
        throw new InsertPrefixError(`Cannot auto-execute using common prefix`);
      }
      return insertTextForItem(selectedItem);
    }
    return insertString(state, selectedItem, { text }, false);
  };

export const createInsertionState = (
  setNamed: NamedSetState<AutocompleteState>,
  get: StoreApi<AutocompleteState>["getState"],
) => ({
  insertCommonPrefix: makeInsertCommonPrefix(get),
  insertTextForItem: makeInsertTextForItem(get),
  updateVisibilityPostInsert: (
    suggestion: Suggestion,
    isFullCompletion: boolean,
  ) => {
    if (isFullCompletion) {
      setNamed("updateVisibilityPostInsert", {
        visibleState: Visibility.HIDDEN_BY_INSERTION,
        lastInsertedSuggestion: suggestion,
        justInserted: true,
      });
    } else {
      setNamed("updateVisibilityPostInsert", { justInserted: true });
    }
  },
});
