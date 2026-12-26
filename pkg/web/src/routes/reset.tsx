import type { PasswordResetInfo } from "@/api_client";
import {
  mutationAuthPasswordResetComplete,
  queryAuthPasswordResetGet,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { onSubmit, Problem, TextField } from "@/form";
import { Welcome } from "@/page";
import { EndSessions } from "@/users";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/reset")({
  validateSearch: (search): { code: string } => ({ code: String(search.code ?? "") }),
  component: Reset,
});

/** Where the link for an invitation or a forgotten password leads. It works with or without a login. */
function Reset() {
  const { code } = Route.useSearch();
  const reset = useQuery({
    ...queryAuthPasswordResetGet({ query: { code } }),
    retry: false,
    refetchOnWindowFocus: false, // It's gone once it's used
  });
  return (
    <Welcome>
      <Problem error={reset.error} />
      {reset.data && <ResetForm code={code} reset={reset.data} />}
    </Welcome>
  );
}

function ResetForm({ code, reset }: { code: string; reset: PasswordResetInfo }) {
  const invite = reset.kind === "invite";
  const [mismatch, setMismatch] = useState(false);
  const navigate = useNavigate();
  const complete = useMutation({
    ...mutationAuthPasswordResetComplete(),
    onSuccess: async () => {
      setToken(); // Whoever was logged in here, it's this user's turn
      await navigate({ to: "/login" });
    },
  });
  return (
    <Card>
      <CardHeader>
        <CardTitle>
          <h1>{invite ? `Welcome, ${reset.name}` : "Reset your password"}</h1>
        </CardTitle>
        <CardDescription>You log in as {reset.email}</CardDescription>
      </CardHeader>
      <CardContent>
        <form
          className="space-y-4"
          onSubmit={onSubmit((field) => {
            const same = field("password") === field("confirm");
            setMismatch(!same);
            if (same)
              complete.mutate({
                body: {
                  code,
                  name: invite ? field("name") : null,
                  password: field("password"),
                  end_sessions: invite || field("end_sessions") === "on",
                },
              });
          })}
        >
          {/* So that the browser saves the password with the right one */}
          <input type="hidden" name="email" autoComplete="username" value={reset.email} readOnly />
          {invite && (
            <TextField label="Name" name="name" defaultValue={reset.name} autoComplete="name" />
          )}
          <TextField label="Password" name="password" type="password" autoComplete="new-password" />
          <TextField
            label="Confirm password"
            name="confirm"
            type="password"
            autoComplete="new-password"
          />
          {!invite && <EndSessions>Log me out everywhere</EndSessions>}
          <Problem
            error={mismatch ? { error: "The passwords aren’t the same." } : complete.error}
          />
          <Button type="submit" className="w-full" disabled={complete.isPending}>
            {invite ? "Create account" : "Reset password"}
          </Button>
        </form>
      </CardContent>
    </Card>
  );
}
