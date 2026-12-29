import { defineConfig } from "@hey-api/openapi-ts";

export default defineConfig({
  input: "../../target/openapi.json",
  output: "src/api_client",
  plugins: [
    {
      name: "@tanstack/react-query",

      // operationIds are already unique, so the names need no suffixes.
      mutationOptions: { name: "mutation{{name}}" },
      queryOptions: { name: "query{{name}}" },
    },
  ],
});
