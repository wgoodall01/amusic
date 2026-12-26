import { queryMeGet } from "@/api_client/@tanstack/react-query.gen";
import { ScrollFade } from "@/components/scroll_fade";
import { Problem } from "@/form";
import { Page } from "@/page";
import { useQuery } from "@tanstack/react-query";
import { Link, Outlet, useLocation, type LinkProps } from "@tanstack/react-router";
import { useEffect, useRef, type ReactNode } from "react";

/** What the user may do. Undefined until we know. An admin has all the others too. */
export const usePermission = () => useQuery(queryMeGet()).data?.permission;

/** The settings of the server, or of a library: tabs, and the page of one of them. */
export function Settings(props: { title: string; need: "admin" | "write"; tabs: ReactNode }) {
  const { title, need, tabs } = props;
  const me = useQuery(queryMeGet());
  const allowed = me.data?.permission[need];
  const nav = useRef<HTMLElement>(null);
  const path = useLocation({ select: (at) => at.pathname });
  useEffect(() => {
    const current = nav.current?.querySelector("[data-status=active]");
    current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [path, allowed]);
  return (
    <Page title={title}>
      <Problem error={me.error} />
      {allowed === false && (
        <Problem
          error={{
            error:
              need === "admin"
                ? "Only an admin can change these."
                : "You don’t have permission to change this library.",
          }}
        />
      )}
      {allowed && (
        <>
          <nav ref={nav} aria-label={title} className="border-b">
            <ScrollFade axis="x" className="-mb-px no-scrollbar">
              <div className="flex items-center">{tabs}</div>
            </ScrollFade>
          </nav>
          <Outlet />
        </>
      )}
    </Page>
  );
}

export function Tab({ link, children }: { link: LinkProps; children: string }) {
  return (
    <Link
      {...link}
      className="flex h-11 scroll-mx-8 items-center border-b-2 border-transparent px-4 font-medium whitespace-nowrap text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-inset focus-visible:ring-ring/50 data-[status=active]:border-primary data-[status=active]:text-foreground"
    >
      {children}
    </Link>
  );
}
