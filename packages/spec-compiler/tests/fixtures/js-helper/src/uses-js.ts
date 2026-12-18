import { load } from "./helper.js";

const completionSpec: Fig.Spec = {
  name: "uses-js",
  generateSpec: async () => {
    await load();
    return { name: "uses-js" };
  },
};

export default completionSpec;
