import { queryGetLibrary } from "@/api_client/@tanstack/react-query.gen";
import { Problem } from "@/form";
import { problems } from "@/libraries";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Outlet } from "@tanstack/react-router";

// Everything in a library. The address has the whole id, but the param is without its lib_
export const Route = createFileRoute("/_app/lib_{$library}")({ component: InLibrary });

function InLibrary() {
  const library_id = `lib_${Route.useParams().library}`;
  const library = useQuery({ ...queryGetLibrary({ path: { library_id } }), retry: false });
  const problem = library.data?.problem;
  if (library.error || problem)
    return (
      <main className="p-8">
        <Problem error={library.error ?? { error: problems[problem!] }} />
      </main>
    );
  return library.data && <Outlet />;
}
