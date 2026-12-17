const completionSpec: Fig.Spec = {
  name: "window",
  generateSpec: async () => {
    window.location.reload();
    return { name: "window" };
  },
};

export default completionSpec;
