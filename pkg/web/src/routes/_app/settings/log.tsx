import type { LogComponent, LogLevel, LogLine } from "@/api_client";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { useLibraries } from "@/libraries";
import { useLog, type LogEntry } from "@/log_stream";
import { DownloadSimpleIcon, XIcon } from "@phosphor-icons/react";
import { createFileRoute } from "@tanstack/react-router";
import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

export const Route = createFileRoute("/_app/settings/log")({ component: Logs });

/** From the worst. Choosing one shows those before it too. */
const LEVELS: Record<LogLevel, string> = {
  error: "Errors",
  warn: "Warnings",
  info: "Info",
  debug: "Debug",
  trace: "Trace",
};
const ORDER = Object.keys(LEVELS);

const COMPONENTS: Record<LogComponent, string> = {
  http: "Requests",
  library: "Libraries",
  media: "Media files",
  media_player: "Media players",
  server: "Server",
};

/** Fields to only show the lines with this value of. */
type Fields = Record<string, string>;

/** How many lines to show at first, and how many more each time. */
const STEP = 1000;

const show = (value: unknown) => (typeof value === "string" ? value : JSON.stringify(value));

/** What a line says, and what's said around it. If both name the same thing, the line knows better. */
function fieldsOf(line: LogLine): [string, string][] {
  const all = Object.assign({}, ...line.spans.map((span) => span.fields), line.fields);
  return Object.entries(all).map(([name, value]) => [name, show(value)]);
}

function Logs() {
  const { entries, connected } = useLog();
  const libraries = useLibraries();
  const [level, setLevel] = useState<LogLevel | null>(null);
  const [component, setComponent] = useState<LogComponent | null>(null);
  const [fields, setFields] = useState<Fields>({});
  const [text, setText] = useState("");
  const [most, setMost] = useState(STEP);

  const setField = useCallback((name: string, value: string | null) => {
    setFields((fields) => {
      const others = Object.entries(fields).filter(([other]) => other !== name);
      return Object.fromEntries(value === null ? others : [...others, [name, value]]);
    });
  }, []);

  const found = useMemo(() => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    const wanted = Object.entries(fields);
    return entries.filter(({ line }) => {
      if (!line) return true;
      if (level && ORDER.indexOf(line.level) > ORDER.indexOf(level)) return false;
      if (component && line.component !== component) return false;
      if (wanted.length === 0 && words.length === 0) return true;
      const has = fieldsOf(line);
      if (!wanted.every(([name, value]) => has.some(([n, v]) => n === name && v === value)))
        return false;
      const said = [line.message, line.target, ...has.flat()].join(" ").toLowerCase();
      return words.every((word) => said.includes(word));
    });
  }, [entries, level, component, fields, text]);
  const count = found.filter(({ line }) => line).length;
  const total = entries.filter(({ line }) => line).length;

  const { library_id = null, ...others } = fields;
  const names = (libraries.data?.records ?? []).map(({ id, library }) => [id, library?.name ?? id]);

  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <h2 className="text-lg">Logs</h2>
        <Button variant="outline" disabled={total === 0} onClick={() => download(entries)}>
          <DownloadSimpleIcon data-icon="inline-start" /> Download
        </Button>
      </div>
      <div className="space-y-3">
        <div className="flex flex-wrap gap-2">
          <Input
            type="search"
            aria-label="Search the log"
            placeholder="Search"
            className="min-w-40 flex-1"
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
          <Choice label="Level" all="All levels" options={LEVELS} value={level} choose={setLevel} />
          <Choice
            label="Component"
            all="All components"
            options={COMPONENTS}
            value={component}
            choose={setComponent}
          />
          <Choice
            label="Library"
            all="All libraries"
            options={Object.fromEntries([
              // It may have been deleted since
              ...(library_id ? [[library_id, library_id]] : []),
              ...names,
            ])}
            value={library_id}
            choose={(id) => setField("library_id", id)}
          />
        </div>
        {Object.keys(others).length > 0 && (
          <ul aria-label="Only lines with" className="flex flex-wrap gap-2">
            {Object.entries(others).map(([name, value]) => (
              <li key={name} className="max-w-full">
                <Button
                  variant="secondary"
                  size="sm"
                  className="max-w-full"
                  aria-label={`Stop filtering by ${name}`}
                  onClick={() => setField(name, null)}
                >
                  <span className="truncate">
                    {name}: {value}
                  </span>
                  <XIcon data-icon="inline-end" />
                </Button>
              </li>
            ))}
          </ul>
        )}
        <Lines
          entries={found.slice(-most)}
          more={found.length > most ? () => setMost(most + STEP) : undefined}
          setField={setField}
        />
        <p role="status" className="text-sm text-muted-foreground tabular-nums">
          {connected ? "Live" : "Connecting…"} ·{" "}
          {count === total ? `${total} lines` : `${count} of ${total} lines`}
        </p>
      </div>
    </>
  );
}

