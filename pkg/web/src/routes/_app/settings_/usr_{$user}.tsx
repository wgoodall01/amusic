import type { UserInfo } from "@/api_client";
import {
  mutationAdminUserSessionEnd,
  mutationAdminUserSessionEndAll,
  mutationAdminUserUpdate,
  queryAdminUserGet,
  queryAdminUserSessionList,
} from "@/api_client/@tanstack/react-query.gen";
import { AlertDialog } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Skeleton } from "@/components/ui/skeleton";
import { onSubmit, Problem, TextField } from "@/form";
import { kinds } from "@/kind";
import { Page, Section, Sections } from "@/page";
import { Sessions } from "@/sessions";
import {
  DeleteUserDialog,
  DisableDialog,
  LinkDialog,
  linkName,
  PasswordDialog,
  PermissionFields,
  PinDialog,
  pinStatus,
  StateBadge,
  useHomeScreen,
} from "@/users";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/settings_/usr_{$user}")({ component: UserPage });

function UserPage() {
  const id = `usr_${Route.useParams().user}`;
  const user = useQuery(queryAdminUserGet({ path: { id } }));
  const home = useHomeScreen();
  return (
    <Page
      kind={kinds.user}
      title={user.data?.name ?? "…"}
      within={
        <Link to="/settings/user" className="py-1 hover:text-foreground">
          All users
        </Link>
      }
      actions={user.data && <StateBadge state={user.data.state} />}
    >
      <Problem error={user.error} />
      {user.isPending && <Skeleton className="h-40 w-full rounded-2xl" />}
      {user.data && (
        <Sections>
          <Account key={user.data.id} user={user.data} />
          <Password user={user.data} />
          {home && user.data.has_password && <Pin user={user.data} />}
          <UserSessions id={id} />
          <Access user={user.data} />
        </Sections>
      )}
    </Page>
  );
}

function Account({ user }: { user: UserInfo }) {
  const [permission, setPermission] = useState(user.permission);
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationAdminUserUpdate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  return (
    <Section title="Account">
      <form
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) =>
          update.mutate({
            path: { id: user.id },
            body: { name: field("name"), email: field("email"), permission },
          })
        )}
      >
        <TextField label="Name" name="name" defaultValue={user.name} autoComplete="off" />
        <TextField
          label="Email"
          name="email"
          type="email"
          defaultValue={user.email}
          autoComplete="off"
        />
        <PermissionFields value={permission} onChange={setPermission} />
        <Problem error={update.error} />
        <div className="flex items-center gap-4">
          <Button type="submit" disabled={update.isPending}>
            Save
          </Button>
          {update.isSuccess && <p role="status">Saved.</p>}
        </div>
      </form>
    </Section>
  );
}

function Password({ user }: { user: UserInfo }) {
  const [action, setAction] = useState<"password" | "link">();
  const close = () => setAction(undefined);
  return (
    <Section title="Password">
      {!user.has_password && <p>{user.name} has no password, and can’t log in.</p>}
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" onClick={() => setAction("password")}>
          {user.has_password ? "Reset password…" : "Set password…"}
        </Button>
        {user.state !== "disabled" && (
          <Button variant="outline" onClick={() => setAction("link")}>
            {linkName(user)}…
          </Button>
        )}
      </div>
      <Dialog open={action === "password"} onOpenChange={close}>
        {action === "password" && <PasswordDialog user={user} close={close} />}
      </Dialog>
      <Dialog open={action === "link"} onOpenChange={close}>
        {action === "link" && <LinkDialog user={user} close={close} />}
      </Dialog>
    </Section>
  );
}

function Pin({ user }: { user: UserInfo }) {
  const [setting, setSetting] = useState(false);
  return (
    <Section title="PIN">
      <p>{pinStatus(user)}</p>
      <Button variant="outline" onClick={() => setSetting(true)}>
        Set PIN…
      </Button>
      <Dialog open={setting} onOpenChange={setSetting}>
        {setting && <PinDialog user={user} close={() => setSetting(false)} />}
      </Dialog>
    </Section>
  );
}

function UserSessions({ id }: { id: string }) {
  const queryClient = useQueryClient();
  const onSuccess = () => queryClient.invalidateQueries();
  const end = useMutation({ ...mutationAdminUserSessionEnd(), onSuccess });
  const endAll = useMutation({ ...mutationAdminUserSessionEndAll(), onSuccess });
  return (
    <Section title="Sessions">
      <Sessions
        sessions={useQuery(queryAdminUserSessionList({ path: { id } }))}
        end={(session) => end.mutate({ path: { user_id: id, id: session } })}
        endAll={() => endAll.mutate({ path: { id } })}
        ending={{
          isPending: end.isPending || endAll.isPending,
          error: end.error ?? endAll.error,
        }}
      />
    </Section>
  );
}

function Access({ user }: { user: UserInfo }) {
  const [action, setAction] = useState<"disable" | "delete">();
  const close = () => setAction(undefined);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const enable = useMutation({
    ...mutationAdminUserUpdate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  return (
    <Section title="Access">
      <div className="flex flex-wrap gap-2">
        {user.state === "disabled" ? (
          <Button
            variant="outline"
            disabled={enable.isPending}
            onClick={() => enable.mutate({ path: { id: user.id }, body: { disabled: false } })}
          >
            Enable
          </Button>
        ) : (
          <Button variant="outline" onClick={() => setAction("disable")}>
            Disable…
          </Button>
        )}
        <Button variant="destructive" onClick={() => setAction("delete")}>
          Delete…
        </Button>
      </div>
      <Problem error={enable.error} />
      <AlertDialog open={action === "disable"} onOpenChange={close}>
        {action === "disable" && <DisableDialog user={user} close={close} />}
      </AlertDialog>
      <AlertDialog open={action === "delete"} onOpenChange={close}>
        {action === "delete" && (
          <DeleteUserDialog
            user={user}
            close={close}
            onDeleted={async () => {
              await navigate({ to: "/settings/user" });
              await queryClient.invalidateQueries();
            }}
          />
        )}
      </AlertDialog>
    </Section>
  );
}
