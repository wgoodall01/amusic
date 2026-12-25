import type { ReactNode } from "react";

/** A page beside the sidebar, or above it on a phone. */
export function Page({
  title,
  within,
  actions,
  children,
}: {
  title: string;
  /** What the page is part of. */
  within?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <main className="mx-auto w-full max-w-5xl space-y-6 p-4 md:p-8">
      <header className="flex items-end justify-between gap-4">
        <div>
          {within && <div className="mb-1 text-sm text-muted-foreground">{within}</div>}
          <h1 className="text-4xl">{title}</h1>
        </div>
        {actions}
      </header>
      {children}
    </main>
  );
}

/** A page without the sidebar, for before there's a login. */
export function Welcome({ children }: { children: ReactNode }) {
  return (
    <main className="grid min-h-dvh place-items-center bg-muted/50 p-6">
      <div className="w-full max-w-sm space-y-6">
        <p className="text-center font-heading text-5xl">amusic</p>
        {children}
      </div>
    </main>
  );
}
