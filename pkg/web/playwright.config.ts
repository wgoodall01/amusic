import { defineConfig } from "@playwright/test";

// Set BASE_URL to test something that is already running, such as the container.
const baseURL = process.env.BASE_URL;

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: { baseURL: baseURL ?? "http://localhost:3000" },
  webServer: baseURL
    ? undefined
    : {
        command: "make -C ../.. dev",
        // Through the proxy, so that it waits for both servers
        url: "http://localhost:3000/api/v1/version",
        reuseExistingServer: true,
        timeout: 300_000,
        gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
      },
});
