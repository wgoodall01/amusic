import {
  mutationAuthFirstTimeSetup,
  queryAuthMetadataGet,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken, useToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { onSubmit, Problem, TextField } from "@/form";
import { Welcome } from "@/page";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/setup")({ component: Setup });

function Setup() {
  const token = useToken();
  const metadata = useQuery(queryAuthMetadataGet());
  const create = useMutation({
    ...mutationAuthFirstTimeSetup(),
    onSuccess: (session) => setToken(session.token),
  });
  if (token) return <Navigate to="/" replace />;
  if (metadata.data && !metadata.data.needs_first_time_setup)
    return <Navigate to="/login" replace />;

  return (
    <Welcome>
      <Card>
        <CardHeader>
          <CardTitle>
            <h1>Welcome</h1>
          </CardTitle>
          <CardDescription>Create the first user, who will be an admin.</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            className="space-y-4"
            onSubmit={onSubmit((field) =>
              create.mutate({
                body: { name: field("name"), email: field("email"), password: field("password") },
              })
            )}
          >
            <TextField label="Name" name="name" autoComplete="name" />
            <TextField label="Email" name="email" type="email" autoComplete="username" />
            <TextField
              label="Password"
              name="password"
              type="password"
              autoComplete="new-password"
            />
            <Problem error={create.error} />
            <Button type="submit" className="w-full" disabled={create.isPending}>
              Create user
            </Button>
          </form>
        </CardContent>
      </Card>
    </Welcome>
  );
}
