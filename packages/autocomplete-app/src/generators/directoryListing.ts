// The filepaths and folders generators run `ls -1ApL` and split its output on line breaks.
const LISTING_FLAGS = /^-[ALp]*1[ALp]*$/;

const isDirectoryListing = ({ command, args }: Fig.ExecuteCommandInput) =>
  command === "ls" && args.length === 1 && LISTING_FLAGS.test(args[0]);

// NUL cannot occur in a name, so this listing cannot be split into made-up names.
const NAMES_COMMAND = {
  command: "find",
  args: ["-L", ".", "-mindepth", "1", "-maxdepth", "1", "-print0"],
};

// A line of the listing is kept only if it is a whole name: a name with a line break yields nothing.
export const keepWholeNames = (listing: string, names: string): string => {
  const real = new Set(
    names
      .split("\0")
      .filter((path) => path.startsWith("./"))
      .map((path) => path.slice(2)),
  );
  const lines = listing.split("\n").filter((line) => {
    const name = line.endsWith("/") ? line.slice(0, -1) : line;
    return name !== "" && !/[\n\r]/.test(name) && real.has(name);
  });
  return [...new Set(lines)].join("\n");
};

export const withWholeNameListing =
  (execute: Fig.ExecuteCommandFunction): Fig.ExecuteCommandFunction =>
  async (input) => {
    if (!isDirectoryListing(input)) return execute(input);
    const [listing, names] = await Promise.all([
      execute(input),
      execute({ ...input, ...NAMES_COMMAND }),
    ]);
    return { ...listing, stdout: keepWholeNames(listing.stdout, names.stdout) };
  };
