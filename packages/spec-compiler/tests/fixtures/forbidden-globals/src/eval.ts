const completionSpec: Fig.Spec = {
  name: "eval",
  generateSpec: async () => {
    eval("1");
    return { name: "eval" };
  },
};

export default completionSpec;
