import { searchTags } from "@/api_client";
import { Row, Rows, useLibrary } from "@/music";
import { Page } from "@/page";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/composer")({
  component: Composers,
  validateSearch: searchParams,
});

function Composers() {
  const { q } = Route.useSearch();
  const { library_id, name } = useLibrary();
  const query = { q, attr: "composer" };
  const composers = usePages(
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
  return (
    <Page title="Composers" within={name}>
      <SearchBox label="Search composers" />
      <Results list={composers} onScroll>
        {(tags) => (
          <Rows label="Composers">
            {tags.map((tag) => (
              <Row
                key={tag.id}
                to={tag.id}
                title={tag.sort_name ?? tag.name}
                after={`${tag.uses} ${tag.uses === 1 ? "work" : "works"}`}
              />
            ))}
          </Rows>
        )}
      </Results>
    </Page>
  );
}
