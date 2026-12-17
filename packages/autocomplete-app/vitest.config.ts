import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "node",
    setupFiles: [
      fileURLToPath(
        new URL("../../vitest.browser-globals.ts", import.meta.url),
      ),
    ],
  },
});
