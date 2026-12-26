import { libraryWorkSearch, libraryRecSearch, type TagUse } from "@/api_client";
import { queryLibraryTagGet } from "@/api_client/@tanstack/react-query.gen";
import { useAttrs } from "@/attrs";
import { Problem } from "@/form";
import { tagKind } from "@/kind";
import { Fact, Facts, Rows, Section, TagBadge, useLibrary } from "@/music";
import { Page } from "@/page";
import { PlayAll, PlayItems, usePlayer } from "@/player";
import { RecRow, WorkRow } from "@/rows";
import { Results, usePages } from "@/search";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/tag_{$tag}")({ component: TagPage });

function TagPage() {
  const tag_id = `tag_${Route.useParams().tag}`;
  const { library_id } = useLibrary();
  const { data: tag, error } = useQuery(queryLibraryTagGet({ path: { library_id, tag_id } }));
  if (!tag)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  const composed = tag.uses.some(({ on, attr }) => on === "work" && attr === "composer");
  return (
    <Page
      kind={tagKind(tag.kind)}
      title={tag.name}
      actions={composed && <PlayAll what={{ kind: "composer", tag_id }} />}
    >
      {tag.notes && <p>{tag.notes}</p>}
      <Facts taggings={tag.taggings}>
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

const things = { work: "Works", rec: "Recordings" };

function Use({ use, tag_id }: { use: TagUse; tag_id: string }) {
  const { library_id } = useLibrary();
  const query = { tag_id, attr: use.attr ?? "", limit: 25 };
  const title = things[use.on];
  const attr = useAttrs().get(use.attr ?? "");
  const List = { work: Works, rec: Recs }[use.on];
  return (
    <Section title={attr ? `${title} as ${attr.name.toLowerCase()}` : title} count={use.count}>
      <List library_id={library_id} query={query} />
    </Section>
  );
}

type ListProps = { library_id: string; query: { tag_id: string; attr: string; limit: number } };

function Works({ library_id, query }: ListProps) {
  const { allowed } = usePlayer();
  const works = usePages(["works", library_id, query], (page, signal) =>
    libraryWorkSearch({
      path: { library_id },
      query: { ...query, ...page },
      signal,
      throwOnError: true,
    })
  );
  return (
    <Results list={works}>
      {(all) => (
        <Rows>
          {all.map((work) => (
            <WorkRow
              key={work.id}
              work={work}
              by={query.tag_id}
              items={
                allowed &&
                query.attr === "composer" && (
                  <PlayItems
                    what={{ kind: "composer", tag_id: query.tag_id }}
                    from={work.id}
                    add={{ kind: "work", work_id: work.id }}
                  />
                )
              }
            />
          ))}
        </Rows>
      )}
    </Results>
  );
}

function Recs({ library_id, query }: ListProps) {
  const recs = usePages(["recs", library_id, query], (page, signal) =>
    libraryRecSearch({
      path: { library_id },
      query: { ...query, ...page },
      signal,
      throwOnError: true,
    })
  );
  return (
    <Results list={recs}>
      {(all) => (
        <Rows>
          {all.map((rec) => (
            <RecRow key={rec.id} rec={rec} by={query.tag_id} />
          ))}
        </Rows>
      )}
    </Results>
  );
}
