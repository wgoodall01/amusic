import { Settings, Tab } from "@/settings";
import { createFileRoute, linkOptions } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/settings")({
  component: LibrarySettings,
});

function LibrarySettings() {
  const params = Route.useParams();
  return (
    <Settings
      title="Library Settings"
      tabs={
        <Tab link={linkOptions({ to: "/lib_{$library}/settings/general", params })}>General</Tab>
      }
    />
  );
}
