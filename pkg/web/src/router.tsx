import { useToken } from "@/auth";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter } from "@tanstack/react-router";
import { useMemo, type ReactNode } from "react";
import { routeTree } from "./routeTree.gen";

export function getRouter() {
  return createRouter({
    routeTree,
    scrollRestoration: true,
    scrollToTopSelectors: ["[data-scroll-restoration-id=page]"],
    Wrap: Queries,
  });
}

/** An answer from the API won't change, so only try again without one. */
const retry = (failures: number, error: Error) => !("error" in error) && failures < 3;

function Queries({ children }: { children: ReactNode }) {
  // Each login starts afresh, so nobody sees what was loaded for somebody else
  const token = useToken();
  const queryClient = useMemo(
    () => new QueryClient({ defaultOptions: { queries: { retry } } }),
    // oxlint-disable-next-line react/exhaustive-deps
    [token]
  );
  return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}
