import { libraryRecSearch } from "@/api_client";
import { Rows, useLibrary } from "@/music";
import { Page } from "@/page";
import { RecRow } from "@/rows";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/rec")({
  component: Recs,
  validateSearch: searchParams,
});

function Recs() {
  const { q } = Route.useSearch();
  const { library_id } = useLibrary();
  const recs = usePages(
    ["recs", library_id, q],
    (page, signal) =>
      libraryRecSearch({ path: { library_id }, query: { q, ...page }, signal, throwOnError: true }),
    { keepPrevious: true }
  );
  return (
    <Page title="Recordings" hideTitle>
      <SearchBox label="Search recordings and their tracks" />
      <Results list={recs} onScroll>
        {(all) => (
          <Rows label="Recordings">
            {all.map((rec) => (
              <RecRow key={rec.id} rec={rec} />
            ))}
          </Rows>
        )}
      </Results>
    </Page>
  );
}
