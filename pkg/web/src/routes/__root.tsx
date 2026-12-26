import { Button } from "@/components/ui/button";
import styles from "@/styles.css?url";
import { createRootRoute, HeadContent, Link, Outlet, Scripts } from "@tanstack/react-router";
import { useEffect, type ReactNode } from "react";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      {
        name: "viewport",
        // Without a maximum, Safari zooms in on a text field with small text, and there'd be no way back out
        content:
          "width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover",
      },
      { title: "amusic" },
      // On a Home Screen, it opens without the browser around it
      { name: "apple-mobile-web-app-title", content: "amusic" },
      { name: "apple-mobile-web-app-capable", content: "yes" },
      { name: "mobile-web-app-capable", content: "yes" },
      // Dark text on the page's own white. "black-translucent" would have white text on it.
      { name: "apple-mobile-web-app-status-bar-style", content: "default" },
      { name: "theme-color", content: "#ffffff" },
      { name: "format-detection", content: "telephone=no" }, // Opus numbers aren't phone numbers
    ],
    links: [
      { rel: "stylesheet", href: styles },
      { rel: "manifest", href: "/manifest.json" },
      { rel: "icon", href: "/favicon.svg", type: "image/svg+xml" },
      { rel: "apple-touch-icon", href: "/icon-180.png", sizes: "180x180" },
    ],
  }),
  shellComponent: Shell,
  component: Root,
  notFoundComponent: NotFound,
});

/** Safari zooms by pinching whatever the viewport says, unless its own event for it is stopped. */
function Root() {
  useEffect(() => {
    const stop = (event: Event) => event.preventDefault();
    document.addEventListener("gesturestart", stop, { passive: false });
    return () => document.removeEventListener("gesturestart", stop);
  }, []);
  return <Outlet />;
}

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
