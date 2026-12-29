import type { AttrInfo, WorkRef, RecRef, Tag, Tagging } from "@/api_client";
import { isExternal, urlOf, useAttrs, Value } from "@/attrs";
import { ArrowSquareOutIcon, CaretRightIcon } from "@phosphor-icons/react";
import { Badge } from "@/components/ui/badge";
import { kinds } from "@/kind";
import { Link, linkOptions, useParams, type LinkProps } from "@tanstack/react-router";
import { Children, type ReactNode } from "react";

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

export const names = (all: { name: string }[], separator: string) =>
  all.map(({ name }) => name).join(separator);

export function TagBadge({ tag, children }: { tag: Tag; children?: ReactNode }) {
  const linkTo = useLinkTo();
  return (
    <Badge variant="secondary" render={<Link {...linkTo(tag.id)} />}>
      {tag.name}
      {children}
    </Badge>
  );
}

/** For the line under a title. "in" is only for what has this as a part, and is of the same kind, from the
 * top down. "of" is only for what this is a recording of. With `rec`, that recording is chosen on a
 * work's page. */
export function Relations(props: {
  in?: (WorkRef | RecRef)[];
  of?: (WorkRef | RecRef)[];
  rec?: string;
}) {
  const linkTo = useLinkTo();
  const all = (["of", "in"] as const).flatMap((word) => {
    const path = props[word] ?? [];
    return path.length > 0 ? [{ word, path }] : [];
  });
  if (all.length === 0) return null;
  return all.map(({ word, path }, n) => {
    const { icon: Icon } = path[0]!.id.startsWith("wrk_") ? kinds.work : kinds.rec;
    return (
      <div key={word} className="flex items-center gap-1.5">
        {word}
        <ol aria-label={word} className="flex items-center gap-1">
          <Icon className="size-4" />
          {path.map((to, depth) => (
            <li key={to.id} className="flex items-center gap-1">
              {depth > 0 && <CaretRightIcon className="size-3" />}
              <Link
                {...linkTo(to.id)}
                state={{ rec: props.rec }}
                className="py-1 hover:text-foreground"
              >
                {to.name}
              </Link>
              {depth === path.length - 1 && n < all.length - 1 && <span className="-ml-1">,</span>}
            </li>
          ))}
        </ol>
      </div>
    );
  });
}

export function Section(props: {
  title: string;
  count?: number;
  /** To the right of the title. */
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-lg">
          {props.title}
          {props.count !== undefined && (
            <span className="ml-2 text-sm font-normal text-muted-foreground">{props.count}</span>
          )}
        </h2>
        {props.action}
      </div>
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
  const { variants = [], plain = [] } = Object.groupBy(byAttr.get(null) ?? [], ({ tag }) =>
    tag?.kind === "variant" ? "variants" : "plain"
  );
  const said = [...attrs.values()].flatMap((attr) => {
    const all = byAttr.get(attr.slug);
    return all ? [{ attr, all }] : [];
  });
  const facts = said.filter(({ attr }) => !isExternal(attr));
  const external = said.filter(({ attr }) => isExternal(attr));
  return (
    <>
      {(facts.length + variants.length + plain.length > 0 ||
        Children.toArray(children).length > 0) && (
        <dl className="grid grid-cols-[auto_1fr] items-baseline gap-x-6 gap-y-3">
          {facts.map(({ attr, all }) => (
            <Fact key={attr.slug} label={attr.name}>
              {all.map((tagging, n) => (
                <Said key={n} tagging={tagging} attr={attr} />
              ))}
            </Fact>
          ))}
          {children}
          {variants.length > 0 && (
            <Fact label="Variant">
              {variants.map((tagging, n) => (
                <Said key={n} tagging={tagging} />
              ))}
            </Fact>
          )}
          {plain.length > 0 && (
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
