const completionSpec: Fig.Spec = {
  name: "xhr",
  generateSpec: async () => {
    new XMLHttpRequest();
    return { name: "xhr" };
  },
};

export default completionSpec;
