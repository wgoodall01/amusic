import { queryGetRelease } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { Facts, RecRow, Rows, Section, useLibrary } from "@/music";
import { Page } from "@/page";
import { MoreMenu, PlayAll, PlayItems, usePlayer } from "@/player";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/rel_{$release}")({
  component: ReleasePage,
});

function ReleasePage() {
  const release_id = `rel_${Route.useParams().release}`;
  const { library_id } = useLibrary();
  const { allowed } = usePlayer();
  const { data: release, error } = useQuery(queryGetRelease({ path: { library_id, release_id } }));
  if (!release)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  const what = { kind: "release" as const, release_id };
  return (
    <Page
      kind={kinds.release}
      title={release.name}
      actions={release.recs.length > 0 && <PlayAll what={what} />}
    >
      {release.notes && <p>{release.notes}</p>}
      <Facts taggings={release.taggings} />
      <Section title="Recordings">
        <Rows label="Recordings">
          {release.recs.map((rec, n) => (
            <RecRow
              key={rec.id}
              rec={rec}
              before={n + 1}
              menu={
                allowed && (
                  <MoreMenu name={rec.name}>
                    <PlayItems what={what} from={rec.id} add={{ kind: "rec", rec_id: rec.id }} />
                  </MoreMenu>
                )
              }
            />
          ))}
        </Rows>
      </Section>
    </Page>
  );
}
