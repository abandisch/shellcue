const completionSpec: Fig.Spec = {
  name: "websocket",
  generateSpec: async () => {
    new WebSocket("wss://example.invalid");
    return { name: "websocket" };
  },
};

export default completionSpec;
