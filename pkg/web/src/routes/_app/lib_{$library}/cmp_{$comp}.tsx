import { queryGetComp } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { Fact, Facts, Path, Section, TagBadge, useLibrary } from "@/music";
import { Page } from "@/page";
import { Parts, RecChoice, useChosenRec } from "@/parts";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

// A work, or a part of one at any depth
export const Route = createFileRoute("/_app/lib_{$library}/cmp_{$comp}")({ component: CompPage });

function CompPage() {
  const comp_id = `cmp_${Route.useParams().comp}`;
  const { library_id } = useLibrary();
  const { data: comp, error } = useQuery(queryGetComp({ path: { library_id, comp_id } }));
  const rec = useChosenRec(comp?.recs ?? []);
  if (!comp)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  const inherited = !comp.taggings.some((tagging) => tagging.attr === "composer");
  return (
    <Page
      kind={comp.path.length > 0 ? kinds.part : kinds.work}
      title={comp.name}
      within={comp.path.length > 0 && <Path path={comp.path} rec={rec?.id} />}
    >
      {comp.notes && <p>{comp.notes}</p>}
      <Facts taggings={comp.taggings} mbKind="work">
        {inherited && comp.composers.length > 0 && (
          <Fact label="Composer">
            {comp.composers.map((tag) => (
              <TagBadge key={tag.id} tag={tag} />
            ))}
          </Fact>
        )}
      </Facts>
      {rec && (
        <Section title="Recordings">
          <RecChoice recs={comp.recs} chosen={rec} />
        </Section>
      )}
      {(rec || comp.parts.length > 0) && (
        <Section title={comp.parts.length > 0 ? "Parts" : "Tracks"}>
          <Parts id={comp.id} parts={comp.parts} rec={rec} />
        </Section>
      )}
    </Page>
  );
}
