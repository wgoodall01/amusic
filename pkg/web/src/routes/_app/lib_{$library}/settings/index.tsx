import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/settings/")({
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/lib_{$library}/settings/general", params, replace: true });
  },
});
