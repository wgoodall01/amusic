import { useAboveKeyboard } from "@/keyboard";
import { ScrollFade } from "@/components/scroll_fade";
import type { Kind } from "@/kind";
import { type ReactNode, useEffect } from "react";

/** A page beside the sidebar, or above it on a phone. */
export function Page({
  kind,
  title,
  hideTitle,
  within,
  actions,
  children,
}: {
  /** For a page about one thing: what it is. */
  kind?: Kind;
  title: string;
  /** Where the sidebar says enough. Only screen readers get the title then. */
  hideTitle?: boolean;
  /** What the thing has to do with, on the same line, which scrolls if there's no room. */
  within?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <main className="mx-auto w-full max-w-5xl space-y-6 p-4 md:p-8">
      {hideTitle ? (
        <h1 className="sr-only">{title}</h1>
      ) : (
        // A long title wraps beside the actions. Only where it's narrow do they go under it
        <div className="@container">
          <header className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 @lg:flex-nowrap">
            <div className="min-w-0">
              <h1 className={kind ? "font-display text-4xl font-normal" : "text-3xl/10"}>
                {title}
              </h1>
              {(kind || within) && (
                // A long one doesn't push the actions away, unless there's little room anyway
                <ScrollFade axis="x" className="mt-1 max-w-xl no-scrollbar">
                  <div className="flex items-center gap-1.5 text-sm whitespace-nowrap text-muted-foreground">
                    {kind && (
                      // As in the sidebar, a full icon in this color is where we are
                      <p className="flex items-center gap-1.5 py-1 font-medium text-primary">
                        <kind.icon weight="fill" className="size-5" />
                        {kind.label}
                      </p>
                    )}
                    {kind && within && <span aria-hidden>·</span>}
                    {within}
                  </div>
                </ScrollFade>
              )}
            </div>
            {/* As high as the title's letters, which start below the top of their line */}
            {actions && <div className="mt-2.5 ml-auto shrink-0">{actions}</div>}
          </header>
        </div>
      )}
      {children}
    </main>
  );
}

/** One of several parts of a page about the app, with a line between them. */
export function Section({
  title,
  description,
  action,
  children,
}: {
  title: string;
  description?: string;
  /** To the right of the title. */
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-4 not-first:border-t not-first:pt-6">
      <div className="flex items-center justify-between gap-4">
        <div className="space-y-1">
          <h2 className="text-lg">{title}</h2>
          {description && (
            <p className="max-w-prose text-sm text-muted-foreground">{description}</p>
          )}
        </div>
        {action}
      </div>
      {children}
    </section>
  );
}

/** What `Section`s go in. */
export function Sections({ children }: { children: ReactNode }) {
  return <div className="space-y-6">{children}</div>;
}

/** A page without the sidebar, for before there's a login. */
export function Welcome(props: { wide?: boolean; logo?: boolean; children?: ReactNode }) {
  const { wide, logo = true, children } = props;
  const area = useAboveKeyboard();
  const height = area?.height;
  useEffect(() => {
    // If it doesn't all fit, what's being typed has to be in sight
    if (height) document.activeElement?.scrollIntoView({ block: "center" });
  }, [height]);
  return (
    <div className="min-h-dvh bg-muted/50">
      <main
        style={area}
        className={`grid place-items-center p-6 ${area ? "fixed inset-x-0 overflow-y-auto overscroll-contain py-3" : "min-h-dvh"}`}
      >
        <div className={`w-full space-y-6 ${wide ? "max-w-2xl" : "max-w-sm"}`}>
          {logo && <p className="text-center font-display text-5xl">amusic</p>}
          {children}
        </div>
      </main>
    </div>
  );
}
