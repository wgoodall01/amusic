import type { RecDetail, TrackInfo } from "@/api_client";
import { queryGetRec } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { duration, Fact, Facts, Path, Rows, Section, useLibrary, useLinkTo } from "@/music";
import { Page } from "@/page";
import { PlayAll } from "@/player";
import { TrackButton } from "@/track";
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
      within={rec.works.map((work) => (
        <Path key={work.id} path={[...work.path, work]} rec={rec.id} />
      ))}
      actions={<PlayAll what={{ kind: "rec", rec_id: rec.id }} />}
    >
      {rec.notes && <p>{rec.notes}</p>}
      <Facts taggings={rec.taggings}>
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
  const known = new Set(rec.works.flatMap((work) => [...work.path, work]).map((work) => work.id));
  const names = track.works.map((work) => {
    const path = [...work.path, work];
    const rest = path.filter(({ id }) => !known.has(id));
    return (rest.length > 0 ? rest : path.slice(-1)).map(({ name }) => name).join(" › ");
  });
  return (
    <li className="py-1 pr-1 pl-4">
      <TrackButton
        track={track}
        what={{ kind: "rec", rec_id: rec.id }}
        before={n}
        detail={names.join(" / ")}
      />
    </li>
  );
}
