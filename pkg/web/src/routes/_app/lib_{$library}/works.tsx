import { ComingSoon } from "@/coming_soon";
import { MusicNotesIcon } from "@phosphor-icons/react";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/works")({
  component: () => (
    <ComingSoon
      title="Works"
      icon={MusicNotesIcon}
      text="The works in this library will be here."
    />
  ),
});
