import { adminUserSearch, type UserInfo } from "@/api_client";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemTitle,
} from "@/components/ui/item";
import { Results, usePages } from "@/search";
import {
  InviteDialog,
  LinkDialog,
  linkName,
  PasswordDialog,
  permissionNames,
  StateBadge,
} from "@/users";
import { DotsThreeIcon, KeyIcon, LinkIcon, PlusIcon } from "@phosphor-icons/react";
import { createFileRoute, Link } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/settings/user")({ component: Users });

function Users() {
  const [inviting, setInviting] = useState(false);
  const users = usePages(["users"], (page, signal) =>
    adminUserSearch({ query: page, signal, throwOnError: true })
  );
  return (
    <>
      <Button onClick={() => setInviting(true)}>
        <PlusIcon data-icon="inline-start" /> Invite user
      </Button>
      <Results list={users}>
        {(records) => (
          <ItemGroup data-testid="users">
            {records.map((user) => (
              <UserItem key={user.id} user={user} />
            ))}
          </ItemGroup>
        )}
      </Results>
      <Dialog open={inviting} onOpenChange={setInviting}>
        {inviting && <InviteDialog close={() => setInviting(false)} />}
      </Dialog>
    </>
  );
}

function UserItem({ user }: { user: UserInfo }) {
  const [action, setAction] = useState<"password" | "link">();
  const close = () => setAction(undefined);
  return (
    <Item variant="outline" role="listitem" className="relative has-[a:hover]:bg-muted/50">
      <ItemContent>
        <ItemTitle className="text-base">
          <Link
            to="/settings/usr_{$user}"
            params={{ user: user.id.replace(/^usr_/, "") }}
            className="outline-none after:absolute after:inset-0 after:rounded-2xl focus-visible:after:ring-3 focus-visible:after:ring-ring/50"
          >
            {user.name}
          </Link>
          <StateBadge state={user.state} />
        </ItemTitle>
        <ItemDescription>
          {user.email} · {permissionNames(user.permission)}
        </ItemDescription>
      </ItemContent>
      <ItemActions className="relative">
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Button variant="ghost" size="icon-lg" aria-label={`Change ${user.name}`} />}
          >
            <DotsThreeIcon weight="bold" className="size-6" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem onClick={() => setAction("password")}>
              <KeyIcon /> Set password…
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={user.state === "disabled"}
              onClick={() => setAction("link")}
            >
              <LinkIcon /> {linkName(user)}…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </ItemActions>
      <Dialog open={action === "password"} onOpenChange={close}>
        {action === "password" && <PasswordDialog user={user} close={close} />}
      </Dialog>
      <Dialog open={action === "link"} onOpenChange={close}>
        {action === "link" && <LinkDialog user={user} close={close} />}
      </Dialog>
    </Item>
  );
}
