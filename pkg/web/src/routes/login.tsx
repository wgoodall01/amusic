import {
  mutationCreateSession,
  queryGetAuthMetadata,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken, useToken } from "@/auth";
import { Field, Problem } from "@/form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/login")({ component: Login });

function Login() {
  const token = useToken();
  const metadata = useQuery(queryGetAuthMetadata());
  const logIn = useMutation({
    ...mutationCreateSession(),
    onSuccess: (session) => setToken(session.token),
  });
  if (token) return <Navigate to="/" replace />;
  if (metadata.data?.needs_first_time_setup) return <Navigate to="/setup" replace />;

  return (
    <main>
      <h1>Log in</h1>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          const field = (name: string) => String(form.get(name));
          logIn.mutate({ body: { email: field("email"), password: field("password") } });
        }}
      >
        <Field label="Email" name="email" type="email" autoComplete="username" />
        <Field label="Password" name="password" type="password" autoComplete="current-password" />
        <button disabled={logIn.isPending}>Log in</button>
        <Problem error={logIn.error} />
      </form>
    </main>
  );
}
