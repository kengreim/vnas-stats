import { defineConfig } from "@playwright/test";

export const site = "http://127.0.0.1:4175";

export default defineConfig({
  testDir: ".",
  outputDir: "./test-results",
  use: { baseURL: site },
  webServer: {
    command:
      "pnpm exec vite preview --config vite.config.ts --host 127.0.0.1 --port 4175 --strictPort",
    url: site,
  },
});
