import { Skeleton } from "@/components/ui/skeleton";
import { useLibraries } from "@/libraries";
import { createFileRoute, Navigate } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/")({ component: Home });

/** Leads to the favorite library, or else to all of them. */
function Home() {
  const libraries = useLibraries();
  if (libraries.isPending) return <Skeleton className="m-8 h-40" />;
  const favorite = libraries.data?.records.find((info) => info.favorite && !info.problem);
  if (!favorite) return <Navigate to="/library" replace />;
  const library = favorite.id.replace(/^lib_/, "");
  return <Navigate to="/lib_{$library}/composer" params={{ library }} replace />;
}
