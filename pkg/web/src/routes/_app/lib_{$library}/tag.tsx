import { searchTags } from "@/api_client";
import { Section, TagBadge, useLibrary } from "@/music";
import { Page } from "@/page";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/tag")({
  component: Tags,
  validateSearch: searchParams,
});

const kinds = {
  genre: "Genres",
  type: "Types",
  period: "Periods",
  key: "Keys",
  instrument: "Instruments",
  "": "Other",
  group: "Groups",
  person: "People",
};

function Tags() {
  const { name } = useLibrary();
  return (
    <Page title="Tags" within={name}>
      <SearchBox label="Search tags" />
      {Object.entries(kinds).map(([kind, title]) => (
        <Kind key={kind} kind={kind} title={title} />
      ))}
    </Page>
  );
}

function Kind({ kind, title }: { kind: string; title: string }) {
  const { q } = Route.useSearch();
  const { library_id } = useLibrary();
  const query = { q, kind };
  const tags = usePages(
    ["tags", library_id, query],
    (page, signal) =>
      searchTags({
        path: { library_id },
        query: { ...query, ...page },
        signal,
        throwOnError: true,
      }),
    { keepPrevious: true }
  );
  if (tags.data?.pages[0]?.records.length === 0) return null;
  return (
    <Section title={title}>
      <Results list={tags}>
        {(all) => (
          <div className="flex flex-wrap gap-2">
            {all.map((tag) => (
              <TagBadge key={tag.id} tag={tag}>
                <span className="text-muted-foreground tabular-nums">{tag.uses}</span>
              </TagBadge>
            ))}
          </div>
        )}
      </Results>
    </Section>
  );
}
