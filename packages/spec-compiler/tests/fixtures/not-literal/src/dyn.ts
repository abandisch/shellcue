const bin = "ls";

const completionSpec: Fig.Spec = {
  name: "dyn",
  args: {
    name: "file",
    generators: {
      custom: async (tokens, executeShellCommand) => {
        const { stdout } = await executeShellCommand({
          command: bin,
          args: ["-1"],
        });
        return stdout.split("\n").map((name) => ({ name }));
      },
    },
  },
};

export default completionSpec;
