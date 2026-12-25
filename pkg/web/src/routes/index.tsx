import { queryGetHealth, queryGetVersion } from "@/api_client/@tanstack/react-query.gen";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/")({ component: Home });

function Home() {
  const version = useQuery(queryGetVersion());
  const health = useQuery({ ...queryGetHealth(), retry: false });

  // When something is wrong, the API answers 503 and says what: that's an answer too.
  const report = health.data ?? health.error;

  return (
    <main>
      <h1>amusic</h1>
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
