# pkg/web

The web app: React, TanStack Start, Router and Query, built with Vite and Bun. It's an SPA that builds to
static files. There is no server rendering and no server code, so don't use TanStack's server functions.

## Layout

|                        |                                                                      |
| ---------------------- | -------------------------------------------------------------------- |
| `src/routes/`          | The pages. The file name is the address.                             |
| `src/routes/_app/`     | Pages that need a login. `_app.tsx` sends everyone else to `/login`. |
| `src/auth.ts`          | The session token: `useToken`, `setToken`, and logging out on a 401. |
| `src/form.tsx`         | Form fields and error messages.                                      |
| `src/router.tsx`       | Sets up the router, and a query cache for each login.                |
| `src/api_client/`      | Generated from the API's OpenAPI spec. Never edit it.                |
| `src/routeTree.gen.ts` | Generated from `src/routes`. Never edit it.                          |
| `e2e/`                 | Tests in a headless browser.                                         |

## Conventions

- Call the API only through `src/api_client`, with TanStack Query: `useQuery(queryGetMe())`, or
  `useMutation({ ...mutationCreateSession(), onSuccess })`. The client adds the token by itself.
- Requests go to `/api/...` on the same origin. Vite passes them on in development, and Caddy does in the
  container.
- If the client is missing something, change `pkg/api` and run `make codegen`. Both generated files are
  committed.
- A new page goes in `src/routes/_app/`, unless it has to work without a login.
- To log in or out, call `setToken`, and let the routes react to it. Don't navigate by hand.
- Import from `src` as `@/...`.
- Bun runs everything, and runs TypeScript as it is: write scripts in TypeScript, with Bun's own APIs.
  Don't add Node, `tsx` or a build step for them.
- There is no styling yet. Don't add any until asked. It will be shadcn/ui.

## Build and test

```sh
make dev        # with the API, on http://localhost:3000
make build-web  # build, to dist/client
make lint-web   # oxfmt, oxlint and tsc
make e2e        # the browser tests
```

- The browser tests start their own servers with no data, so they can run beside `make dev`. The `setup`
  project runs first and creates the user in `e2e/user.ts`, and `logIn(page)` logs in as them.
- The same tests run against the container, so don't depend on the development server.
- Find things by label, role or `data-testid`.
- There are no unit tests. Test what a person would see.
