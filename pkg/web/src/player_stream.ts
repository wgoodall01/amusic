import { playerWatch, type PlayerChange, type PlayerInfo } from "@/api_client";
import { queryMeGet, queryPlayerQueueGet } from "@/api_client/@tanstack/react-query.gen";
import { follow } from "@/live";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

// What the players are doing, which the server says as it happens.

/** A player, and when we heard this about it, by this device's clock. */
export type LivePlayer = PlayerInfo & { heardAt: number };

/** Whose music it plays, if that's another player's. */
export const leaderOf = ({ playback_state }: PlayerInfo) =>
  playback_state?.kind === "follower" ? playback_state.leader_id : undefined;

/** What it's doing. Null for one that follows another, and one that hasn't said. */
export const nowOn = (player?: PlayerInfo) =>
  player?.playback_state?.kind === "leader" ? player.playback_state.now : null;

export const volumeOf = ({ playback_state }: PlayerInfo) => playback_state?.volume ?? null;

type Heard = {
  /** Undefined until the first time. */
  all?: LivePlayer[];
  /** If not, `all` is what it was before. */
  connected: boolean;
};

export function usePlayerStream(allowed: boolean): Heard {
  const queryClient = useQueryClient();
  const [heard, setHeard] = useState<Heard>({ connected: false });

  useEffect(() => {
    if (!allowed) return;
    const stop = new AbortController();
    const hear = (change: PlayerChange) => {
      if (change.kind === "queue") {
        const query = queryPlayerQueueGet({ path: { player_id: change.player_id } });
        void queryClient.invalidateQueries({ queryKey: query.queryKey });
        return;
      }
      const heardAt = Date.now();
      setHeard(({ all = [] }) => ({
        connected: true,
        all:
          change.kind === "players"
            ? change.players.map((player) => ({ ...player, heardAt }))
            : all.map((player) =>
                player.id === change.player.id ? { ...change.player, heardAt } : player
              ),
      }));
    };
    void follow({
      connect: playerWatch,
      hear,
      lost: () => {
        setHeard(({ all }) => ({ all, connected: false }));
        // If that's because the session is over, this finds out, and leads to the login
        void queryClient.invalidateQueries({ queryKey: queryMeGet().queryKey });
      },
      stop: stop.signal,
    });
    return () => stop.abort();
  }, [allowed, queryClient]);

  return heard;
}
