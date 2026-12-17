const base = ["ls", "-1"];

const completionSpec: Fig.Spec = {
  name: "fn",
  args: {
    name: "file",
    generators: {
      script: () => base,
      splitOn: "\n",
    },
  },
};

export default completionSpec;
