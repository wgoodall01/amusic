import { libraryWorkSearch, libraryRecSearch, type TagUse } from "@/api_client";
import { queryLibraryTagGet } from "@/api_client/@tanstack/react-query.gen";
import { useAttrs } from "@/attrs";
import { Problem } from "@/form";
import { tagKind } from "@/kind";
import { Fact, Facts, Rows, Section, TagBadge, useLibrary } from "@/music";
import { Page } from "@/page";
import { PlayAll, PlayItems, PlaySection, usePlayer } from "@/player";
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
  // Of a composer, what they wrote, and not what they also perform
  const composed = tag.uses.some(({ on, attr }) => on === "work" && attr === "composer");
  return (
    <Page
      kind={tagKind(tag.kind)}
      title={tag.name}
      actions={
        tag.uses.length > 0 && (
          <PlayAll what={{ kind: "tag", tag_id, attr: composed ? "composer" : undefined }} />
        )
      }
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
  const query = { tag_id, attr: use.attr ?? "" };
  const attr = useAttrs().get(use.attr ?? "");
  const title = attr ? `${things[use.on]} as ${attr.name.toLowerCase()}` : things[use.on];
  const List = { work: Works, rec: Recs }[use.on];
  return (
    <Section
      title={title}
      count={use.count}
      action={<PlaySection what={{ kind: "tag", ...query, on: use.on }} name={title} />}
    >
      <List
        library_id={library_id}
        query={query}
        showAll={`Show all ${use.count} ${things[use.on].toLowerCase()}`}
      />
    </Section>
  );
}

type ListProps = {
  library_id: string;
  query: { tag_id: string; attr: string };
  showAll: string;
};

/** A few at first, and then the rest in as few requests as the API allows. */
const limit = (page: { cursor: string }) => (page.cursor ? 200 : 20);

function Works({ library_id, query, showAll }: ListProps) {
  const { allowed } = usePlayer();
  const works = usePages(["works", library_id, query], (page, signal) =>
    libraryWorkSearch({
      path: { library_id },
      query: { ...query, ...page, limit: limit(page) },
      signal,
      throwOnError: true,
    })
  );
  return (
    <Results list={works} showAll={showAll}>
      {(all, last) => (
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
                    what={{ kind: "tag", tag_id: query.tag_id, attr: "composer" }}
                    from={work.id}
                    add={{ kind: "work", work_id: work.id }}
                  />
                )
              }
            />
          ))}
          {last}
        </Rows>
      )}
    </Results>
  );
}

function Recs({ library_id, query, showAll }: ListProps) {
  const recs = usePages(["recs", library_id, query], (page, signal) =>
    libraryRecSearch({
      path: { library_id },
      query: { ...query, ...page, limit: limit(page) },
      signal,
      throwOnError: true,
    })
  );
  return (
    <Results list={recs} showAll={showAll}>
      {(all, last) => (
        <Rows>
          {all.map((rec) => (
            <RecRow key={rec.id} rec={rec} by={query.tag_id} />
          ))}
          {last}
        </Rows>
      )}
    </Results>
  );
}
