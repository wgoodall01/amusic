import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/lib_{$library}/")({
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/lib_{$library}/composer", params, replace: true });
  },
});
