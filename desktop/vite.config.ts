import { defineConfig } from "vitest/config";

export default defineConfig({
  envDir: false,
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
  test: { environment: "jsdom", passWithNoTests: true },
});
