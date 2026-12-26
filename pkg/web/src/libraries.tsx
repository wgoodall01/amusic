import type { ErrorResponse, LibraryInfo, LibraryProblem } from "@/api_client";
import {
  mutationCreateLibrary,
  mutationDeleteLibrary,
  mutationForkLibrary,
  mutationReplaceLibrary,
  mutationUpdateLibrary,
  querySearchLibraries,
} from "@/api_client/@tanstack/react-query.gen";
import {
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import {
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { RadioGroup } from "@/components/ui/radio-group";
import { onSubmit, Problem, RadioCard, TextField } from "@/form";
import { StarIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

export const problems: Record<LibraryProblem, string> = {
  not_a_library: "This file isn't an amusic library.",
  newer: "This is from a newer version of amusic.",
  damaged: "This is damaged, or can't be read.",
};

export const nameOf = ({ id, library }: LibraryInfo) => library?.name ?? id;

export const useLibraries = () => useQuery(querySearchLibraries({ query: { limit: 200 } }));

/** What to do when a change is done: show it, and close the dialog. `first` is for leaving a page that
 * won't be there any more. */
export function useDone(close: () => void, first?: () => Promise<void>) {
  const queryClient = useQueryClient();
  return async () => {
    await first?.();
    await queryClient.invalidateQueries();
    close();
  };
}

/** The star of a library. For anyone but an admin, it only says which one is the favorite. */
export function Favorite({ info, admin }: { info: LibraryInfo; admin: boolean }) {
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationUpdateLibrary(),
    onSettled: () => queryClient.invalidateQueries(),
  });
  const star = (
    <StarIcon
      weight={info.favorite ? "fill" : "regular"}
      className={info.favorite ? "size-6 text-primary" : "size-6 text-muted-foreground"}
    />
  );
  if (!admin)
    return (
      info.favorite && (
        <span role="img" aria-label="Favorite" className="grid size-10 place-items-center">
          {star}
        </span>
      )
    );
  return (
    <Button
      variant="ghost"
      size="icon-lg"
      aria-label={`Favorite ${nameOf(info)}`}
      aria-pressed={info.favorite}
      disabled={update.isPending}
      onClick={() =>
        update.mutate({ path: { library_id: info.id }, body: { favorite: !info.favorite } })
      }
    >
      {star}
    </Button>
  );
}

export function CreateDialog({ close }: { close: () => void }) {
  const create = useMutation({ ...mutationCreateLibrary(), onSuccess: useDone(close) });
  return (
    <NameDialog
      title="New library"
      button="Create"
      request={create}
      submit={(name) => create.mutate({ body: { name } })}
    />
  );
}

export function RenameDialog({ info, close }: { info: LibraryInfo; close: () => void }) {
  const rename = useMutation({ ...mutationUpdateLibrary(), onSuccess: useDone(close) });
  return (
    <NameDialog
      title="Rename library"
      name={nameOf(info)}
      button="Rename"
      request={rename}
      submit={(name) => rename.mutate({ path: { library_id: info.id }, body: { name } })}
    />
  );
}

type ForOne = { info: LibraryInfo; close: () => void; onDone?: () => Promise<void> };

export function ForkDialog({ info, close, onDone }: ForOne) {
  const fork = useMutation({ ...mutationForkLibrary(), onSuccess: useDone(close, onDone) });
  return (
    <NameDialog
      title={`Fork ${nameOf(info)}`}
      description="The fork is a copy. What you change in one doesn't change the other."
      name={`${nameOf(info)} (fork)`}
      button="Fork"
      request={fork}
      submit={(name) => fork.mutate({ path: { library_id: info.id }, body: { name } })}
    />
  );
}

function NameDialog(props: {
  title: string;
  description?: string;
  name?: string;
  button: string;
  request: { isPending: boolean; error: ErrorResponse | null };
  submit: (name: string) => void;
}) {
  return (
    <DialogContent>
      <form className="grid gap-6" onSubmit={onSubmit((field) => props.submit(field("name")))}>
        <DialogHeader>
          <DialogTitle>{props.title}</DialogTitle>
          {props.description && <DialogDescription>{props.description}</DialogDescription>}
        </DialogHeader>
        <TextField label="Name" name="name" defaultValue={props.name} autoComplete="off" />
        <Problem error={props.request.error} />
        <DialogFooter>
          <Button type="submit" disabled={props.request.isPending}>
            {props.button}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

export function ReplaceDialog(props: {
  info: LibraryInfo;
  others: LibraryInfo[];
  close: () => void;
}) {
  const { info, others } = props;
  const [source, setSource] = useState<string>();
  const replace = useMutation({ ...mutationReplaceLibrary(), onSuccess: useDone(props.close) });
  return (
    <DialogContent>
      <DialogHeader>
        <DialogTitle>Replace {nameOf(info)}</DialogTitle>
        <DialogDescription>
          Replace the contents of this library with the contents of another. The current version of
          this library is moved to the trash.
        </DialogDescription>
      </DialogHeader>
      <RadioGroup value={source ?? null} onValueChange={(id) => setSource(String(id))}>
        {others.map((other) => (
          <RadioCard key={other.id} value={other.id}>
            {nameOf(other)}
          </RadioCard>
        ))}
      </RadioGroup>
      <Problem error={replace.error} />
      <DialogFooter>
        <Button
          variant="destructive"
          disabled={!source || replace.isPending}
          onClick={() =>
            source && replace.mutate({ path: { library_id: info.id }, body: { source } })
          }
        >
          Replace
        </Button>
      </DialogFooter>
    </DialogContent>
  );
}

export function DeleteDialog({ info, close, onDone }: ForOne) {
  const remove = useMutation({ ...mutationDeleteLibrary(), onSuccess: useDone(close, onDone) });
  return (
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Delete {nameOf(info)}?</AlertDialogTitle>
        <AlertDialogDescription>
          Its file moves to the trash on the server. Getting it back means moving the file by hand.
          Your music files stay where they are.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <Problem error={remove.error} />
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction
          variant="destructive"
          disabled={remove.isPending}
          onClick={() => remove.mutate({ path: { library_id: info.id } })}
        >
          Delete
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}
