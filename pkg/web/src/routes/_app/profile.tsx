import {
  mutationDeleteSession,
  mutationSetMyPassword,
  queryGetMe,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { onSubmit, Problem, TextField } from "@/form";
import { Page } from "@/page";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/profile")({ component: Profile });

function Profile() {
  const me = useQuery(queryGetMe());
  const navigate = useNavigate();
  const logOut = useMutation({
    ...mutationDeleteSession(),
    onSettled: async () => {
      await navigate({ to: "/library" }); // The next login, maybe somebody else's, doesn't start here
      setToken();
    },
  });
  const allowed = Object.entries(me.data?.permission ?? {}).filter(([, has]) => has);

  return (
    <Page
      title="Profile"
      actions={
        <Button variant="outline" disabled={logOut.isPending} onClick={() => logOut.mutate({})}>
          Log out
        </Button>
      }
    >
      <Problem error={me.error} />
      <Card>
        <CardHeader>
          <CardTitle>
            <h2 data-testid="me">{me.data?.name ?? "…"}</h2>
          </CardTitle>
          <CardDescription>
            {me.data?.permission.admin
              ? "Admin"
              : `Can ${allowed.map(([name]) => name).join(", ") || "do nothing yet"}`}
          </CardDescription>
        </CardHeader>
      </Card>
      <ChangePassword />
    </Page>
  );
}

function ChangePassword() {
  const [changes, setChanges] = useState(0);
  const change = useMutation({
    ...mutationSetMyPassword(),
    onSuccess: () => setChanges((n) => n + 1),
  });
  return (
    <Card>
      <CardHeader>
        <CardTitle>
          <h2>Password</h2>
        </CardTitle>
        <CardDescription>Changing it logs you out everywhere else.</CardDescription>
      </CardHeader>
      <CardContent>
        <form
          key={changes} // Empty again after a change
          className="max-w-sm space-y-4"
          onSubmit={onSubmit((field) =>
            change.mutate({
              body: { current_password: field("current"), new_password: field("new") },
            })
          )}
        >
          <TextField
            label="Current password"
            name="current"
            type="password"
            autoComplete="current-password"
          />
          <TextField label="New password" name="new" type="password" autoComplete="new-password" />
          <Problem error={change.error} />
          {change.isSuccess && <p role="status">Your password has changed.</p>}
          <Button type="submit" disabled={change.isPending}>
            Change password
          </Button>
        </form>
      </CardContent>
    </Card>
  );
}
