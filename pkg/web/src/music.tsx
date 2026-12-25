import type { CompInfo, CompRef, Part, RecInfo, ReleaseInfo, Tag, Tagging } from "@/api_client";
import { Badge } from "@/components/ui/badge";
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbSeparator,
} from "@/components/ui/breadcrumb";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { ArrowSquareOutIcon, DotsThreeIcon } from "@phosphor-icons/react";
import { Link, linkOptions, useParams, type LinkProps } from "@tanstack/react-router";
import { Fragment, type ReactNode } from "react";

/** The library that we're in. */
export function useLibrary() {
  const { library } = useParams({ from: "/_app/lib_{$library}" });
  return { library_id: `lib_${library}` };
}

/** Links to the page of something in this library, by its id. Ids are never nested in an address. */
export function useLinkTo() {
  const { library } = useParams({ from: "/_app/lib_{$library}" });
  return (id: string): LinkProps => {
    const [kind, rest = ""] = id.split("_");
    switch (kind) {
      case "cmp":
        return linkOptions({ to: "/lib_{$library}/cmp_{$comp}", params: { library, comp: rest } });
      case "rec":
        return linkOptions({ to: "/lib_{$library}/rec_{$rec}", params: { library, rec: rest } });
      case "rel":
        return linkOptions({
          to: "/lib_{$library}/rel_{$release}",
          params: { library, release: rest },
        });
      case "tag":
        return linkOptions({ to: "/lib_{$library}/tag_{$tag}", params: { library, tag: rest } });
      default:
        throw new Error(`${id} has no page`);
    }
  };
}

export function Rows({ children, label }: { children: ReactNode; label?: string }) {
  return (
    <ul aria-label={label} className="divide-y overflow-hidden rounded-2xl border">
      {children}
    </ul>
  );
}

/** One line of a list, which leads to a page. */
export function Row(props: {
  to: string;
  before?: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  after?: ReactNode;
}) {
  const linkTo = useLinkTo();
  return (
    <li>
      <Link
        {...linkTo(props.to)}
        className="flex min-h-14 items-center gap-4 px-4 py-2.5 outline-none hover:bg-muted/50 focus-visible:bg-muted active:bg-muted"
      >
        {props.before !== undefined && (
          <span className="w-6 shrink-0 text-right text-muted-foreground tabular-nums">
            {props.before}
          </span>
        )}
        <span className="min-w-0 flex-1">
          <span className="block font-medium">{props.title}</span>
          {props.detail && (
            <span className="block truncate text-sm text-muted-foreground">{props.detail}</span>
          )}
        </span>
        <span className="shrink-0 text-sm text-muted-foreground tabular-nums">{props.after}</span>
      </Link>
    </li>
  );
}

const names = (all: { name: string }[], separator: string) =>
  all.map(({ name }) => name).join(separator);

/** Leaves out the composer with the id `by`, for a page of their own. */
export function CompRow({ comp, by }: { comp: CompInfo; by?: string }) {
  const composers = comp.composers.filter(({ id }) => id !== by);
  const detail = [names(composers, ", "), names(comp.path, " › ")];
  return (
    <Row
      to={comp.id}
      title={comp.name}
      detail={detail.filter(Boolean).join(" · ")}
      after={comp.composed}
    />
  );
}

/** Without `plays`, for a page that says already what is played. */
export function RecRow({
  rec,
  plays = false,
  before,
}: {
  rec: RecInfo;
  plays?: boolean;
  before?: ReactNode;
}) {
  const comps = rec.comps.map((comp) => names([...comp.path, comp], " › ")).join(", ");
  return (
    <Row
      to={rec.id}
      before={before}
      title={plays ? comps || rec.name : rec.name}
      detail={plays && comps ? rec.name : undefined}
      after={duration(rec.duration_ms)}
    />
  );
}

/** Leaves out the artist with the id `by`, for a page of their own. */
export function ReleaseRow({ release, by }: { release: ReleaseInfo; by?: string }) {
  return (
    <Row
      to={release.id}
      title={release.name}
      detail={names(
        release.artists.filter(({ id }) => id !== by),
        ", "
      )}
      after={release.released}
    />
  );
}

export function TagBadge({ tag, children }: { tag: Tag; children?: ReactNode }) {
  const linkTo = useLinkTo();
  return (
    <Badge variant="secondary" render={<Link {...linkTo(tag.id)} />}>
      {tag.name}
      {children}
    </Badge>
  );
}

/** All the parts of a work, as a tree. A line leads from each part to its own parts. */
export function Parts({ parts }: { parts: Part[] }) {
  return (
    <ul aria-label="Parts" className="divide-y rounded-2xl border">
      {parts.map((part, n) => (
        <li key={part.id} className="py-1 pr-1 pl-4">
          <PartLine part={part} before={n + 1} />
          <PartsBelow parts={part.parts} />
        </li>
      ))}
    </ul>
  );
}

