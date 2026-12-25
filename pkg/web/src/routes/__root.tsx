import { Button } from "@/components/ui/button";
import styles from "@/styles.css?url";
import { createRootRoute, HeadContent, Link, Outlet, Scripts } from "@tanstack/react-router";
import type { ReactNode } from "react";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" },
      { title: "amusic" },
    ],
    links: [{ rel: "stylesheet", href: styles }],
  }),
  shellComponent: Shell,
  component: Outlet,
  notFoundComponent: NotFound,
});

function NotFound() {
  return (
    <main className="grid min-h-dvh place-items-center">
      <div className="space-y-4 text-center">
        <h1 className="text-3xl">There is no such page.</h1>
        <Button variant="outline" nativeButton={false} render={<Link to="/library" />}>
          Go to your libraries
        </Button>
      </div>
    </main>
  );
}

function Shell({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        <HeadContent />
      </head>
      <body>
        {children}
        <Scripts />
      </body>
    </html>
  );
}
