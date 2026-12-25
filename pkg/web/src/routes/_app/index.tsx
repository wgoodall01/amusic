import type { LibraryProblem } from "@/api_client";
import {
  mutationDeleteSession,
  queryGetHealth,
  queryGetMe,
  queryGetVersion,
  querySearchLibraries,
} from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import { Problem } from "@/form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/")({ component: Home });

const problems: Record<LibraryProblem, string> = {
  not_a_library: "This file isn't an amusic library.",
  newer: "This is from a newer version of amusic.",
  damaged: "This is damaged, or can't be read.",
};

function Home() {
  const me = useQuery(queryGetMe());
  const libraries = useQuery(querySearchLibraries({ query: { limit: 200 } }));
  const version = useQuery(queryGetVersion());
  const health = useQuery({ ...queryGetHealth(), retry: false });
  const logOut = useMutation({ ...mutationDeleteSession(), onSettled: () => setToken() });

  // When something is wrong, the API answers 503 and says what: that's an answer too.
  const report = health.data ?? health.error;

  return (
    <main>
      <h1>amusic</h1>
      <p>
        Logged in as <span data-testid="me">{me.data?.name ?? me.status}</span>{" "}
        <button onClick={() => logOut.mutate({})}>Log out</button>
      </p>
      <h2>Libraries</h2>
      <Problem error={libraries.error} />
      {libraries.data?.records.length === 0 && <p>There are none yet.</p>}
      <ul data-testid="libraries">
        {libraries.data?.records.map(({ id, library, problem }) => (
          <li key={id}>
            {library?.name ?? id} {problem && <strong>{problems[problem]}</strong>}
          </li>
        ))}
      </ul>
      <h2>Server</h2>
      <dl>
        <dt>Version</dt>
        <dd data-testid="version">{version.data?.version ?? version.status}</dd>
        <dt>Library folder</dt>
        <dd data-testid="app-dir">{report?.app_dir ?? health.status}</dd>
        <dt>Media folder</dt>
        <dd data-testid="media-dir">{report?.media_dir ?? health.status}</dd>
      </dl>
      <button onClick={() => health.refetch()}>Check again</button>
    </main>
  );
}
