const completionSpec: Fig.Spec = {
  name: "str",
  args: {
    name: "file",
    generators: {
      custom: async (tokens, run) => {
        const { stdout } = await run("ls -1");
        return stdout.split("\n").map((name) => ({ name }));
      },
    },
  },
};

export default completionSpec;
