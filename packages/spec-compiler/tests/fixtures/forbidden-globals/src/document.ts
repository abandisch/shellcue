const completionSpec: Fig.Spec = {
  name: "document",
  generateSpec: async () => {
    document.title = "x";
    return { name: "document" };
  },
};

export default completionSpec;
