import { ComingSoon } from "@/coming_soon";
import { PenNibIcon } from "@phosphor-icons/react";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/composers")({
  component: () => (
    <ComingSoon
      title="Composers"
      icon={PenNibIcon}
      text="The composers in this library will be here."
    />
  ),
});
