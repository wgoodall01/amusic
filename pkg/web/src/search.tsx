import type { ErrorResponse } from "@/api_client";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { Spinner } from "@/components/ui/spinner";
import { Problem } from "@/form";
import { small } from "@/player";
import { CaretDownIcon, MagnifyingGlassIcon } from "@phosphor-icons/react";
import {
  keepPreviousData,
  useInfiniteQuery,
  type InfiniteData,
  type UseInfiniteQueryResult,
} from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";

/** For the `validateSearch` of a page with a `SearchBox`. */
export function searchParams({ q }: { q?: unknown }): { q?: string } {
  return q ? { q: String(q) } : {}; // ?q=9 is a number
}

/** Searches as you type. The words are `q` in the address, so that going back brings them back. */
export function SearchBox({ label }: { label: string }) {
  const { q = "" } = useSearch({ strict: false });
  const navigate = useNavigate();
  const [text, setText] = useState(q);
  const known = useRef(q);

  useEffect(() => {
    // Somebody else changed it, such as the sidebar
    if (q !== known.current) setText(q);
    known.current = q;
  }, [q]);

  useEffect(() => {
    if (text === known.current) return;
    const timer = setTimeout(() => {
      known.current = text;
      void navigate({ to: ".", search: searchParams({ q: text }), replace: true });
    }, 200);
    return () => clearTimeout(timer);
  }, [text, navigate]);

  return (
    <div className="relative">
      <MagnifyingGlassIcon className="pointer-events-none absolute top-1/2 left-3.5 size-5 -translate-y-1/2 text-muted-foreground" />
      <Input
        type="search"
        aria-label={label}
        placeholder={label}
        autoComplete="off"
        autoCorrect="off"
        spellCheck={false}
        className="h-11 pl-11"
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
    </div>
  );
}

type Paged<T> = { records: T[]; next_cursor: string | null };

/** A list that comes in pages. `get` asks for the one at a cursor, and `key` is all that it depends on. */
export function usePages<T>(
  key: unknown[],
  get: (page: { cursor: string }, signal: AbortSignal) => Promise<{ data: Paged<T> }>,
  { enabled = true, keepPrevious = false } = {}
) {
  return useInfiniteQuery<Paged<T>, ErrorResponse, InfiniteData<Paged<T>>, unknown[], string>({
    queryKey: ["pages", ...key],
    queryFn: async ({ pageParam, signal }) => (await get({ cursor: pageParam }, signal)).data,
    initialPageParam: "",
    getNextPageParam: (page) => page.next_cursor,
    placeholderData: keepPrevious ? keepPreviousData : undefined,
    enabled,
  });
}

/** The records of a list so far, and a way to get more. */
export function Results<T>({
  list,
  onScroll = false,
  showAll,
  children,
}: {
  list: UseInfiniteQueryResult<InfiniteData<Paged<T>>, ErrorResponse>;
  /** Get more on reaching the end, rather than with a button. Only for the last thing on a page. */
  onScroll?: boolean;
  /** Get all the rest at once, with a row that says this. It's what `children` get as `last`, for the
   * end of their `Rows`. */
  showAll?: string;
  children: (records: T[], last: ReactNode) => ReactNode;
}) {
  const { hasNextPage, isFetching, isError, fetchNextPage } = list;
  const [wantsAll, setWantsAll] = useState(false);
  const getRest = wantsAll && hasNextPage && !isFetching && !isError;
  useEffect(() => {
    if (getRest) void fetchNextPage();
  }, [getRest, fetchNextPage]);
  const end = useRef<HTMLDivElement>(null);
  const more = onScroll && hasNextPage && !isFetching;
  useEffect(() => {
    if (!more || !end.current) return;
    // What scrolls: on a small screen, it's the window
    const root = small() ? null : end.current.closest("[data-scroll-restoration-id]");
    const observer = new IntersectionObserver(
      ([entry]) => entry?.isIntersecting && void fetchNextPage(),
      { root, rootMargin: "800px" }
    );
    observer.observe(end.current);
    return () => observer.disconnect();
  }, [more, fetchNextPage]);

  if (list.isPending) return <Skeleton className="h-40 w-full rounded-2xl" />;
  const records = list.data?.pages.flatMap((page) => page.records) ?? [];
  const last = showAll && hasNextPage && (
    <li>
      <button
        type="button"
        disabled={wantsAll && !isError}
        className="flex w-full items-center gap-2 px-4 py-2 text-sm text-muted-foreground outline-none hover:bg-muted/50 focus-visible:bg-muted active:bg-muted"
        onClick={() => {
          setWantsAll(true);
          if (isError) void fetchNextPage(); // Try again
        }}
      >
        {wantsAll && !isError ? <Spinner aria-hidden /> : <CaretDownIcon className="size-4" />}
        {showAll}
      </button>
    </li>
  );
  return (
    <>
      <Problem error={list.error} />
      {list.data && records.length === 0 && (
        <p className="py-8 text-center text-muted-foreground">Nothing found.</p>
      )}
      {records.length > 0 && children(records, last)}
      {hasNextPage && !onScroll && !showAll && (
        <Button variant="outline" disabled={isFetching} onClick={() => fetchNextPage()}>
          Show more
        </Button>
      )}
      <div ref={end} />
    </>
  );
}
