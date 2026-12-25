import {
  mutationRefreshLibraries,
  queryGetHealth,
  queryGetMe,
  queryGetVersion,
} from "@/api_client/@tanstack/react-query.gen";
import { Button } from "@/components/ui/button";
import { Problem } from "@/form";
import { Section, Sections } from "@/page";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/settings/server")({ component: Server });

function Server() {
  const me = useQuery(queryGetMe());
  const version = useQuery(queryGetVersion());
  const health = useQuery({ ...queryGetHealth(), retry: false });
  const queryClient = useQueryClient();
  const refresh = useMutation({
    ...mutationRefreshLibraries(),
    onSuccess: () => queryClient.invalidateQueries(),
  });

  // When something is wrong, the API answers 503 and says what: that's an answer too.
  const report = health.data ?? health.error;

  return (
    <Sections>
      <Section title="Status">
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 [&>dt]:text-muted-foreground">
          <dt>Version</dt>
          <dd data-testid="version">{version.data?.version ?? version.status}</dd>
          <dt>Library folder</dt>
          <dd data-testid="app-dir">{report?.app_dir ?? health.status}</dd>
          <dt>Media folder</dt>
          <dd data-testid="media-dir">{report?.media_dir ?? health.status}</dd>
        </dl>
        <Button variant="outline" onClick={() => health.refetch()}>
          Check again
        </Button>
      </Section>
      {me.data?.permission.admin && (
        <Section
          title="Library files"
          description="If you add or remove library files on the server by hand, refresh to see the change."
        >
          <div className="flex items-center gap-4">
            <Button
              variant="outline"
              disabled={refresh.isPending}
              onClick={() => refresh.mutate({})}
            >
              Refresh libraries
            </Button>
            {refresh.isSuccess && <p role="status">Refreshed.</p>}
          </div>
          <Problem error={refresh.error} />
        </Section>
      )}
    </Sections>
  );
}
