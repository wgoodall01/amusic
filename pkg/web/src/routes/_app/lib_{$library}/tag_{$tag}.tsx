import { searchWorks, searchRecs, searchReleases, type TagUse } from "@/api_client";
import { queryGetTag } from "@/api_client/@tanstack/react-query.gen";
import { useAttrs } from "@/attrs";
import { Problem } from "@/form";
import { tagKind } from "@/kind";
import {
  WorkRow,
  Fact,
  Facts,
  RecRow,
  ReleaseRow,
  Rows,
  Section,
  TagBadge,
  useLibrary,
} from "@/music";
import { Page } from "@/page";
import { MoreMenu, PlayAll, PlayItems, usePlayer } from "@/player";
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

const things = { work: "Works", rec: "Recordings", release: "Releases" };

function Use({ use, tag_id }: { use: TagUse; tag_id: string }) {
  const { library_id } = useLibrary();
  const query = { tag_id, attr: use.attr ?? "", limit: 25 };
  const title = things[use.on];
  const attr = useAttrs().get(use.attr ?? "");
  const List = { work: Works, rec: Recs, release: Releases }[use.on];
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
    searchWorks({ path: { library_id }, query: { ...query, ...page }, signal, throwOnError: true })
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
              menu={
                allowed &&
                query.attr === "composer" && (
                  <MoreMenu name={work.name}>
                    <PlayItems
                      what={{ kind: "composer", tag_id: query.tag_id }}
                      from={work.id}
                      add={{ kind: "work", work_id: work.id }}
                    />
                  </MoreMenu>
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
    searchRecs({ path: { library_id }, query: { ...query, ...page }, signal, throwOnError: true })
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

function Releases({ library_id, query }: ListProps) {
  const releases = usePages(["releases", library_id, query], (page, signal) =>
    searchReleases({
      path: { library_id },
      query: { ...query, ...page },
      signal,
      throwOnError: true,
    })
  );
  return (
    <Results list={releases}>
      {(all) => (
        <Rows>
          {all.map((release) => (
            <ReleaseRow key={release.id} release={release} by={query.tag_id} />
          ))}
        </Rows>
      )}
    </Results>
  );
}
