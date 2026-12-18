const completionSpec: Fig.Spec = {
  name: "eventsource",
  generateSpec: async () => {
    new EventSource("https://example.invalid");
    return { name: "eventsource" };
  },
};

export default completionSpec;
