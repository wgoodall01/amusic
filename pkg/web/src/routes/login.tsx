import {
  mutationAuthProfileSessionCreate,
  mutationAuthSessionCreate,
  queryAuthMetadataGet,
} from "@/api_client/@tanstack/react-query.gen";
import { authProfileSessionCreate, mePinSet, type ErrorResponse, type Profile } from "@/api_client";
import { setToken, useToken } from "@/auth";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { onSubmit, Problem, TextField } from "@/form";
import { Welcome } from "@/page";
import { chosenPin, PinFields, PinInput } from "@/pin";
import { safeReturnTo } from "@/return_to";
import { UserIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute, Navigate, useRouter } from "@tanstack/react-router";
import { useEffect, useState, type ReactNode } from "react";

export const Route = createFileRoute("/login")({
  validateSearch: (search): { returnTo?: string } => ({ returnTo: safeReturnTo(search.returnTo) }),
  component: Login,
});

function Login() {
  const { returnTo } = Route.useSearch();
  const token = useToken();
  const metadata = useQuery(queryAuthMetadataGet());
  const [withEmail, setWithEmail] = useState(false);
  if (token) return <Return to={returnTo ?? "/"} />;
  if (metadata.data?.needs_first_time_setup) return <Navigate to="/setup" replace />;
  // Until we know which one it is, unless the server doesn't answer
  if (metadata.isPending && metadata.failureCount === 0) return <Welcome />;

  if (metadata.data?.login_screen !== "home") return <Credentials />;
  if (withEmail)
    return (
      <Credentials>
        <Button variant="ghost" className="w-full" onClick={() => setWithEmail(false)}>
          Choose a user
        </Button>
      </Credentials>
    );
  return <HomeScreen profiles={metadata.data.profiles} useEmail={() => setWithEmail(true)} />;
}

function Credentials({ children }: { children?: ReactNode }) {
  const logIn = useMutation({
    ...mutationAuthSessionCreate(),
    onSuccess: (session) => setToken(session.token),
  });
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
      {children}
    </Welcome>
  );
}

/** Everyone who can log in. Whoever is chosen types their PIN, if they have one. */
function HomeScreen({ profiles, useEmail }: { profiles: Profile[]; useEmail: () => void }) {
  const [chosen, setChosen] = useState<string>();
  const logIn = useMutation({
    ...mutationAuthProfileSessionCreate(),
    onSuccess: (session) => setToken(session.token),
  });
  // Its PIN may have changed since it was chosen
  const profile = profiles.find((one) => one.user_id === chosen);
  const emailButton = (
    <Button variant="ghost" onClick={useEmail}>
      Log in with email
    </Button>
  );

  if (profile && profile.pin_length !== 0)
    return (
      <Welcome logo={false}>
        <div className="flex flex-col items-center gap-3">
          <Face />
          <h1 className="text-lg font-medium wrap-anywhere">{profile.name}</h1>
        </div>
        {profile.pin_length === null ? (
          <ChoosePin profile={profile} />
        ) : (
          <EnterPin profile={profile} length={profile.pin_length} />
        )}
        <div className="flex flex-wrap justify-center gap-2">
          <Button variant="ghost" onClick={() => setChosen(undefined)}>
            Back
          </Button>
          {emailButton}
        </div>
      </Welcome>
    );

  return (
    <Welcome wide>
      <h1 className="sr-only">Log in</h1>
      <ul className="flex flex-wrap justify-center gap-4" data-testid="profiles">
        {profiles.map(({ user_id, name, pin_length }) => (
          <li key={user_id}>
            <button
              className="flex w-32 flex-col items-center gap-3 rounded-2xl p-3 outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50"
              disabled={logIn.isPending}
              onClick={() => {
                setChosen(user_id);
                if (pin_length === 0) logIn.mutate({ body: { user_id, proof: { kind: "none" } } });
              }}
            >
              <Face />
              <span className="line-clamp-2 text-base wrap-anywhere">{name}</span>
            </button>
          </li>
        ))}
      </ul>
      <Problem error={logIn.error} />
      <div className="text-center">{emailButton}</div>
    </Welcome>
  );
}

function Face() {
  return (
    <span className="grid size-24 place-items-center rounded-3xl bg-background shadow-xs ring-1 ring-foreground/6">
      <UserIcon className="size-12" />
    </span>
  );
}

function EnterPin({ profile, length }: { profile: Profile; length: number }) {
  const queryClient = useQueryClient();
  const logIn = useMutation({
    ...mutationAuthProfileSessionCreate(),
    onSuccess: (session) => setToken(session.token),
    onError: () => queryClient.invalidateQueries(), // Maybe it's another PIN now, with another length
  });
  return (
    <>
      <PinInput
        key={`${length} ${logIn.isError && logIn.submittedAt}`} // Empty again after a wrong one
        label={`PIN for ${profile.name}`}
        length={length}
        disabled={logIn.isPending}
        onDone={(pin) =>
          logIn.mutate({ body: { user_id: profile.user_id, proof: { kind: "pin", pin } } })
        }
      />
      <Problem error={logIn.error} />
    </>
  );
}

/** The first time, and after a new password. */
function ChoosePin({ profile }: { profile: Profile }) {
  const [mismatch, setMismatch] = useState(false);
  const [token, setNewToken] = useState<string>(); // Kept if only the PIN was refused
  const choose = useMutation({
    mutationFn: async ({ password, pin }: { password: string; pin: string | null }) => {
      let auth = token;
      if (!auth) {
        const body = { user_id: profile.user_id, proof: { kind: "password" as const, password } };
        const session = await authProfileSessionCreate({ body, throwOnError: true });
        auth = session.data.token;
        setNewToken(auth);
      }
      await mePinSet({ auth, body: { current_password: password, pin }, throwOnError: true });
      return auth;
    },
    onSuccess: setToken,
  });
  return (
    <Card>
      <CardContent>
        <form
          className="space-y-4"
          onSubmit={onSubmit((field) => {
            const pin = chosenPin(field);
            setMismatch(pin === undefined);
            if (pin !== undefined) choose.mutate({ password: field("password"), pin });
          })}
        >
          <TextField
            label="Password"
            name="password"
            type="password"
            autoComplete="current-password"
            autoFocus
          />
          <PinFields none="anyone can log in as me" />
          <Problem
            error={
              mismatch
                ? { error: "The PINs aren’t the same." }
                : (choose.error as ErrorResponse | null)
            }
          />
          <Button type="submit" className="w-full" disabled={choose.isPending}>
            Log in
          </Button>
        </form>
      </CardContent>
    </Card>
  );
}

/** Like Navigate, for a whole address instead of a route. */
function Return({ to }: { to: string }) {
  const { history } = useRouter();
  useEffect(() => history.replace(to), [history, to]);
  return null;
}
