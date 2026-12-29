import { libraryWorkSearch } from "@/api_client";
import { Rows, useLibrary } from "@/music";
import { Page } from "@/page";
import { WorkRow } from "@/rows";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/work")({
  component: Works,
  validateSearch: searchParams,
});

function Works() {
  const { q } = Route.useSearch();
  const { library_id } = useLibrary();
  const works = usePages(
    ["works", library_id, q],
    (page, signal) =>
      libraryWorkSearch({
        path: { library_id },
        query: { q, ...page },
        signal,
        throwOnError: true,
      }),
    { keepPrevious: true }
  );
  return (
    <Page title="Works" hideTitle>
      <SearchBox label="Search works and their parts" />
      <Results list={works} onScroll>
        {(works) => (
          <Rows label="Works">
            {works.map((work) => (
              <WorkRow key={work.id} work={work} />
            ))}
          </Rows>
        )}
      </Results>
    </Page>
  );
}
