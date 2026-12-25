import { searchComps, searchRecs, type TagUse } from "@/api_client";
import { queryGetTag } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import {
  attrLabel,
  CompRow,
  Fact,
  Facts,
  RecRow,
  Rows,
  Section,
  TagBadge,
  useLibrary,
} from "@/music";
import { Page } from "@/page";
import { Results, usePages } from "@/search";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/tag_{$tag}")({ component: TagPage });

function TagPage() {
  const tag_id = `tag_${Route.useParams().tag}`;
  const { library_id } = useLibrary();
  const { data: tag, error } = useQuery(queryGetTag({ path: { library_id, tag_id } }));
  if (!tag)
    return (
      <main className="p-8">
        <Problem error={error} />
      </main>
    );
  return (
    <Page title={tag.name} within={attrLabel(tag.kind ?? "tag")}>
      {tag.notes && <p>{tag.notes}</p>}
      <Facts taggings={tag.taggings} mbKind="artist">
        {tag.implies.length > 0 && (
          <Fact label="Part of">
            {tag.implies.map((other) => (
              <TagBadge key={other.id} tag={other} />
            ))}
          </Fact>
        )}
        {tag.implied_by.length > 0 && (
          <Fact label="Includes">
            {tag.implied_by.map((other) => (
              <TagBadge key={other.id} tag={other} />
            ))}
          </Fact>
        )}
      </Facts>
      {tag.uses.map((use) => (
        <Use key={`${tag_id} ${use.on} ${use.attr}`} use={use} tag_id={tag_id} />
      ))}
    </Page>
  );
}

function Use({ use, tag_id }: { use: TagUse; tag_id: string }) {
  const { library_id } = useLibrary();
  const query = { tag_id, attr: use.attr ?? "", limit: 25 };
  const comp = use.on === "comp";
  const comps = usePages(
    ["comps", library_id, query],
    (page, signal) =>
      searchComps({
        path: { library_id },
        query: { ...query, ...page },
        signal,
        throwOnError: true,
      }),
    { enabled: comp }
  );
  const recs = usePages(
    ["recs", library_id, query],
    (page, signal) =>
      searchRecs({
        path: { library_id },
        query: { ...query, ...page },
        signal,
        throwOnError: true,
      }),
    { enabled: !comp }
  );
  const things = comp ? "Works" : "Recordings";
  return (
    <Section title={use.attr ? `${things} as ${use.attr}` : things} count={use.count}>
      {comp ? (
        <Results list={comps}>
          {(all) => (
            <Rows>
              {all.map((comp) => (
                <CompRow key={comp.id} comp={comp} by={tag_id} />
              ))}
            </Rows>
          )}
        </Results>
      ) : (
        <Results list={recs}>
          {(all) => (
            <Rows>
              {all.map((rec) => (
                <RecRow key={rec.id} rec={rec} plays />
              ))}
            </Rows>
          )}
        </Results>
      )}
    </Section>
  );
}