function Choice<T extends string>(props: {
  label: string;
  all: string;
  options: Record<T, string>;
  value: T | null;
  choose: (value: T | null) => void;
}) {
  const { label, all, options, value, choose } = props;
  const items = [
    { value: null, label: all },
    ...Object.entries<string>(options).map(([value, label]) => ({ value: value as T, label })),
  ];
  return (
    <Select items={items} value={value} onValueChange={choose}>
      <SelectTrigger aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map(({ value, label }) => (
          <SelectItem key={value} value={value}>
            {label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

type SetField = (name: string, value: string) => void;

/** Stays at the end as lines come in, unless somebody has scrolled up to read. */
function Lines(props: { entries: LogEntry[]; more?: () => void; setField: SetField }) {
  const { entries, more, setField } = props;
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    if (box.current && atEnd.current) box.current.scrollTop = box.current.scrollHeight;
  }, [entries]);
  return (
    <div
      ref={box}
      role="log"
      aria-label="Log"
      aria-live="off"
      tabIndex={0}
      className="h-[60dvh] min-h-80 overflow-y-auto overscroll-contain rounded-2xl bg-muted p-2 text-xs outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
        atEnd.current = scrollHeight - scrollTop - clientHeight < 40;
      }}
    >
      {more && (
        <Button variant="ghost" size="sm" className="w-full" onClick={more}>
          Show older lines
        </Button>
      )}
      {entries.length === 0 && <p className="p-2 text-muted-foreground">No lines.</p>}
      {entries.map((entry) => (
        <Entry key={entry.key} entry={entry} setField={setField} />
      ))}
    </div>
  );
}

const COLORS: Partial<Record<LogLevel, string>> = {
  error: "text-destructive",
  warn: "text-amber-700 dark:text-amber-400",
};

const Entry = memo(function Entry({ entry, setField }: { entry: LogEntry; setField: SetField }) {
  const { line, note } = entry;
  if (!line) return <p className="px-2 py-1.5 text-center text-muted-foreground">{note}</p>;
  return (
    <div className="px-2 py-1.5 [contain-intrinsic-size:auto_3rem] [content-visibility:auto]">
      <p className="wrap-anywhere">
        <time dateTime={line.time} title={line.time} className="text-muted-foreground tabular-nums">
          {time(line.time)}
        </time>{" "}
        <span className={COLORS[line.level] ?? "text-muted-foreground"}>
          {line.level.toUpperCase()}
        </span>{" "}
        <span className="text-muted-foreground" title={line.target}>
          {COMPONENTS[line.component]}
        </span>{" "}
        <span className="font-medium">{line.message}</span>
      </p>
      <p className="flex flex-wrap gap-x-3 text-muted-foreground">
        {fieldsOf(line).map(([name, value]) => (
          <button
            key={name}
            type="button"
            title={`Only lines with this ${name}`}
            className="max-w-full rounded-sm text-left wrap-anywhere outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring/50"
            onClick={() => setField(name, value)}
          >
            {name}={value}
          </button>
        ))}
      </p>
    </div>
  );
});

function time(date: string) {
  const at = new Date(date);
  const day = at.toDateString() === new Date().toDateString() ? undefined : "short";
  return at.toLocaleString(undefined, {
    month: day,
    day: day && "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    fractionalSecondDigits: 3,
  });
}

/** All the lines we have, whatever the filters say, as one JSON object on each row. */
function download(entries: LogEntry[]) {
  const lines = entries.flatMap(({ line }) => (line ? [`${JSON.stringify(line)}\n`] : []));
  const url = URL.createObjectURL(new Blob(lines, { type: "application/jsonl" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = `amusic_log_${new Date().toISOString().replace(/[:.]/g, "-")}.jsonl`;
  link.click();
  // Safari begins a little later
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
