import { queryGetRelease } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { Facts, RecRow, Rows, Section, useLibrary } from "@/music";
import { Page } from "@/page";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/rel_{$release}")({
  component: ReleasePage,
});

function ReleasePage() {
  const release_id = `rel_${Route.useParams().release}`;
  const { library_id } = useLibrary();
  const { data: release, error } = useQuery(queryGetRelease({ path: { library_id, release_id } }));
  if (!release)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  return (
    <Page kind={kinds.release} title={release.name}>
      {release.notes && <p>{release.notes}</p>}
      <Facts taggings={release.taggings} mbKind="release" />
      <Section title="Recordings">
        <Rows label="Recordings">
          {release.recs.map((rec, n) => (
            <RecRow key={rec.id} rec={rec} before={n + 1} plays />
          ))}
        </Rows>
      </Section>
    </Page>
  );
}
