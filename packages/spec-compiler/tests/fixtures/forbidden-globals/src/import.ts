const completionSpec: Fig.Spec = {
  name: "import",
  generateSpec: async () => {
    const name = "./x";
    await import(name);
    return { name: "import" };
  },
};

export default completionSpec;
