import { defineConfig, devices } from "@playwright/test";

// The production build against a stubbed service (tests/e2e/support).
// PW_PORT moves both, when another project's server holds the default.
const PORT = Number(process.env.PW_PORT ?? 4193);
const API_PORT = PORT + 1;

export default defineConfig({
  testDir: "tests/e2e",
  timeout: 30_000,
  use: { baseURL: `http://localhost:${PORT}` },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: [
    {
      command: "node tests/e2e/support/mock-api.mjs",
      url: `http://localhost:${API_PORT}/__health`,
      env: { MOCK_PORT: String(API_PORT) },
      reuseExistingServer: false,
    },
    {
      command: `pnpm run build && pnpm run preview --port ${PORT} --strictPort`,
      url: `http://localhost:${PORT}/signin`,
      env: { ESM_API_URL: `http://localhost:${API_PORT}` },
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
});
