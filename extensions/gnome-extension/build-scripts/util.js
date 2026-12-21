import { execFile } from "node:child_process";
import { env, getuid } from "node:process";
import { promisify } from "node:util";

/** @constant @type {(file: string, args: string[]) => Promise<string>} */
const run = (() => {
  const aexecFile = promisify(execFile);
  return async (file, args) => {
    return (await aexecFile(file, args)).stdout.trim();
  };
})();

/** @public @async @function @param {{ directory: boolean }} options @returns {Promise<string>} */
export async function mktemp(options) {
  options = {
    directory: false,
    ...options,
  };

  // Arguments go straight to mktemp, never through a shell.
  const flags = options.directory ? ["--directory"] : [];

  if (env.XDG_RUNTIME_DIR !== undefined) {
    return run("mktemp", [
      ...flags,
      `${env.XDG_RUNTIME_DIR}/fig-gse-build-temp-XXXX`,
    ]);
  }

  try {
    return await run("mktemp", [
      ...flags,
      `/run/user/${getuid()}/fig-gse-build-temp-XXXX`,
    ]);
  } catch {
    return await run("mktemp", [...flags, "fig-gse-build-temp-XXXX"]);
  }
}
