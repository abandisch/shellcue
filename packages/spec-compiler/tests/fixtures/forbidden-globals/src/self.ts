const completionSpec: Fig.Spec = {
  name: "self",
  generateSpec: async () => {
    self.name = "x";
    return { name: "self" };
  },
};

export default completionSpec;
