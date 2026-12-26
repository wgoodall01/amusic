import type { RecDetail, RecPart } from "@/api_client";
import { queryLibraryRecGet } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { GoTo, MoreMenu } from "@/menu";
import { duration, Fact, Facts, Path, Rows, Section, useLibrary } from "@/music";
import { Page } from "@/page";
import { PlayAll, PlayItems, usePlayer } from "@/player";
import { TrackButton } from "@/track";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

// An album or a set, a part of one, or a track
export const Route = createFileRoute("/_app/lib_{$library}/rec_{$rec}")({ component: RecPage });

/** More works than this are only in the list of tracks. */
const FEW = 3;
/** The name of a missing track of which we only know that it's there. */
const UNKNOWN = "Unknown Track";

function RecPage() {
  const rec_id = `rec_${Route.useParams().rec}`;
  const { library_id } = useLibrary();
  const { data: rec, error } = useQuery(queryLibraryRecGet({ path: { library_id, rec_id } }));
  if (!rec)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  const works = rec.works.length > FEW ? [] : rec.works;
  // On a work's page, a track is chosen by what it's in
  const isSet = rec.kind === "set";
  const chosen = isSet ? rec.id : (rec.path.at(-1)?.id ?? rec.id);
  const tracks = isSet ? tracksOf(rec) : [{ ...rec, parts: [] }];
  const numbers = new Map(tracks.map((track, n) => [track.id, n + 1]));
  return (
    <Page
      kind={isSet ? kinds.rec : kinds.track}
      title={rec.name || UNKNOWN}
      within={
        (rec.path.length > 0 || works.length > 0) && (
          <>
            {rec.path.length > 0 && <Path path={rec.path} />}
            {works.map((work) => (
              <Path key={work.id} path={[...work.path, work]} rec={chosen} />
            ))}
          </>
        )
      }
      actions={
        tracks.some(({ kind }) => kind === "track") && (
          <PlayAll what={{ kind: "rec", rec_id: rec.id }} whole={rec.path.length === 0} />
        )
      }
    >
      {rec.notes && <p>{rec.notes}</p>}
      <Facts taggings={[...rec.taggings, ...rec.inherited]}>
        {rec.duration_ms !== null && <Fact label="Length">{duration(rec.duration_ms)}</Fact>}
      </Facts>
      {numbers.size > 0 && (
        <Section title="Tracks">
          <Rows label="Tracks">
            {isSet ? (
              <Parts parts={rec.parts} rec={rec} by={rec.by} numbers={numbers} />
            ) : (
              <Track track={tracks[0]!} rec={rec} by={rec.by} n={1} />
            )}
          </Rows>
        </Section>
      )}
    </Page>
  );
}

/** With those that are missing, so that the others keep their numbers. */
const tracksOf = ({ parts }: { parts: RecPart[] }): RecPart[] =>
  parts.flatMap((part) => (part.kind === "set" ? tracksOf(part) : [part]));

/** What's in a recording, or in a part of it, by `by`. */
function Parts(props: {
  parts: RecPart[];
  rec: RecDetail;
  by: string;
  numbers: Map<string, number>;
}) {
  const { parts, rec, by, numbers } = props;
  const { allowed } = usePlayer();
  return parts.map((part) =>
    part.kind === "set" ? (
      <li key={part.id}>
        <div className="flex items-center gap-1 bg-muted/40 py-1 pr-1 pl-4">
          <h3 className="min-w-0 flex-1 py-1.5">
            <span className="block">{part.name}</span>
            {part.by !== by && (
              <span className="block text-sm font-normal text-muted-foreground">{part.by}</span>
            )}
          </h3>
          <MoreMenu name={part.name}>
            {allowed && (
              <PlayItems
                what={{ kind: "rec", rec_id: rec.id }}
                from={part.id}
                add={{ kind: "rec", rec_id: part.id }}
              />
            )}
            <GoTo id={part.id} own />
          </MoreMenu>
        </div>
        <ul aria-label={part.name} className="divide-y border-t">
          <Parts parts={part.parts} rec={rec} by={part.by} numbers={numbers} />
        </ul>
      </li>
    ) : (
      <Track key={part.id} track={part} rec={rec} by={by} n={numbers.get(part.id)} />
    )
  );
}

/** Says who plays only if that's somebody else than for the rest. */
function Track(props: { track: RecPart; rec: RecDetail; by: string; n?: number }) {
  const { track, rec, by, n } = props;
  const title = track.title ?? (track.name || UNKNOWN);
  const missing = track.kind === "missing_track";
  // What the heading says already
  const known = new Set(
    rec.works.length > FEW
      ? []
      : rec.works.flatMap((work) => [...work.path, work]).map(({ id }) => id)
  );
  const names = track.works.map((work) => {
    const path = [...work.path, work];
    const rest = path.filter(({ id }) => !known.has(id));
    return (rest.length > 0 ? rest : path.slice(-1)).map(({ name }) => name).join(" › ");
  });
  const plays = names.join(" / ");
  const same = plays.toLowerCase() === title.toLowerCase();
  return (
    <li className="py-1 pr-1 pl-4">
      <TrackButton
        track={{ id: track.id, title, duration_ms: track.duration_ms }}
        what={{ kind: "rec", rec_id: rec.id }}
        before={n}
        detail={[missing && "Missing", !same && plays, track.by !== by && track.by]
          .filter(Boolean)
          .join(" · ")}
        missing={missing}
      />
    </li>
  );
}
