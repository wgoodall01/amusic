import type { RecInfo, WorkInfo } from "@/api_client";
import { useListed } from "@/attrs";
import { GoTo, MoreMenu } from "@/menu";
import { duration, names, Row } from "@/music";
import type { ReactNode } from "react";

/** Doesn't say again that it has the tag with the id `by`, on that tag's page. */
export function WorkRow(props: { work: WorkInfo; by?: string; items?: ReactNode }) {
  const { work, by, items } = props;
  const listed = useListed();
  const detail = [...listed([...work.taggings, ...work.inherited], by), names(work.path, " › ")];
  return (
    <Row
      to={work.id}
      title={work.name}
      detail={detail.filter(Boolean).join(" · ")}
      menu={
        <MoreMenu name={work.name}>
          {items}
          <GoTo id={work.id} whole={work.path.length === 0} />
        </MoreMenu>
      }
    />
  );
}

export function RecRow({ rec, by }: { rec: RecInfo; by?: string }) {
  const listed = useListed();
  // Who performs it, and when, is in both
  const more = listed(rec.taggings, by).filter((text) => !rec.by.includes(text));
  return (
    <Row
      to={rec.id}
      title={rec.name}
      detail={[rec.kind === "missing_track" && "Missing", rec.by, ...more, names(rec.path, " › ")]
        .filter(Boolean)
        .join(" · ")}
      after={duration(rec.duration_ms)}
      menu={
        <MoreMenu name={rec.name}>
          <GoTo id={rec.id} whole={rec.path.length === 0} />
        </MoreMenu>
      }
    />
  );
}
