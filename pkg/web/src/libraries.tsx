import type { ErrorResponse, LibraryInfo, LibraryProblem } from "@/api_client";
import {
  mutationCreateLibrary,
  mutationDeleteLibrary,
  mutationForkLibrary,
  mutationReplaceLibrary,
  mutationUpdateLibrary,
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
import { Field, FieldLabel } from "@/components/ui/field";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { onSubmit, Problem, TextField } from "@/form";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

export const problems: Record<LibraryProblem, string> = {
  not_a_library: "This file isn't an amusic library.",
  newer: "This is from a newer version of amusic.",
  damaged: "This is damaged, or can't be read.",
};

export const nameOf = ({ id, library }: LibraryInfo) => library?.name ?? id;

/** What to do when a change is done: show it, and close the dialog. */
function useDone(close: () => void) {
  const queryClient = useQueryClient();
  return async () => {
    await queryClient.invalidateQueries();
    close();
  };
}

export function CreateDialog({ close }: { close: () => void }) {
  const create = useMutation({ ...mutationCreateLibrary(), onSuccess: useDone(close) });
  return (
    <NameDialog
      title="New library"
      description="It starts out empty."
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

export function ForkDialog({ info, close }: { info: LibraryInfo; close: () => void }) {
  const fork = useMutation({ ...mutationForkLibrary(), onSuccess: useDone(close) });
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
          Everything in it becomes a copy of what's in the library you choose. It keeps its name.
          What it was moves to the trash on the server.
        </DialogDescription>
      </DialogHeader>
      <RadioGroup value={source ?? null} onValueChange={(id) => setSource(String(id))}>
        {others.map((other) => (
          <FieldLabel key={other.id}>
            <Field orientation="horizontal" className="p-2">
              <RadioGroupItem value={other.id} />
              <span>{nameOf(other)}</span>
            </Field>
          </FieldLabel>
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

export function DeleteDialog({ info, close }: { info: LibraryInfo; close: () => void }) {
  const remove = useMutation({ ...mutationDeleteLibrary(), onSuccess: useDone(close) });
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
