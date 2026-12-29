import { adminLogGet, adminLogWatch, type LogLine, type LogRange } from "@/api_client";
import { queryMeGet } from "@/api_client/@tanstack/react-query.gen";
import { follow } from "@/live";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

// The server's log. Its notices only say how far the log goes, and we always get everything after the last
// line we have. So it doesn't matter if we miss a notice, or the connection.

export type LogEntry =
  | { key: string; line: LogLine; note?: undefined }
  | { key: string; line?: undefined; note: string };

/** How many lines to get at once. */
const PAGE = 1000;
/** The oldest go when there are more, or a tab that's always open would use ever more memory. */
const MOST = 20_000;

type Log = { entries: LogEntry[]; connected: boolean };

export function useLog(): Log {
  const queryClient = useQueryClient();
  const [log, setLog] = useState<Log>({ entries: [], connected: false });

  useEffect(() => {
    const stop = new AbortController();
    let boot: string | undefined;
    /** The first line that we don't have. */
    let next = 0;

    async function catchUp(notice: LogRange) {
      let end = notice;
      while (end.boot_id !== boot || next < end.next_seq) {
        const lo = end.boot_id === boot ? next : 0;
        const { data } = await adminLogGet({
          query: { lo, hi: lo + PAGE },
          signal: stop.signal,
          throwOnError: true,
        });
        const { lines, ...range } = data;
        end = range;
        // It started again since the notice, so these aren't the lines after ours
        if (range.boot_id !== boot && lo > 0) continue;

        const { boot_id, first_seq } = range;
        const add: LogEntry[] = [];
        if (boot && boot_id !== boot) add.push({ key: boot_id, note: "The server restarted" });
        const missing = first_seq - lo;
        // What was dropped before we came is no news
        if (boot && missing > 0) {
          const some = missing === 1 ? "1 line was" : `${missing} lines were`;
          const note = `${some} dropped before this page got them`;
          add.push({ key: `${boot_id} ${lo}-`, note });
        }
        for (const line of lines) {
          add.push({ key: `${boot_id} ${line.seq}`, line });
        }
        const last = lines.at(-1);
        boot = boot_id;
        next = last ? last.seq + 1 : Math.max(lo, first_seq);
        setLog(({ entries }) => ({ entries: [...entries, ...add].slice(-MOST), connected: true }));
      }
      setLog((log) => (log.connected ? log : { ...log, connected: true }));
    }

    void follow({
      connect: adminLogWatch,
      hear: catchUp,
      lost: () => {
        setLog((log) => ({ ...log, connected: false }));
        // If that's because the session is over, this finds out, and leads to the login
        void queryClient.invalidateQueries({ queryKey: queryMeGet().queryKey });
      },
      stop: stop.signal,
    });
    return () => stop.abort();
  }, [queryClient]);

  return log;
}
