import { Home } from "@/home";
import { Page } from "@/page";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/library")({ component: Libraries });

/** What the logo opens on a phone, and where everyone starts if there's no favorite library. */
function Libraries() {
  return (
    <Page title="amusic">
      <Home />
    </Page>
  );
}
