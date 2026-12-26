import {
  mutationAdminLibraryRefresh,
  queryAdminFfmpegGet,
  queryHealthGet,
  queryVersionGet,
} from "@/api_client/@tanstack/react-query.gen";
import type { FfmpegInfo } from "@/api_client";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Problem } from "@/form";
import { Section, Sections } from "@/page";
import { WarningIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { Fragment } from "react";

export const Route = createFileRoute("/_app/settings/server")({ component: Server });

function Server() {
  const version = useQuery(queryVersionGet());
  const health = useQuery({ ...queryHealthGet(), retry: false });
  const ffmpeg = useQuery(queryAdminFfmpegGet());
  const queryClient = useQueryClient();
  const refresh = useMutation({
    ...mutationAdminLibraryRefresh(),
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
          <dd data-testid="media-root">{report?.media_root ?? health.status}</dd>
        </dl>
        <Button variant="outline" onClick={() => health.refetch()}>
          Check again
        </Button>
      </Section>
      <Section title="Media File Support">
        {ffmpeg.data && <Ffmpeg info={ffmpeg.data} />}
        <Problem error={ffmpeg.error} />
      </Section>
      <Section
        title="Library files"
        description="If you add or remove library files on the server by hand, refresh to see the change."
      >
        <div className="flex items-center gap-4">
          <Button variant="outline" disabled={refresh.isPending} onClick={() => refresh.mutate({})}>
            Refresh libraries
          </Button>
          {refresh.isSuccess && <p role="status">Refreshed.</p>}
        </div>
        <Problem error={refresh.error} />
      </Section>
    </Sections>
  );
}

function Ffmpeg({ info }: { info: FfmpegInfo }) {
  const { programs, missing_encoders, audio_decoders } = info;
  return (
    <>
      <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 [&>dt]:text-muted-foreground">
        {programs.map(({ name, version, path, details, error }) => (
          <Fragment key={name}>
            <dt>{name}</dt>
            <dd className="min-w-0 wrap-anywhere" data-testid={name}>
              {error ? (
                <span className="text-destructive">{error}</span>
              ) : (
                (version ?? "An unknown version")
              )}
              <span className="block text-sm whitespace-pre-line text-muted-foreground">
                {/* Who made it, and with which compiler */}
                {[path, ...(details?.split("\n").slice(0, 2) ?? [])].filter(Boolean).join("\n")}
              </span>
            </dd>
          </Fragment>
        ))}
      </dl>
      {missing_encoders.length > 0 && (
        <Alert variant="destructive">
          <WarningIcon />
          <AlertDescription>
            This ffmpeg was built without {missing_encoders.join(" and ")}, so some music can’t be
            converted.
          </AlertDescription>
        </Alert>
      )}
      <details>
        <summary className="w-fit py-1 font-medium">Build details</summary>
        <div className="space-y-4 pt-2">
          {programs.map(({ name, details }) => details && <Said key={name}>{details}</Said>)}
          {audio_decoders.length > 0 && (
            <Said>
              {`Reads ${audio_decoders.length} kinds of audio:\n${audio_decoders.join(" ")}`}
            </Said>
          )}
        </div>
      </details>
    </>
  );
}

function Said({ children }: { children: string }) {
  return (
    <pre className="max-h-80 overflow-y-auto rounded-2xl bg-muted p-4 text-xs whitespace-pre-wrap wrap-anywhere">
      {children}
    </pre>
  );
}
