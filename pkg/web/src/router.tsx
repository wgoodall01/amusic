import { useToken } from "@/auth";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter } from "@tanstack/react-router";
import { useMemo, type ReactNode } from "react";
import { routeTree } from "./routeTree.gen";

export function getRouter() {
  return createRouter({ routeTree, scrollRestoration: true, Wrap: Queries });
}

function Queries({ children }: { children: ReactNode }) {
  // Each login starts afresh, so nobody sees what was loaded for somebody else
  const token = useToken();
  // oxlint-disable-next-line react/exhaustive-deps
  const queryClient = useMemo(() => new QueryClient(), [token]);
  return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}
