import { queryGetMe } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { Page } from "@/page";
import { useQuery } from "@tanstack/react-query";
import { Link, Outlet, type LinkProps } from "@tanstack/react-router";
import type { ReactNode } from "react";

/** Whether the user is an admin. Undefined until we know. */
export const useAdmin = () => useQuery(queryGetMe()).data?.permission.admin;

/** The settings of the server, or of a library: tabs, and the page of one of them. */
export function Settings({ title, tabs }: { title: string; tabs: ReactNode }) {
  const me = useQuery(queryGetMe());
  return (
    <Page title={title}>
      <Problem error={me.error} />
      {me.data && !me.data.permission.admin && (
        <Problem error={{ error: "Only an admin can change these." }} />
      )}
      {me.data?.permission.admin && (
        <>
          <nav aria-label={title} className="flex items-center border-b">
            {tabs}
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
      className="-mb-px flex h-11 items-center border-b-2 border-transparent px-4 font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 data-[status=active]:border-primary data-[status=active]:text-foreground"
    >
      {children}
    </Link>
  );
}
