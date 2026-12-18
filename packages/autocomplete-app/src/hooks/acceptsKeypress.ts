// A pressed key acts only on the session the popup is showing suggestions for.
export const acceptsKeypress = (
  keySessionId: string | undefined,
  shownSessionId: string | undefined,
  suggestionCount: number,
): boolean =>
  Boolean(shownSessionId) &&
  keySessionId === shownSessionId &&
  suggestionCount > 0;