function PartsBelow({ parts }: { parts: Part[] }) {
  if (parts.length === 0) return null;
  return (
    <ul className="ml-2.25">
      {parts.map((part) => (
        // A curve to the middle of its first line, and on down to the next part
        <li
          key={part.id}
          className="relative pl-5.75 before:absolute before:top-0 before:left-0 before:h-5 before:w-4 before:rounded-bl-xl before:border-b before:border-l before:border-border not-last:after:absolute not-last:after:inset-y-0 not-last:after:left-0 not-last:after:border-l not-last:after:border-border"
        >
          <PartLine part={part} />
          <PartsBelow parts={part.parts} />
        </li>
      ))}
    </ul>
  );
}

function PartLine({ part, before }: { part: Part; before?: number }) {
  const linkTo = useLinkTo();
  const differs = part.taggings.filter(({ attr }) => attr !== "mbid");
  return (
    <div className="flex items-start gap-3">
      {before !== undefined && (
        <span className="min-w-5 py-2 text-center text-muted-foreground tabular-nums">
          {before}
        </span>
      )}
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3 gap-y-1 py-2">
        <span className={before === undefined ? undefined : "font-medium"}>{part.name}</span>
        {differs.map(({ attr, tag, value }, n) => (
          <span key={n} className="flex items-baseline gap-1.5 text-sm text-muted-foreground">
            {attr && attrLabel(attr)}
            {tag ? <TagBadge tag={tag} /> : <span className="text-foreground">{value}</span>}
          </span>
        ))}
      </div>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={<Button variant="ghost" size="icon-lg" aria-label={`More about ${part.name}`} />}
        >
          <DotsThreeIcon weight="bold" className="size-6" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem render={<Link {...linkTo(part.id)} />}>
            <ArrowSquareOutIcon /> Open
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

/** What something is part of, from the work down. */
export function Path({ path }: { path: CompRef[] }) {
  const linkTo = useLinkTo();
  return (
    <Breadcrumb>
      <BreadcrumbList>
        {path.map((comp, n) => (
          <Fragment key={comp.id}>
            {n > 0 && <BreadcrumbSeparator />}
            <BreadcrumbItem>
              <BreadcrumbLink className="py-1" render={<Link {...linkTo(comp.id)} />}>
                {comp.name}
              </BreadcrumbLink>
            </BreadcrumbItem>
          </Fragment>
        ))}
      </BreadcrumbList>
    </Breadcrumb>
  );
}

export function Section(props: { title: string; count?: number; children: ReactNode }) {
  return (
    <section className="space-y-3">
      <h2 className="text-2xl">
        {props.title}
        {props.count !== undefined && (
          <span className="ml-2 font-sans text-sm text-muted-foreground">{props.count}</span>
        )}
      </h2>
      {props.children}
    </section>
  );
}

const labels: Record<string, string> = {
  opus_no: "Opus",
  catalog_no: "Catalog number",
  mbid: "MusicBrainz",
};

/** An attr, as people say it. */
export function attrLabel(attr: string) {
  const words = attr.replaceAll("_", " ");
  return labels[attr] ?? words.charAt(0).toUpperCase() + words.slice(1);
}

/** What's said about something, by attr. Tags without one are last. */
export function Facts({
  taggings,
  mbKind,
  children,
}: {
  taggings: Tagging[];
  /** What MusicBrainz calls this kind of thing. */
  mbKind: string;
  /** More facts: `Fact`s. */
  children?: ReactNode;
}) {
  const byAttr = Map.groupBy(taggings, (tagging) => tagging.attr);
  const plain = byAttr.get(null);
  if (taggings.length === 0 && !children) return null;
  return (
    <dl className="grid grid-cols-[auto_1fr] items-baseline gap-x-6 gap-y-3">
      {[...byAttr].map(
        ([attr, all]) =>
          attr && (
            <Fact key={attr} label={attrLabel(attr)}>
              {all.map((tagging, n) => (
                <Said key={n} tagging={tagging} mbKind={mbKind} />
              ))}
            </Fact>
          )
      )}
      {children}
      {plain && (
        <Fact label="Tags">
          {plain.map((tagging, n) => (
            <Said key={n} tagging={tagging} mbKind={mbKind} />
          ))}
        </Fact>
      )}
    </dl>
  );
}

export function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="flex flex-wrap items-baseline gap-2">{children}</dd>
    </>
  );
}

function Said({
  tagging: { attr, tag, value, note },
  mbKind,
}: {
  tagging: Tagging;
  mbKind: string;
}) {
  return (
    <>
      {tag && <TagBadge tag={tag} />}
      {value &&
        (attr === "mbid" ? (
          <a
            href={`https://musicbrainz.org/${mbKind}/${value}`}
            target="_blank"
            rel="noreferrer"
            className="font-mono text-sm break-all text-primary underline-offset-4 hover:underline"
          >
            {value}
          </a>
        ) : (
          <span>{value}</span>
        ))}
      {note && <span className="text-sm text-muted-foreground">{note}</span>}
    </>
  );
}

/** 1:02:03 */
export function duration(ms: number | null) {
  if (ms === null) return null;
  const seconds = Math.round(ms / 1000);
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
  const pad = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}
