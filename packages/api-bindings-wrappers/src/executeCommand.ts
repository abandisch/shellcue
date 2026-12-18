/**
 * NOTE: this is intended to be separate because executeCommand
 * will often be mocked during testing of functions that call it.
 * If it gets bundled in the same file as the functions that call it
 * vitest is not able to mock it (because of esm restrictions).
 */
import { withTimeout } from "@shellcue/shared/utils";
import { Process } from "@shellcue/api-bindings";
import logger from "loglevel";

export const cleanOutput = (output: string) =>
  output
    .replace(/\r\n/g, "\n") // Replace carriage returns with just a normal return
    .replace(/\x1b\[\?25h/g, "") // removes cursor character if present
    .replace(/^\n+/, "") // strips new lines from start of output
    .replace(/\n+$/, ""); // strips new lines from end of output

export const executeCommandTimeout = async (
  input: Fig.ExecuteCommandInput,
  timeout = 5000,
): Promise<Fig.ExecuteCommandOutput> => {
  // Logs name the program only: arguments and output can carry typed text and file names.
  const program = input.command;
  try {
    logger.info(`About to run '${program}'`);
    const start = performance.now();
    const result = await withTimeout(
      Math.max(timeout, input.timeout ?? 0),
      Process.run({
        executable: input.command,
        args: input.args,
        environment: input.env,
        workingDirectory: input.cwd,
        terminalSessionId: window.globalTerminalSessionId,
        timeout: input.timeout,
      }),
    );
    const end = performance.now();
    logger.info(`Ran '${program}'`, {
      exitCode: result.exitCode,
      stdoutLength: result.stdout.length,
      time: end - start,
    });

    const cleanStdout = cleanOutput(result.stdout);
    const cleanStderr = cleanOutput(result.stderr);

    if (result.exitCode !== 0) {
      logger.warn(`'${program}' exited with exit code ${result.exitCode}`);
    }
    return {
      status: result.exitCode,
      stdout: cleanStdout,
      stderr: cleanStderr,
    };
  } catch (err) {
    logger.error(`Error running '${program}'`);
    throw err;
  }
};
