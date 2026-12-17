const completionSpec: Fig.Spec = {
  name: "net",
  args: {
    name: "package",
    generators: {
      script: ["curl", "-s", "https://example.invalid/search"],
      splitOn: "\n",
    },
  },
};

export default completionSpec;
