const completionSpec: Fig.Spec = {
  name: "globalthis",
  generateSpec: async () => {
    globalThis.name = "x";
    return { name: "globalthis" };
  },
};

export default completionSpec;
