import { queryGetMe } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/settings/")({ component: FirstTab });

function FirstTab() {
  const me = useQuery(queryGetMe());
  if (!me.data) return <Problem error={me.error} />;
  return <Navigate to={me.data.permission.admin ? "/settings/user" : "/settings/server"} replace />;
}
