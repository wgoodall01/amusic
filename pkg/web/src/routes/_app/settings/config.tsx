import type { ConfigEntry } from "@/api_client";
import {
  mutationAdminConfigReset,
  mutationAdminConfigSet,
  queryAdminConfigList,
} from "@/api_client/@tanstack/react-query.gen";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Skeleton } from "@/components/ui/skeleton";
import { onSubmit, Problem, TextField } from "@/form";
import { useDone } from "@/libraries";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/settings/config")({ component: Config });

function Config() {
  const config = useQuery(queryAdminConfigList());
  return (
    <>
      <h2 className="text-lg">Advanced Configuration</h2>
      <Problem error={config.error} />
      {config.isPending && <Skeleton className="h-40 w-full rounded-2xl" />}
      <ul className="divide-y border-y" data-testid="config">
        {config.data?.map((entry) => (
          <Entry key={entry.id} entry={entry} />
        ))}
      </ul>
    </>
  );
}

/** Text is as it is, and everything else is JSON. */
const show = (value: unknown) => (typeof value === "string" ? value : JSON.stringify(value));

function read(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

function Entry({ entry }: { entry: ConfigEntry }) {
  const [editing, setEditing] = useState(false);
  const queryClient = useQueryClient();
  const reset = useMutation({
    ...mutationAdminConfigReset(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  return (
    <li className="flex flex-wrap items-center gap-x-6 gap-y-2 py-4">
      <div className="min-w-0 flex-1 basis-72 space-y-1">
        <p className={entry.is_set ? "font-semibold" : ""}>
          <code>{entry.id}</code>
        </p>
        {entry.description && <p className="text-sm text-muted-foreground">{entry.description}</p>}
        <p className={entry.is_set ? "font-semibold break-all" : "break-all"}>
          <code>{show(entry.value)}</code>
        </p>
        {entry.problem && (
          <p className="text-sm text-destructive">
            {entry.name ? `Using the default, ${show(entry.default)}: ` : ""}
            {entry.problem}
          </p>
        )}
        <Problem error={reset.error} />
      </div>
      <div className="flex gap-2">
        {entry.is_set && (
          <Button
            variant="outline"
            disabled={reset.isPending}
            aria-label={`Reset ${entry.id}`}
            onClick={() => reset.mutate({ path: { id: entry.id } })}
          >
            {entry.name ? "Reset" : "Delete"}
          </Button>
        )}
        {entry.name && (
          <Button
            variant="outline"
            aria-label={`Edit ${entry.id}`}
            onClick={() => setEditing(true)}
          >
            Edit
          </Button>
        )}
      </div>
      <Dialog open={editing} onOpenChange={setEditing}>
        {editing && <EditDialog entry={entry} close={() => setEditing(false)} />}
      </Dialog>
    </li>
  );
}

function EditDialog({ entry, close }: { entry: ConfigEntry; close: () => void }) {
  const set = useMutation({ ...mutationAdminConfigSet(), onSuccess: useDone(close) });
  return (
    <DialogContent>
      <form
        className="grid gap-6"
        onSubmit={onSubmit((field) =>
          set.mutate({ path: { id: entry.id }, body: { value: read(field("value")) } })
        )}
      >
        <DialogHeader>
          <DialogTitle>{entry.name}</DialogTitle>
          <DialogDescription>
            {entry.description} The default is {show(entry.default)}.
          </DialogDescription>
        </DialogHeader>
        <TextField
          label="Value"
          name="value"
          defaultValue={show(entry.value)}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
        />
        <Problem error={set.error} />
        <DialogFooter>
          <Button type="submit" disabled={set.isPending}>
            Save
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}
