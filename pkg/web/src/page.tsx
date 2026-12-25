import type { Kind } from "@/kind";
import type { ReactNode } from "react";

/** A page beside the sidebar, or above it on a phone. */
export function Page({
  kind,
  title,
  within,
  actions,
  children,
}: {
  /** For a page about one thing: what it is. */
  kind?: Kind;
  title: string;
  /** What the thing is part of. */
  within?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <main className="mx-auto w-full max-w-5xl space-y-6 p-4 md:p-8">
      <header className="flex items-end justify-between gap-4">
        <div>
          <h1 className="text-4xl">{title}</h1>
          {(kind || within) && (
            <div className="mt-1 flex flex-wrap items-start gap-x-4 text-sm text-muted-foreground">
              {kind && (
                // As in the sidebar, a full icon in this color is where we are
                <p className="flex items-center gap-1.5 py-1 font-medium text-primary">
                  <kind.icon weight="fill" className="size-5" />
                  {kind.label}
                </p>
              )}
              {within && <div>{within}</div>}
            </div>
          )}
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
