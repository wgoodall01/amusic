import { searchReleases } from "@/api_client";
import { ReleaseRow, Rows, useLibrary } from "@/music";
import { Page } from "@/page";
import { Results, SearchBox, searchParams, usePages } from "@/search";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/release")({
  component: Releases,
  validateSearch: searchParams,
});

function Releases() {
  const { q } = Route.useSearch();
  const { library_id, name } = useLibrary();
  const releases = usePages(
    ["releases", library_id, q],
    (page, signal) =>
      searchReleases({ path: { library_id }, query: { q, ...page }, signal, throwOnError: true }),
    { keepPrevious: true }
  );
  return (
    <Page title="Releases" within={name}>
      <SearchBox label="Search releases" />
      <Results list={releases} onScroll>
        {(all) => (
          <Rows label="Releases">
            {all.map((release) => (
              <ReleaseRow key={release.id} release={release} />
            ))}
          </Rows>
        )}
      </Results>
    </Page>
  );
}
