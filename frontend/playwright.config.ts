import { defineConfig } from "@playwright/test";

export const site = "http://127.0.0.1:4173";
export const api = "http://127.0.0.1:4174";

export default defineConfig({
  testDir: "tests",
  use: { baseURL: site },
  webServer: [
    {
      command:
        process.env.VNAS_TEST_BUILD === "1"
          ? "pnpm exec vite build --outDir node_modules/.vite/unwrapped-test && pnpm exec vite preview --outDir node_modules/.vite/unwrapped-test --host 127.0.0.1 --port 4173 --strictPort"
          : "pnpm exec vite --host 127.0.0.1 --port 4173 --strictPort",
      env: { VITE_API_BASE_URL: api },
      url: site,
    },
    {
      cwd: "../backend",
      command:
        "cargo test --locked --release -p data_api browser_tests::playwright_server -- --ignored --exact",
      env: { VNAS_PLAYWRIGHT: "1" },
      url: api + "/health",
      timeout: 600_000,
      stdout: "ignore",
      stderr: "pipe",
    },
  ],
});
