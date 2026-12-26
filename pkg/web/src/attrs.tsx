import type { AttrInfo, AttrKind, NodeKind, Tagging } from "@/api_client";
import { queryGetLibraryConfig } from "@/api_client/@tanstack/react-query.gen";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { useMemo } from "react";

// The API returns what's said as it is. How to show it is in the library's config.

/** The attributes of the library that we're in, by slug, in the order to show them. The layout of a
 * library only shows its pages once they're here. */
export function useAttrs(): Map<string, AttrInfo> {
  const { library } = useParams({ from: "/_app/lib_{$library}" });
  const { data } = useQuery(queryGetLibraryConfig({ path: { library_id: `lib_${library}` } }));
  return useMemo(() => new Map(data?.attrs.map((attr) => [attr.slug, attr])), [data]);
}

const fill = (format: string, value: string) => format.replace("{}", () => value);

/** Whether an attribute is only a way to somewhere else: its values, such as ids, say nothing to people. */
export const isExternal = (attr?: AttrInfo) => !!attr?.url_format && !attr.display_format;

export const urlOf = (attr: AttrInfo, value: string) =>
  fill(attr.url_format ?? "", encodeURIComponent(value));

/** A value, as its attribute shows it. */
export function Value({ attr, value }: { attr?: AttrInfo; value: string }) {
  const text = attr?.display_format ? fill(attr.display_format, value) : value;
  if (!attr?.url_format) return <span className="text-foreground">{text}</span>;
  return (
    <a
      href={urlOf(attr, value)}
      target="_blank"
      rel="noreferrer"
      className="break-all text-primary underline-offset-4 hover:underline"
    >
      {text}
    </a>
  );
}

/** Says what a list shows of something, by its taggings. Leaves out the tag with the id `by`, for a page
 * of its own. */
export function useListed() {
  const attrs = useAttrs();
  const listed = [...attrs.values()]
    .flatMap(({ slug, list_format }) => (list_format ? [{ slug, ...list_format }] : []))
    .sort((a, b) => a.sort - b.sort);
  return (taggings: Tagging[], by?: string) =>
    listed.flatMap(({ slug, format }) => {
      const said = taggings.filter(({ attr, tag }) => attr === slug && (!tag || tag.id !== by));
      const values = said.map(({ tag, value }) => tag?.name ?? value ?? "");
      return values.length > 0 ? [fill(format, values.join(", "))] : [];
    });
}

export const nodeKinds: Record<NodeKind, string> = {
  comp: "Works",
  rec: "Recordings",
  track: "Tracks",
  release: "Releases",
  tag: "Tags",
};

export const attrKinds: Record<AttrKind, string> = {
  tag: "Tag",
  text: "Text",
  number: "Number",
  date: "Date",
};

export const tagKinds = {
  person: "People",
  group: "Groups",
  genre: "Genres",
  type: "Types",
  period: "Periods",
  key: "Keys",
  instrument: "Instruments",
};
