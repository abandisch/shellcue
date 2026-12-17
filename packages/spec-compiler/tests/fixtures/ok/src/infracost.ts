import { clean } from "semver";

const completionSpec: Fig.Spec = {
  name: "infracost",
  args: {
    name: "version",
    generators: {
      script: ["cat", "VERSION"],
      postProcess: (out) => [{ name: clean(out) ?? out }],
    },
  },
};

export default completionSpec;
