import type { CompInfo, CompRef, RecInfo, ReleaseInfo, Tag, Tagging } from "@/api_client";
import { Badge } from "@/components/ui/badge";
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbSeparator,
} from "@/components/ui/breadcrumb";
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

/** One line of a list. With `to`, it leads to a page. */
export function Row(props: {
  to?: string;
  before?: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  after?: ReactNode;
}) {
  const linkTo = useLinkTo();
  const line = "flex min-h-14 items-center gap-4 px-4 py-2.5";
  const content = (
    <>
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
    </>
  );
  return (
    <li>
      {props.to ? (
        <Link
          {...linkTo(props.to)}
          className={`${line} outline-none hover:bg-muted/50 focus-visible:bg-muted active:bg-muted`}
        >
          {content}
        </Link>
      ) : (
        <div className={line}>{content}</div>
      )}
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

export function RecRow({ rec, before }: { rec: RecInfo; before?: ReactNode }) {
  const comps = rec.comps.map((comp) => names([...comp.path, comp], " › ")).join(", ");
  return (
    <Row
      to={rec.id}
      before={before}
      title={comps || rec.name}
      detail={comps && rec.name}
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

/** What something is part of, from the work down. With `rec`, that recording is chosen there. */
export function Path({ path, rec }: { path: CompRef[]; rec?: string }) {
  const linkTo = useLinkTo();
  return (
    <Breadcrumb>
      <BreadcrumbList>
        {path.map((comp, n) => (
          <Fragment key={comp.id}>
            {n > 0 && <BreadcrumbSeparator />}
            <BreadcrumbItem>
              <BreadcrumbLink
                className="py-1"
                render={<Link {...linkTo(comp.id)} state={{ rec }} />}
              >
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
