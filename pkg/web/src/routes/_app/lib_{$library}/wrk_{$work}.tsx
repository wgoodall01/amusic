import { queryLibraryWorkGet } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { Facts, Path, Section, useLibrary } from "@/music";
import { Page } from "@/page";
import { PlayAll } from "@/player";
import { Parts, RecChoice, useChosenRec } from "@/parts";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

// A work, or a part of one at any depth
export const Route = createFileRoute("/_app/lib_{$library}/wrk_{$work}")({ component: WorkPage });

function WorkPage() {
  const work_id = `wrk_${Route.useParams().work}`;
  const { library_id } = useLibrary();
  const { data: work, error } = useQuery(queryLibraryWorkGet({ path: { library_id, work_id } }));
  const rec = useChosenRec(work?.recs ?? []);
  if (!work)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  return (
    <Page
      kind={work.path.length > 0 ? kinds.part : kinds.work}
      title={work.name}
      within={work.path.length > 0 && <Path path={work.path} rec={rec?.id} />}
      actions={
        rec && (
          <PlayAll
            what={{ kind: "work", work_id: work.id, rec_id: rec.id }}
            whole={work.path.length === 0}
          />
        )
      }
    >
      {work.notes && <p>{work.notes}</p>}
      <Facts taggings={[...work.taggings, ...work.inherited]} />
      {rec && (
        <Section title="Recordings">
          <RecChoice work={work.id} recs={work.recs} chosen={rec} />
        </Section>
      )}
      {(rec || work.parts.length > 0) && (
        <Section title={work.parts.length > 0 ? "Parts" : "Tracks"}>
          <Parts id={work.id} parts={work.parts} rec={rec} />
        </Section>
      )}
    </Page>
  );
}
