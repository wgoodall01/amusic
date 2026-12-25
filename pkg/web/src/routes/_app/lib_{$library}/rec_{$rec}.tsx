import type { RecDetail, TrackInfo } from "@/api_client";
import { queryGetRec } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { duration, Fact, Facts, Path, Row, Rows, Section, useLibrary, useLinkTo } from "@/music";
import { Page } from "@/page";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/rec_{$rec}")({ component: RecPage });

function RecPage() {
  const rec_id = `rec_${Route.useParams().rec}`;
  const { library_id } = useLibrary();
  const linkTo = useLinkTo();
  const { data: rec, error } = useQuery(queryGetRec({ path: { library_id, rec_id } }));
  if (!rec)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  return (
    <Page
      kind={kinds.rec}
      title={rec.name}
      within={rec.comps.map((comp) => (
        <Path key={comp.id} path={[...comp.path, comp]} rec={rec.id} />
      ))}
    >
      {rec.notes && <p>{rec.notes}</p>}
      <Facts taggings={rec.taggings} mbKind="recording">
        {rec.releases.length > 0 && (
          <Fact label="On">
            {rec.releases.map((release) => (
              <Link
                key={release.id}
                {...linkTo(release.id)}
                className="text-primary underline-offset-4 hover:underline"
              >
                {release.name}
              </Link>
            ))}
          </Fact>
        )}
        {rec.duration_ms !== null && <Fact label="Length">{duration(rec.duration_ms)}</Fact>}
      </Facts>
      <Section title="Tracks">
        <Rows label="Tracks">
          {rec.tracks.map((track, n) => (
            <Track key={track.id} track={track} n={n + 1} rec={rec} />
          ))}
        </Rows>
      </Section>
    </Page>
  );
}

function Track({ track, n, rec }: { track: TrackInfo; n: number; rec: RecDetail }) {
  // What the heading says already
  const known = new Set(rec.comps.flatMap((comp) => [...comp.path, comp]).map((comp) => comp.id));
  const names = track.comps.map((comp) => {
    const path = [...comp.path, comp];
    const rest = path.filter(({ id }) => !known.has(id));
    return (rest.length > 0 ? rest : path.slice(-1)).map(({ name }) => name).join(" › ");
  });
  const first = track.comps[0];
  if (!first)
    return (
      <li className="flex min-h-14 items-center gap-4 px-4 py-2.5">
        <span className="w-6 shrink-0 text-right text-muted-foreground">{n}</span>
        <span className="flex-1 font-medium">{track.title}</span>
        <span className="text-sm text-muted-foreground">{duration(track.duration_ms)}</span>
      </li>
    );
  return (
    <Row
      to={first.id}
      rec={rec.id}
      before={n}
      title={track.title}
      detail={names.join(" / ")}
      after={duration(track.duration_ms)}
    />
  );
}
