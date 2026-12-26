import {
  mutationAuthSessionCreate,
  queryAuthMetadataGet,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken, useToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { onSubmit, Problem, TextField } from "@/form";
import { Welcome } from "@/page";
import { safeReturnTo } from "@/return_to";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, Navigate, useRouter } from "@tanstack/react-router";
import { useEffect } from "react";

export const Route = createFileRoute("/login")({
  validateSearch: (search): { returnTo?: string } => ({ returnTo: safeReturnTo(search.returnTo) }),
  component: Login,
});

function Login() {
  const { returnTo } = Route.useSearch();
  const token = useToken();
  const metadata = useQuery(queryAuthMetadataGet());
  const logIn = useMutation({
    ...mutationAuthSessionCreate(),
    onSuccess: (session) => setToken(session.token),
  });
  if (token) return <Return to={returnTo ?? "/"} />;
  if (metadata.data?.needs_first_time_setup) return <Navigate to="/setup" replace />;

  return (
    <Welcome>
      <Card>
        <CardHeader>
          <CardTitle>
            <h1>Log in</h1>
          </CardTitle>
        </CardHeader>
        <CardContent>
          <form
            className="space-y-4"
            onSubmit={onSubmit((field) =>
              logIn.mutate({ body: { email: field("email"), password: field("password") } })
            )}
          >
            <TextField label="Email" name="email" type="email" autoComplete="username" />
            <TextField
              label="Password"
              name="password"
              type="password"
              autoComplete="current-password"
            />
            <Problem error={logIn.error} />
            <Button type="submit" className="w-full" disabled={logIn.isPending}>
              Log in
            </Button>
          </form>
        </CardContent>
      </Card>
    </Welcome>
  );
}

/** Like Navigate, for a whole address instead of a route. */
function Return({ to }: { to: string }) {
  const { history } = useRouter();
  useEffect(() => history.replace(to), [history, to]);
  return null;
}
