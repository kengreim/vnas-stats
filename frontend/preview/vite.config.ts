import { defineConfig } from "vite";
import solidPlugin from "@solidjs/vite-plugin";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  root: import.meta.dirname,
  envDir: false,
  // Keep the report snapshot cacheable across UI-only releases.
  build: {
    rolldownOptions: {
      output: {
        codeSplitting: { groups: [{ name: "reports", test: /reports\.json\?raw/ }] },
      },
    },
  },
  plugins: [solidPlugin(), tailwindcss()],
});
