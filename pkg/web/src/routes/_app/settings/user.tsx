import { adminUserSearch, type UserInfo } from "@/api_client";
import {
  mutationAdminConfigSet,
  queryAuthMetadataGet,
} from "@/api_client/@tanstack/react-query.gen";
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
import { RadioGroup } from "@/components/ui/radio-group";
import { Problem, RadioCard } from "@/form";
import { Results, usePages } from "@/search";
import {
  InviteDialog,
  LinkDialog,
  linkName,
  PasswordDialog,
  permissionNames,
  PinDialog,
  pinStatus,
  StateBadge,
  useHomeScreen,
} from "@/users";
import { DotsThreeIcon, KeyIcon, LinkIcon, NumpadIcon, PlusIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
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
      <LoginScreen />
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

function LoginScreen() {
  const metadata = useQuery(queryAuthMetadataGet());
  const queryClient = useQueryClient();
  const set = useMutation({
    ...mutationAdminConfigSet(),
    onSettled: () => queryClient.invalidateQueries(),
  });
  if (!metadata.data) return <Problem error={metadata.error} />;
  // What was asked for, until we know what came of it
  const chosen = set.isPending ? set.variables.body.value : metadata.data.login_screen;
  return (
    <section className="space-y-3">
      <h2 className="text-lg">Login Screen</h2>
      <RadioGroup
        aria-label="Login Screen"
        className="md:grid-cols-2"
        value={chosen}
        onValueChange={(value) =>
          set.mutate({ path: { id: "auth.login_screen" }, body: { value } })
        }
      >
        <RadioCard value="credentials">Email and password</RadioCard>
        <RadioCard value="home">
          Home screen
          <span className="block font-normal text-muted-foreground">
            People choose their name and type a PIN. Anyone who can reach this server sees the
            names.
          </span>
        </RadioCard>
      </RadioGroup>
      <Problem error={set.error} />
    </section>
  );
}

function UserItem({ user }: { user: UserInfo }) {
  const home = useHomeScreen();
  const [action, setAction] = useState<"password" | "link" | "pin">();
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
          {home && user.has_password && ` · ${pinStatus(user)}`}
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
            {home && (
              <DropdownMenuItem disabled={!user.has_password} onClick={() => setAction("pin")}>
                <NumpadIcon /> Set PIN…
              </DropdownMenuItem>
            )}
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
      <Dialog open={action === "pin"} onOpenChange={close}>
        {action === "pin" && <PinDialog user={user} close={close} />}
      </Dialog>
      <Dialog open={action === "link"} onOpenChange={close}>
        {action === "link" && <LinkDialog user={user} close={close} />}
      </Dialog>
    </Item>
  );
}
