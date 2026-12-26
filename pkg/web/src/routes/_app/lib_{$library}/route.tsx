import { queryGetLibrary, queryGetLibraryConfig } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { problems } from "@/libraries";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Outlet } from "@tanstack/react-router";

// Everything in a library. The address has the whole id, but the param is without its lib_
export const Route = createFileRoute("/_app/lib_{$library}")({ component: InLibrary });

function InLibrary() {
  const library_id = `lib_${Route.useParams().library}`;
  const library = useQuery(queryGetLibrary({ path: { library_id } }));
  // For `useAttrs`, which every page needs
  const config = useQuery(queryGetLibraryConfig({ path: { library_id } }));
  const problem = library.data?.problem;
  const error = library.error ?? (problem ? { error: problems[problem] } : config.error);
  if (error)
    return (
      <main className="p-4 md:p-8">
        <Problem error={error} />
      </main>
    );
  return library.data && config.data && <Outlet />;
}
