import { ComingSoon } from "@/coming_soon";
import { PlaylistIcon } from "@phosphor-icons/react";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/playlists")({
  component: () => (
    <ComingSoon
      title="Playlists"
      icon={PlaylistIcon}
      text="The playlists in this library will be here."
    />
  ),
});
