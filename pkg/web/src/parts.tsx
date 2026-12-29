import type { WorkRec, WorkTrack, Part } from "@/api_client";
import { isExternal, useAttrs, Value } from "@/attrs";
import { DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { RadioGroup } from "@/components/ui/radio-group";
import { RadioCard } from "@/form";
import { GoTo, MoreMenu } from "@/menu";
import { duration, TagBadge, useLinkTo } from "@/music";
import { AddItems, PlayItems, type ToPlay } from "@/player";
import { TrackButton } from "@/track";
import { ArrowSquareOutIcon } from "@phosphor-icons/react";
import { Link, useLocation, useNavigate } from "@tanstack/react-router";
import { createContext, use, type ReactNode } from "react";

declare module "@tanstack/react-router" {
  interface HistoryState {
    /** The recording that's chosen on a work's page. It isn't in the address, but going back brings it
     * back. */
    rec?: string;
  }
}

/** The one of a work's recordings that's chosen, or else the first, which is the longest. */
export function useChosenRec(recs: WorkRec[]) {
  const chosen = useLocation({ select: ({ state }) => state.rec });
  return recs.find(({ id }) => id === chosen) ?? recs[0];
}

/** Chooses one of a work's recordings, for `useChosenRec`. */
export function RecChoice(props: { work: string; recs: WorkRec[]; chosen: WorkRec }) {
  const { work, recs, chosen } = props;
  const navigate = useNavigate();
  return (
    <RadioGroup
      aria-label="Recordings"
      className="md:grid-cols-2"
      value={chosen.id}
      onValueChange={(rec: string) =>
        void navigate({ to: ".", state: { rec }, replace: true, resetScroll: false })
      }
    >
      {recs.map((rec) => (
        <div key={rec.id} className="relative">
          <RadioCard value={rec.id}>
            <span className="block pr-12">{rec.name}</span>
            {rec.variants.length > 0 && (
              // A version of a song often has a title of its own
              <span className="block pr-12 font-normal">
                {[
                  ...rec.variants.map((tag) => tag.name),
                  rec.tracks.length === 1 && rec.tracks[0]!.title,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            )}
            {rec.path.length > 0 && rec.path.at(-1)!.name !== rec.name && (
              <span className="block truncate pr-12 font-normal text-muted-foreground">
                {rec.path.at(-1)!.name}
              </span>
            )}
            <span className="block pr-12 font-normal text-muted-foreground tabular-nums">
              {rec.duration_ms !== null && `${duration(rec.duration_ms)} · `}
              {rec.tracks.length} {rec.tracks.length === 1 ? "track" : "tracks"}
            </span>
          </RadioCard>
          <div className="absolute top-1/2 right-1 -translate-y-1/2">
            <MoreMenu name={rec.name}>
              <AddItems what={{ kind: "work", work_id: work, rec_id: rec.id }} />
              <OpenItem id={rec.id} />
              <GoTo id={rec.id} />
            </MoreMenu>
          </div>
        </div>
      ))}
    </RadioGroup>
  );
}

/** All the parts of a work as a tree, each with the tracks that `rec` has of it. A line leads from
 * each part to what's under it. Parts that aren't in `rec` are faint. */
export function Parts({ id, parts, rec }: { id: string; parts: Part[]; rec?: WorkRec }) {
  const tracks = new Map<string, WorkTrack[]>();
  for (const track of rec?.tracks ?? [])
    for (const work of track.work_ids) tracks.set(work, [...(tracks.get(work) ?? []), track]);
  const whole = tracks.get(id) ?? [];
  // Without a recording, there's nothing to compare with
  const has = rec === undefined || whole.length > 0;
  return (
    <Whole value={rec && { kind: "work", work_id: id, rec_id: rec.id }}>
      <ul
        aria-label={parts.length > 0 ? "Parts" : "Tracks"}
        className="divide-y rounded-2xl border"
      >
        {whole.map((track) => (
          <li key={track.id} className="px-4 py-2">
            <TrackLine track={track} />
          </li>
        ))}
        {parts.map((part, n) => (
          <li key={part.id} className="py-1 pr-1 pl-4">
            <PartLine part={part} before={n + 1} missing={!has && !isIn(part, tracks)} rec={rec} />
            <Below part={part} rec={rec} tracks={tracks} has={has} />
          </li>
        ))}
      </ul>
    </Whole>
  );
}

/** What the page is about, in the chosen recording. All of it goes in the queue, wherever we start. */
const Whole = createContext<ToPlay["what"] | undefined>(undefined);

const isIn = (part: Part, tracks: Map<string, WorkTrack[]>): boolean =>
  tracks.has(part.id) || part.parts.some((below) => isIn(below, tracks));

/** `has`: whether a track has all of what this is part of. */
function Below(props: {
  part: Part;
  rec?: WorkRec;
  tracks: Map<string, WorkTrack[]>;
  has: boolean;
}) {
  const { part, rec, tracks } = props;
  const own = tracks.get(part.id) ?? [];
  const has = props.has || own.length > 0;
  if (own.length === 0 && part.parts.length === 0) return null;
  return (
    <ul className="ml-2.25">
      {own.map((track) => (
        <Branch key={track.id} className="before:h-5">
          <TrackLine track={track} />
        </Branch>
      ))}
      {part.parts.map((below) => (
        <Branch key={below.id} className="before:h-5">
          <PartLine part={below} missing={!has && !isIn(below, tracks)} rec={rec} />
          <Below part={below} rec={rec} tracks={tracks} has={has} />
        </Branch>
      ))}
    </ul>
  );
}

/** Has a curve to the middle of its first line, as high as `before:h-*`, and a line on down to the
 * next one. */
function Branch({ className, children }: { className: string; children: ReactNode }) {
  return (
    <li
      className={`relative pl-5.75 before:absolute before:top-0 before:left-0 before:w-4 before:rounded-bl-xl before:border-b before:border-l before:border-border not-last:after:absolute not-last:after:inset-y-0 not-last:after:left-0 not-last:after:border-l not-last:after:border-border ${className}`}
    >
      {children}
    </li>
  );
}

function TrackLine({ track }: { track: WorkTrack }) {
  const what = use(Whole);
  return <TrackButton track={track} what={what} />;
}

function PartLine(props: { part: Part; before?: number; missing: boolean; rec?: WorkRec }) {
  const { part, before, missing, rec } = props;
  const attrs = useAttrs();
  const whole = use(Whole);
  const order = [...attrs.keys(), null];
  const differs = part.taggings
    .map((tagging) => ({ ...tagging, attr: attrs.get(tagging.attr ?? ""), slug: tagging.attr }))
    .filter(({ attr }) => !isExternal(attr)) // These are on its own page
    .sort((a, b) => order.indexOf(a.slug) - order.indexOf(b.slug));
  return (
    <div className="flex items-start gap-3">
      {before !== undefined && (
        <span className="min-w-5 py-2 text-center text-muted-foreground tabular-nums">
          {before}
        </span>
      )}
      <div
        data-missing={missing || undefined}
        className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3 gap-y-1 py-2 data-missing:opacity-45"
      >
        <span className={before === undefined ? undefined : "font-medium"}>{part.name}</span>
        {differs.map(({ attr, tag, value }, n) => (
          <span key={n} className="flex items-baseline gap-1.5 text-sm text-muted-foreground">
            {attr?.name}
            {tag ? <TagBadge tag={tag} /> : <Value attr={attr} value={value ?? ""} />}
          </span>
        ))}
      </div>
      <MoreMenu name={part.name}>
        {whole && rec && !missing && (
          <PlayItems
            what={whole}
            from={part.id}
            add={{ kind: "work", work_id: part.id, rec_id: rec.id }}
          />
        )}
        <OpenItem id={part.id} rec={rec?.id} />
        <GoTo id={part.id} rec={rec?.id} />
      </MoreMenu>
    </div>
  );
}

/** With `rec`, that recording is chosen there. */
export function OpenItem({ id, rec }: { id: string; rec?: string }) {
  const linkTo = useLinkTo();
  return (
    <DropdownMenuItem render={<Link {...linkTo(id)} state={{ rec }} />}>
      <ArrowSquareOutIcon /> Open
    </DropdownMenuItem>
  );
}
