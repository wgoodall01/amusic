import { watchPlayers, type PlayerChange, type PlayerInfo } from "@/api_client";
import { queryGetMe, queryGetPlayerQueue } from "@/api_client/@tanstack/react-query.gen";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

// What the players are doing, which the server says as it happens.

/** A player, and when we heard this about it, by this device's clock. */
export type LivePlayer = PlayerInfo & { heardAt: number };

type Heard = {
  /** Undefined until the first time. */
  all?: LivePlayer[];
  /** If not, `all` is what it was before. */
  connected: boolean;
};

/** The server says something at least every 15 seconds, even if it's nothing. */
const SILENCE = 40_000;

export function usePlayerStream(allowed: boolean): Heard {
  const queryClient = useQueryClient();
  const [heard, setHeard] = useState<Heard>({ connected: false });

  useEffect(() => {
    if (!allowed) return;
    const stop = new AbortController();
    const hear = (change: PlayerChange) => {
      if (change.kind === "queue") {
        const query = queryGetPlayerQueue({ path: { player_id: change.player_id } });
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
    async function follow() {
      while (!stop.signal.aborted) {
        await listen(hear, stop.signal);
        if (stop.signal.aborted) return;
        setHeard(({ all }) => ({ all, connected: false }));
        // If that's because the session is over, this finds out, and leads to the login
        void queryClient.invalidateQueries({ queryKey: queryGetMe().queryKey });
        await new Promise((done) => setTimeout(done, 1000));
      }
    }
    void follow();
    return () => stop.abort();
  }, [allowed, queryClient]);

  return heard;
}

/** Until the connection ends, or seems dead: a device that slept may not notice that by itself. */
async function listen(hear: (change: PlayerChange) => void, stop: AbortSignal) {
  const hangUp = new AbortController();
  let last = Date.now();
  const check = () => {
    if (Date.now() - last > SILENCE) hangUp.abort();
  };
  const timer = setInterval(check, 5000);
  document.addEventListener("visibilitychange", check);
  try {
    const { stream } = await watchPlayers({
      signal: AbortSignal.any([stop, hangUp.signal]),
      sseMaxRetryAttempts: 1,
      onSseEvent: () => (last = Date.now()),
    });
    for await (const change of stream) hear(change);
  } finally {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", check);
  }
}
