import type { Playable } from "@/api_client";
import { kinds } from "@/kind";
import { duration } from "@/music";
import { AddItems, MoreMenu, useIsOn, usePlay } from "@/player";
import { SpeakerHighIcon } from "@phosphor-icons/react";
import type { ReactNode } from "react";

/** A track of a work or a recording. A tap plays all of `what`, from here. */
export function TrackButton(props: {
  track: { id: string; title: string; duration_ms: number | null };
  what?: Playable;
  /** Instead of the icon. */
  before?: ReactNode;
  detail?: string;
}) {
  const { track, what, before, detail } = props;
  const play = usePlay();
  const on = useIsOn()(track.id);
  const Icon = on ? SpeakerHighIcon : kinds.track.icon;
  const content = (
    <>
      <span className="flex h-5 min-w-4 shrink-0 items-center justify-center text-muted-foreground tabular-nums">
        {on || before === undefined ? <Icon className="size-4 text-primary" /> : before}
      </span>
      <span className="min-w-0 flex-1">
        <span className={on && "font-medium text-primary"}>{track.title}</span>
        {detail && <span className="block truncate text-muted-foreground">{detail}</span>}
      </span>
      <span className="text-muted-foreground tabular-nums">{duration(track.duration_ms)}</span>
    </>
  );
  const line = "flex min-w-0 flex-1 items-start gap-2 rounded-lg py-2.5 text-left text-sm";
  if (!play || !what)
    return (
      <div className={`${line} pr-3`} data-testid="track">
        {content}
      </div>
    );
  return (
    <div className="flex items-center gap-1" data-testid="track" data-on={on ? "" : undefined}>
      <button
        className={`${line} outline-none hover:bg-muted/50 focus-visible:bg-muted active:bg-muted`}
        onClick={() => play({ what, from: track.id })}
      >
        {content}
      </button>
      <MoreMenu name={track.title}>
        <AddItems what={{ kind: "track", track_id: track.id }} />
      </MoreMenu>
    </div>
  );
}
