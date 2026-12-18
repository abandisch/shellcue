const completionSpec: Fig.Spec = {
  name: "function",
  generateSpec: async () => {
    new Function("return 1")();
    return { name: "function" };
  },
};

export default completionSpec;
