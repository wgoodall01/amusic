import { defineConfig } from "@playwright/test";

// Set BASE_URL to test something that is already running, such as the container. It has to be
// new, without users.
const baseURL = process.env.BASE_URL;

// Otherwise, this starts servers of its own, with no data, beside those of `make dev`.
const web = "http://localhost:3100";
const api = "http://127.0.0.1:8100";
const data = "../../target/e2e";

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: { baseURL: baseURL ?? web },
  projects: [
    { name: "setup", testMatch: "setup.spec.ts" },
    {
      name: "app",
      testIgnore: ["setup.spec.ts", "home_screen.spec.ts"],
      dependencies: ["setup"],
    },
    { name: "home_screen", testMatch: "home_screen.spec.ts", dependencies: ["app"] },
  ],
  webServer: baseURL
    ? undefined
    : [
        {
          command:
            `rm -rf ${data} && mkdir -p ${data}/app ${data}/media && ` +
            `cargo run -- --app-dir ${data}/app --media-root ${data}/media --listen ${new URL(api).host} ` +
            "--config media_player.sonos.discovery=false",
          url: `${api}/api/v1/version`,
          timeout: 300_000,
          gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
        },
        {
          command: `bun run dev --port ${new URL(web).port} --bypass-lock`,
          env: { API_URL: api, VITE_CACHE_DIR: "node_modules/.vite-e2e" },
          url: web,
          gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
        },
      ],
});
