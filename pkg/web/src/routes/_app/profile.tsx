import type { Me } from "@/api_client";
import {
  mutationMeSessionEnd,
  mutationMeSessionEndAll,
  mutationMePasswordSet,
  mutationMePinSet,
  mutationMeUpdate,
  queryMeGet,
  queryMeSessionList,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { onSubmit, Problem, TextField } from "@/form";
import { useLogOut } from "@/log_out";
import { Page, Section, Sections } from "@/page";
import { chosenPin, PinFields } from "@/pin";
import { Sessions } from "@/sessions";
import { EndSessions, permissionNames, useHomeScreen } from "@/users";
import { SignOutIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/profile")({ component: Profile });

function Profile() {
  const me = useQuery(queryMeGet());
  const home = useHomeScreen();

  return (
    <Page title="Profile" actions={<LogOut />}>
      <Problem error={me.error} />
      {me.data && (
        <Sections>
          <Account me={me.data} />
          <ChangePassword hasPin={home} />
          {home && <ChangePin admin={me.data.permission.admin} />}
          <MySessions />
        </Sections>
      )}
    </Page>
  );
}

function LogOut() {
  const logOut = useLogOut();
  return (
    <Button variant="outline" disabled={logOut.isPending} onClick={() => logOut.mutate({})}>
      <SignOutIcon data-icon="inline-start" /> Log out
    </Button>
  );
}

function Account({ me }: { me: Me }) {
  const [email, setEmail] = useState(me.email ?? "");
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationMeUpdate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  const newEmail = email.trim() !== me.email;
  return (
    <Section title="Account">
      <form
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) =>
          update.mutate({
            body: {
              name: field("name"),
              email,
              current_password: newEmail ? field("current") : null,
            },
          })
        )}
      >
        <TextField label="Name" name="name" defaultValue={me.name} autoComplete="name" />
        <TextField
          label="Email"
          name="email"
          type="email"
          autoComplete="username"
          value={email}
          onChange={(event) => setEmail(event.target.value)}
        />
        {newEmail && (
          <TextField
            label="Current password, to change your email"
            name="current"
            type="password"
            autoComplete="current-password"
          />
        )}
        <p>
          <span className="text-muted-foreground">Permissions: </span>
          {permissionNames(me.permission)}
        </p>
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

function ChangePassword({ hasPin }: { hasPin: boolean }) {
  const [changes, setChanges] = useState(0);
  const [mismatch, setMismatch] = useState(false);
  const change = useMutation({
    ...mutationMePasswordSet(),
    onSuccess: (_, { body }) => {
      if (body.end_sessions) setToken(); // This one ended too
      else setChanges((n) => n + 1);
    },
  });
  return (
    <Section title="Password">
      <form
        key={changes} // Empty again after a change
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) => {
          const same = field("new") === field("confirm");
          setMismatch(!same);
          if (same)
            change.mutate({
              body: {
                current_password: field("current"),
                new_password: field("new"),
                end_sessions: field("end_sessions") === "on",
              },
            });
        })}
      >
        <TextField
          label="Current password"
          name="current"
          type="password"
          autoComplete="current-password"
        />
        <TextField label="New password" name="new" type="password" autoComplete="new-password" />
        <TextField
          label="Confirm new password"
          name="confirm"
          type="password"
          autoComplete="new-password"
        />
        <EndSessions>Log me out everywhere, here too</EndSessions>
        {hasPin && <p className="text-sm text-muted-foreground">This also deletes your PIN.</p>}
        <Problem
          error={mismatch ? { error: "The new passwords aren’t the same." } : change.error}
        />
        <div className="flex items-center gap-4">
          <Button type="submit" disabled={change.isPending}>
            Change password
          </Button>
          {change.isSuccess && <p role="status">Your password has changed.</p>}
        </div>
      </form>
    </Section>
  );
}

function ChangePin({ admin }: { admin: boolean }) {
  const [changes, setChanges] = useState(0);
  const [mismatch, setMismatch] = useState(false);
  const change = useMutation({
    ...mutationMePinSet(),
    onSuccess: () => setChanges((n) => n + 1),
  });
  return (
    <Section title="PIN">
      <form
        key={changes} // Empty again after a change
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) => {
          const pin = chosenPin(field);
          setMismatch(pin === undefined);
          if (pin !== undefined)
            change.mutate({ body: { current_password: field("current"), pin } });
        })}
      >
        <TextField
          label="Current password, to change your PIN"
          name="current"
          type="password"
          autoComplete="current-password"
        />
        <PinFields none={admin ? undefined : "anyone can log in as me"} />
        <Problem error={mismatch ? { error: "The PINs aren’t the same." } : change.error} />
        <div className="flex items-center gap-4">
          <Button type="submit" disabled={change.isPending}>
            Change PIN
          </Button>
          {change.isSuccess && <p role="status">Your PIN has changed.</p>}
        </div>
      </form>
    </Section>
  );
}

function MySessions() {
  const queryClient = useQueryClient();
  // If this one ended, asking again finds out, and that logs us out
  const onSuccess = () => queryClient.invalidateQueries();
  const end = useMutation({ ...mutationMeSessionEnd(), onSuccess });
  const endAll = useMutation({ ...mutationMeSessionEndAll(), onSuccess });
  return (
    <Section title="Sessions">
      <Sessions
        sessions={useQuery(queryMeSessionList())}
        end={(id) => end.mutate({ path: { id } })}
        endAll={() => endAll.mutate({})}
        ending={{
          isPending: end.isPending || endAll.isPending,
          error: end.error ?? endAll.error,
        }}
      />
    </Section>
  );
}
