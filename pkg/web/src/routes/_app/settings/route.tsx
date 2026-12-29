import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Settings, Tab } from "@/settings";
import { DotsThreeIcon, ScrollIcon, SlidersHorizontalIcon } from "@phosphor-icons/react";
import { createFileRoute, Link, linkOptions } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/settings")({ component: ServerSettings });

function ServerSettings() {
  return (
    <Settings
      title="Server Settings"
      need="admin"
      tabs={
        <>
          <Tab link={linkOptions({ to: "/settings/user" })}>Users</Tab>
          <Tab link={linkOptions({ to: "/settings/api_key" })}>API Keys</Tab>
          <Tab link={linkOptions({ to: "/settings/media_player" })}>Media Players</Tab>
          <Tab link={linkOptions({ to: "/settings/server" })}>Server</Tab>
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
              <DropdownMenuItem render={<Link to="/settings/log" />}>
                <ScrollIcon /> Logs
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </>
      }
    />
  );
}
