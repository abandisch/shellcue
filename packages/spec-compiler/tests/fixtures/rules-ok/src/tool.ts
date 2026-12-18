const listFiles: Fig.Generator = {
  script: ["ls", "-1"],
  splitOn: "\n",
};

const completionSpec: Fig.Spec = {
  name: "tool",
  description:
    "Downloads with curl or fetch(url), like window.document, eval or import(x)",
  subcommands: [
    {
      name: "show",
      description: `Run curl ${"-s"} and fetch(${"url"})`,
      args: { name: "file", generators: listFiles },
    },
    {
      name: "branch",
      args: {
        name: "branch",
        generators: {
          script: (tokens) => {
            if (tokens.includes("--all")) {
              return [
                "git",
                "--no-optional-locks",
                "branch",
                "-a",
                "--no-color",
                "--sort=-committerdate",
              ];
            }
            return ["git", "branch", "--no-color"];
          },
          postProcess: (out) =>
            out
              .split("\n")
              .filter((line) => !/"curl"|fetch\(/.test(line))
              .map((name) => ({ name: name.replace(/^[*+]\s*/, "") })),
        },
      },
    },
    {
      name: "run",
      args: {
        name: "script",
        generators: {
          custom: async (tokens, executeShellCommand) => {
            const { stdout } = await executeShellCommand({
              command: "bash",
              args: [
                "-c",
                "until [[ -f package.json ]] || [[ $PWD = '/' ]]; do cd ..; done; cat package.json",
              ],
            });
            const scripts = JSON.parse(stdout).scripts ?? {};
            return Object.keys(scripts).map((name) => ({ name }));
          },
        },
      },
    },
  ],
};

export default completionSpec;
