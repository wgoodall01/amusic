import { usePermission } from "@/settings";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/settings/")({ component: First });

function First() {
  const params = Route.useParams();
  const to = usePermission()?.admin
    ? "/lib_{$library}/settings/general"
    : "/lib_{$library}/settings/attribute";
  return <Navigate to={to} params={params} replace />;
}
