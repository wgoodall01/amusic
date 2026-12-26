import type { AttrInfo, WorkInfo, WorkRef, RecInfo, ReleaseInfo, Tag, Tagging } from "@/api_client";
import { isExternal, urlOf, useAttrs, useListed, Value } from "@/attrs";
import { ArrowSquareOutIcon } from "@phosphor-icons/react";
import { Badge } from "@/components/ui/badge";
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbSeparator,
} from "@/components/ui/breadcrumb";
import { Link, linkOptions, useParams, type LinkProps } from "@tanstack/react-router";
import { Children, Fragment, type ReactNode } from "react";

/** The library that we're in. */
export function useLibrary() {
  const { library } = useParams({ from: "/_app/lib_{$library}" });
  return { library_id: `lib_${library}` };
}

/** Links to the page of something in this library, by its id. */
export function useLinkTo() {
  const { library_id } = useLibrary();
  return (id: string) => pageOf(library_id, id);
}

/** Links to the page of something in any library. Ids are never nested in an address. */
export function pageOf(library_id: string, id: string): LinkProps {
  const library = library_id.replace(/^lib_/, "");
  const [kind, rest = ""] = id.split("_");
  switch (kind) {
    case "wrk":
      return linkOptions({ to: "/lib_{$library}/wrk_{$work}", params: { library, work: rest } });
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
  /** A `MoreMenu`. It can't be in the link. */
  menu?: ReactNode;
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
    <li className="flex items-center">
      {props.to ? (
        <Link
          {...linkTo(props.to)}
          className={`${line} min-w-0 flex-1 outline-none hover:bg-muted/50 focus-visible:bg-muted active:bg-muted`}
        >
          {content}
        </Link>
      ) : (
        <div className={`${line} min-w-0 flex-1`}>{content}</div>
      )}
      {props.menu && <div className="pr-1">{props.menu}</div>}
    </li>
  );
}

const names = (all: { name: string }[], separator: string) =>
  all.map(({ name }) => name).join(separator);

/** Doesn't say again that it has the tag with the id `by`, on that tag's page. */
export function WorkRow(props: { work: WorkInfo; by?: string; menu?: ReactNode }) {
  const { work, by, menu } = props;
  const listed = useListed();
  const detail = [...listed([...work.taggings, ...work.inherited], by), names(work.path, " › ")];
  return (
    <Row to={work.id} title={work.name} detail={detail.filter(Boolean).join(" · ")} menu={menu} />
  );
}

export function RecRow(props: { rec: RecInfo; before?: ReactNode; by?: string; menu?: ReactNode }) {
  const { rec, before, by, menu } = props;
  const listed = useListed();
  const works = rec.works.map((work) => names([...work.path, work], " › ")).join(", ");
  // Its name often has the year already
  const more = listed(rec.taggings, by).filter((text) => !rec.name.includes(text));
  return (
    <Row
      to={rec.id}
      before={before}
      title={works || rec.name}
      detail={[...(works ? [rec.name] : []), ...more].join(" · ")}
      after={duration(rec.duration_ms)}
      menu={menu}
    />
  );
}

export function ReleaseRow({ release, by }: { release: ReleaseInfo; by?: string }) {
  const listed = useListed();
  return (
    <Row to={release.id} title={release.name} detail={listed(release.taggings, by).join(" · ")} />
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

/** What something is part of, from the whole work down. With `rec`, that recording is chosen there. */
export function Path({ path, rec }: { path: WorkRef[]; rec?: string }) {
  const linkTo = useLinkTo();
  return (
    <Breadcrumb>
      <BreadcrumbList>
        {path.map((work, n) => (
          <Fragment key={work.id}>
            {n > 0 && <BreadcrumbSeparator />}
            <BreadcrumbItem>
              <BreadcrumbLink
                className="py-1"
                render={<Link {...linkTo(work.id)} state={{ rec }} />}
              >
                {work.name}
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

/** What's said about something, by attribute. Tags without one are last, and then links to other sites. */
export function Facts({
  taggings,
  children,
}: {
  taggings: Tagging[];
  /** More facts: `Fact`s. */
  children?: ReactNode;
}) {
  const attrs = useAttrs();
  const byAttr = Map.groupBy(taggings, (tagging) => tagging.attr);
  const plain = byAttr.get(null);
  const said = [...attrs.values()].flatMap((attr) => {
    const all = byAttr.get(attr.slug);
    return all ? [{ attr, all }] : [];
  });
  const facts = said.filter(({ attr }) => !isExternal(attr));
  const external = said.filter(({ attr }) => isExternal(attr));
  return (
    <>
      {(facts.length > 0 || plain || Children.toArray(children).length > 0) && (
        <dl className="grid grid-cols-[auto_1fr] items-baseline gap-x-6 gap-y-3">
          {facts.map(({ attr, all }) => (
            <Fact key={attr.slug} label={attr.name}>
              {all.map((tagging, n) => (
                <Said key={n} tagging={tagging} attr={attr} />
              ))}
            </Fact>
          ))}
          {children}
          {plain && (
            <Fact label="Tags">
              {plain.map((tagging, n) => (
                <Said key={n} tagging={tagging} />
              ))}
            </Fact>
          )}
        </dl>
      )}
      {external.length > 0 && (
        <ul aria-label="Links" className="flex flex-wrap gap-2">
          {external.flatMap(({ attr, all }) =>
            all.map(({ value, note }, n) => (
              <li key={`${attr.slug} ${n}`}>
                <Badge
                  variant="outline"
                  render={
                    <a href={urlOf(attr, value ?? "")} target="_blank" rel="noreferrer">
                      {note ? `${attr.name} (${note})` : attr.name}
                      <ArrowSquareOutIcon data-icon="inline-end" />
                    </a>
                  }
                />
              </li>
            ))
          )}
        </ul>
      )}
    </>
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

function Said({ tagging: { tag, value, note }, attr }: { tagging: Tagging; attr?: AttrInfo }) {
  return (
    <>
      {tag && <TagBadge tag={tag} />}
      {value && <Value attr={attr} value={value} />}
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
