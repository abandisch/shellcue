import { withTimeout } from "@shellcue/shared/utils";
import { MOST_USED_SPECS } from "./constants.js";

export type SpecFileImport =
  | {
      default: Fig.Spec;
    }
  | {
      default: Fig.Subcommand;
      versions: Fig.VersionDiffMap;
    };

// TODO: this is a problem for diff-versioned specs
export async function importFromBundledSpecs<T = SpecFileImport>(
  name: string,
): Promise<T> {
  return withTimeout(
    20000,
    import(
      /* @vite-ignore */
      `spec://localhost/${name}.js`
    ),
  );
}

async function jsonFromBundledSpecs(path: string): Promise<unknown> {
  return fetch(`spec://localhost/${path}.json`).then((res) => res.json());
}

// TODO: cache this request using SWR strategy
let publicSpecsRequest:
  | Promise<{
      completions: Set<string>;
      diffVersionedSpecs: Set<string>;
    }>
  | undefined;

export function clearSpecIndex() {
  publicSpecsRequest = undefined;
}

const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

function parseSpecIndex(data: unknown): {
  completions: string[];
  diffVersionedCompletions: string[];
} {
  if (typeof data !== "object" || data === null || Array.isArray(data)) {
    throw new Error("Spec index is not an object");
  }
  const index = data as Record<string, unknown>;
  if (
    !isStringArray(index.completions) ||
    !isStringArray(index.diffVersionedCompletions)
  ) {
    throw new Error("Spec index lists must contain only strings");
  }
  return {
    completions: index.completions,
    diffVersionedCompletions: index.diffVersionedCompletions,
  };
}

const createPublicSpecsRequest = async () => {
  if (publicSpecsRequest === undefined) {
    publicSpecsRequest = jsonFromBundledSpecs("index")
      .then(parseSpecIndex)
      .then((index) => ({
        completions: new Set(index.completions),
        diffVersionedSpecs: new Set(index.diffVersionedCompletions),
      }))
      .catch(() => {
        publicSpecsRequest = undefined;
        return { completions: new Set(), diffVersionedSpecs: new Set() };
      });
  }
  return publicSpecsRequest;
};

export async function publicSpecExists(name: string): Promise<boolean> {
  const { completions } = await createPublicSpecsRequest();
  return completions.has(name);
}

export async function isDiffVersionedSpec(name: string): Promise<boolean> {
  const { diffVersionedSpecs } = await createPublicSpecsRequest();
  return diffVersionedSpecs.has(name);
}

export async function preloadSpecs(): Promise<SpecFileImport[]> {
  return Promise.all(
    MOST_USED_SPECS.map(async (name) => {
      // TODO: refactor everything to allow the correct diff-versioned specs to be loaded
      // too, now we are only loading the index
      if (await isDiffVersionedSpec(name)) {
        return importFromBundledSpecs(`${name}/index`);
      }
      return importFromBundledSpecs(name);
    }).map((promise) => promise.catch((e) => e)),
  );
}
