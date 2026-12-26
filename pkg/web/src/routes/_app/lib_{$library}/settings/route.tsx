import { Settings, Tab, usePermission } from "@/settings";
import { createFileRoute, linkOptions } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/settings")({
  component: LibrarySettings,
});

function LibrarySettings() {
  const params = Route.useParams();
  const admin = usePermission()?.admin;
  return (
    <Settings
      title="Library Settings"
      need="write"
      tabs={
        <>
          {admin && (
            <Tab link={linkOptions({ to: "/lib_{$library}/settings/general", params })}>
              General
            </Tab>
          )}
          <Tab link={linkOptions({ to: "/lib_{$library}/settings/attribute", params })}>
            Attributes
          </Tab>
        </>
      }
    />
  );
}
