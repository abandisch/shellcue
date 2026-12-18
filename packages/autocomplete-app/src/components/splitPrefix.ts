// Plain text, never a pattern: names come from specs and the file system.
export const splitPrefix = (
  text: string,
  prefix: string,
): [string, string] | null => {
  const head = text.slice(0, prefix.length);
  if (head.toLowerCase() !== prefix.toLowerCase()) {
    return null;
  }
  return [head, text.slice(prefix.length)];
};
