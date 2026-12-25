import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [
    // No server rendering: the build is static files in dist/client, where every page is index.html.
    tanstackStart({ spa: { enabled: true, prerender: { outputPath: "/index.html" } } }),
    viteReact(),
  ],

  resolve: { tsconfigPaths: true },

  server: {
    port: 3000,
    strictPort: true,
    // The API has the same origin as the web app, as it does in the container.
    proxy: { "/api": process.env.API_URL ?? "http://localhost:8000" },
  },
});
