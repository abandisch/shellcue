export const denoTasks: Fig.Generator = {
  script: ["cat", "deno.json"],
  postProcess: (out) => out.split("\n").map((name) => ({ name })),
};
