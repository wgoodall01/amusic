import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import tailwindcss from "@tailwindcss/vite";
import viteReact from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [
    // No server rendering: the build is static files in dist/client, where every page is index.html.
    tanstackStart({ spa: { enabled: true, prerender: { outputPath: "/index.html" } } }),
    viteReact(),
    tailwindcss(),
  ],

  resolve: { tsconfigPaths: true },

  // The browser tests have their own, to run beside `make dev`
  cacheDir: process.env.VITE_CACHE_DIR,

  server: {
    port: 3000,
    strictPort: true,
    // The API has the same origin as the web app, as it does in the container.
    // With xfwd, it says who is asking, as Caddy does.
    proxy: { "/api": { target: process.env.API_URL ?? "http://localhost:8000", xfwd: true } },
  },
});
