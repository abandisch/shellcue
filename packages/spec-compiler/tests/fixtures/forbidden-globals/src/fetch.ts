const completionSpec: Fig.Spec = {
  name: "fetch",
  generateSpec: async () => {
    await fetch("https://example.invalid");
    return { name: "fetch" };
  },
};

export default completionSpec;
