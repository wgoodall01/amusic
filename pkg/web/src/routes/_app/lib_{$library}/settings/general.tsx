import type { LibraryInfo } from "@/api_client";
import { mutationUpdateLibrary, queryGetLibrary } from "@/api_client/@tanstack/react-query.gen";
import { AlertDialog } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { onSubmit, Problem, TextField } from "@/form";
import { DeleteDialog, ForkDialog, nameOf, ReplaceDialog, useLibraries } from "@/libraries";
import { useLibrary } from "@/music";
import { Section, Sections } from "@/page";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/lib_{$library}/settings/general")({
  component: General,
});

function General() {
  const { library_id } = useLibrary();
  const { data: info } = useQuery(queryGetLibrary({ path: { library_id } }));
  if (!info) return null;
  return (
    <Sections>
      <Details key={info.id} info={info} />
      <Manage info={info} />
    </Sections>
  );
}

function Details({ info }: { info: LibraryInfo }) {
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationUpdateLibrary(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  return (
    <Section title="Library">
      <form
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) =>
          update.mutate({
            path: { library_id: info.id },
            body: { name: field("name"), media_dir: field("media_dir") || null },
          })
        )}
      >
        <TextField label="Name" name="name" defaultValue={nameOf(info)} autoComplete="off" />
        <Field>
          <TextField
            label="Music folder"
            name="media_dir"
            required={false}
            defaultValue={info.media_dir ?? ""}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
          />
          <p className="text-sm text-muted-foreground">
            The full path on the server. Nothing in this library plays without it.
          </p>
        </Field>
        <Problem error={update.error} />
        <div className="flex items-center gap-4">
          <Button type="submit" disabled={update.isPending}>
            Save
          </Button>
          {update.isSuccess && <p role="status">Saved.</p>}
        </div>
      </form>
    </Section>
  );
}

function Manage({ info }: { info: LibraryInfo }) {
  const [action, setAction] = useState<"fork" | "replace" | "delete">();
  const close = () => setAction(undefined);
  const navigate = useNavigate();
  const toList = () => navigate({ to: "/library" });
  const libraries = useLibraries();
  const others = (libraries.data?.records ?? []).filter(
    (other) => other.id !== info.id && !other.problem
  );
  return (
    <Section title="Manage">
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" onClick={() => setAction("fork")}>
          Fork…
        </Button>
        <Button
          variant="outline"
          disabled={others.length === 0}
          onClick={() => setAction("replace")}
        >
          Replace with…
        </Button>
        <Button variant="destructive" onClick={() => setAction("delete")}>
          Delete…
        </Button>
      </div>
      <Dialog open={action === "fork"} onOpenChange={close}>
        {action === "fork" && <ForkDialog info={info} close={close} onDone={toList} />}
      </Dialog>
      <Dialog open={action === "replace"} onOpenChange={close}>
        {action === "replace" && <ReplaceDialog info={info} others={others} close={close} />}
      </Dialog>
      <AlertDialog open={action === "delete"} onOpenChange={close}>
        {action === "delete" && <DeleteDialog info={info} close={close} onDone={toList} />}
      </AlertDialog>
    </Section>
  );
}
