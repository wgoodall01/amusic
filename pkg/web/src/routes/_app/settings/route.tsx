import { queryGetMe } from "@/api_client/@tanstack/react-query.gen";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Page } from "@/page";
import { DotsThreeIcon, SlidersHorizontalIcon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link, Outlet } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/settings")({ component: Settings });

const tabClass =
  "-mb-px flex h-11 items-center border-b-2 border-transparent px-4 font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 data-[status=active]:border-primary data-[status=active]:text-foreground";

function Settings() {
  const admin = useQuery(queryGetMe()).data?.permission.admin;
  return (
    <Page title="Settings">
      <nav aria-label="Settings" className="flex items-center border-b">
        {admin && (
          <>
            <Link to="/settings/user" className={tabClass}>
              Users
            </Link>
            <Link to="/settings/api-key" className={tabClass}>
              API Keys
            </Link>
          </>
        )}
        <Link to="/settings/server" className={tabClass}>
          Server
        </Link>
        {admin && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon-lg"
                  className="ml-1"
                  aria-label="More settings"
                />
              }
            >
              <DotsThreeIcon weight="bold" className="size-6" />
            </DropdownMenuTrigger>
            <DropdownMenuContent className="w-60">
              <DropdownMenuItem render={<Link to="/settings/config" />}>
                <SlidersHorizontalIcon /> Advanced Configuration
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </nav>
      <Outlet />
    </Page>
  );
}
