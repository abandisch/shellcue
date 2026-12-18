import { makeArray } from "@shellcue/shared/utils";
import { Suggestion } from "@shellcue/shared/internal";
import { SETTINGS, getSetting } from "@shellcue/api-bindings-wrappers";

// { command: { commandParam: count/lastUsedDate } }
// e.g. git: { add: 2, push: 4 }
type Index = Record<string, Record<string, number>>;

const frequencyIndex: Index = JSON.parse(
  localStorage.getItem("term_frequency_index_fig_only") || "{}",
);
const recencyIndex: Index = JSON.parse(
  localStorage.getItem("term_frequency_index_fig_only_recency") || "{}",
);

// Bounds what is kept about inserted names; the least recently used go first.
export const MAX_INDEXED_COMMANDS = 100;
export const MAX_INDEXED_NAMES = 100;

// A loop, not a spread: a large stored index would exceed the argument limit.
const lastUsed = (cmd: string) => {
  let latest = 0;
  for (const used of Object.values(recencyIndex[cmd] || {})) {
    if (used > latest) latest = used;
  }
  return latest;
};

const capIndexes = (cmd: string) => {
  const names = Object.keys(recencyIndex[cmd]);
  if (names.length > MAX_INDEXED_NAMES) {
    names
      .sort((a, b) => recencyIndex[cmd][b] - recencyIndex[cmd][a])
      .slice(MAX_INDEXED_NAMES)
      .forEach((name) => {
        delete recencyIndex[cmd][name];
        delete frequencyIndex[cmd][name];
      });
  }
  const cmds = Object.keys(recencyIndex);
  if (cmds.length > MAX_INDEXED_COMMANDS) {
    cmds
      .sort((a, b) => lastUsed(b) - lastUsed(a))
      .slice(MAX_INDEXED_COMMANDS)
      .forEach((old) => {
        delete recencyIndex[old];
        delete frequencyIndex[old];
      });
  }
};

// This function is called every time a user does an autocomplete command
export const updateAutocompleteIndexFromUserInsert = (
  cmd: string,
  param: string,
) => {
  if (param.includes("↪")) return;

  const frequencyIndexCmd = frequencyIndex[cmd] || {};
  const recencyIndexCmd = recencyIndex[cmd] || {};

  frequencyIndex[cmd] = {
    ...frequencyIndexCmd,
    [param]: (frequencyIndexCmd[param] || 0) + 1,
  };

  recencyIndex[cmd] = {
    ...recencyIndexCmd,
    [param]: Date.now(),
  };
  capIndexes(cmd);

  // Update frequency index
  localStorage.setItem(
    "term_frequency_index_fig_only",
    JSON.stringify(frequencyIndex),
  );

  // Update recency index
  localStorage.setItem(
    "term_frequency_index_fig_only_recency",
    JSON.stringify(recencyIndex),
  );
};

export const updatePriorities = (suggestions: Suggestion[], cmd: string) => {
  let idxToUse;

  // Default setting for autocomplete.sortMethod is "recency".
  try {
    if (getSetting(SETTINGS.SORT_METHOD) !== "alphabetical") {
      idxToUse = recencyIndex;
    }
  } catch (_err) {
    idxToUse = recencyIndex;
  }

  const cmdRecency = idxToUse && idxToUse[cmd];

  return suggestions.map((suggestion) => {
    const name = makeArray(suggestion.name)[0] || "";
    const recency = name !== "../" && cmdRecency && cmdRecency[name];
    const recencyBoost = recency ? recency / 10000000000000 : 0;

    let priority = suggestion.priority || 50;
    if (suggestion.type !== "auto-execute") {
      priority = Math.max(Math.min(100, priority), 0);
    }

    if (recency && priority >= 50 && priority <= 75) {
      priority = 75 + recencyBoost;
    } else {
      priority += recencyBoost;
    }
    return { ...suggestion, priority };
  });
};
