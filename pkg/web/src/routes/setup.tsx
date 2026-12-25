import {
  mutationFirstTimeSetup,
  queryGetAuthMetadata,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken, useToken } from "@/auth";
import { Field, Problem } from "@/form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/setup")({ component: Setup });

function Setup() {
  const token = useToken();
  const metadata = useQuery(queryGetAuthMetadata());
  const create = useMutation({
    ...mutationFirstTimeSetup(),
    onSuccess: (session) => setToken(session.token),
  });
  if (token) return <Navigate to="/" replace />;
  if (metadata.data && !metadata.data.needs_first_time_setup)
    return <Navigate to="/login" replace />;

  return (
    <main>
      <h1>Welcome to amusic</h1>
      <p>Create the first user, who will be an admin.</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          const field = (name: string) => String(form.get(name));
          create.mutate({
            body: {
              name: field("name"),
              email: field("email"),
              password: field("password"),
            },
          });
        }}
      >
        <Field label="Name" name="name" autoComplete="name" />
        <Field label="Email" name="email" type="email" autoComplete="username" />
        <Field label="Password" name="password" type="password" autoComplete="new-password" />
        <button disabled={create.isPending}>Create user</button>
        <Problem error={create.error} />
      </form>
    </main>
  );
}
