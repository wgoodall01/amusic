import { searchComps } from "@/api_client";
import { CompRow, Rows, useLibrary } from "@/music";
import { Page } from "@/page";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/work")({
  component: Works,
  validateSearch: searchParams,
});

function Works() {
  const { q } = Route.useSearch();
  const { library_id, name } = useLibrary();
  const works = usePages(
    ["comps", library_id, q],
    (page, signal) =>
      searchComps({ path: { library_id }, query: { q, ...page }, signal, throwOnError: true }),
    { keepPrevious: true }
  );
  return (
    <Page title="Works" within={name}>
      <SearchBox label="Search works and their parts" />
      <Results list={works} onScroll>
        {(comps) => (
          <Rows label="Works">
            {comps.map((comp) => (
              <CompRow key={comp.id} comp={comp} />
            ))}
          </Rows>
        )}
      </Results>
    </Page>
  );
}
