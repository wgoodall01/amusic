import { usePlayer, useSmall } from "@/player";
import { PlayerPanel, useLeave } from "@/player_panel";
import { createFileRoute } from "@tanstack/react-router";
import { useEffect } from "react";

/** The player, where there's no room for it beside another page. */
export const Route = createFileRoute("/_app/player")({ component: PlayerPage });

function PlayerPage() {
  const { allowed, setOpen } = usePlayer();
  const small = useSmall();
  const leave = useLeave();
  useEffect(() => {
    if (small) return;
    setOpen(true);
    leave();
    // Only when the window becomes wide enough
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [small]);
  if (!allowed || !small) return null;
  return <PlayerPanel close={leave} className="absolute inset-0 mx-auto max-w-2xl" />;
}
