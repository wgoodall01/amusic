import type { LibraryInfo } from "@/api_client";
import {
  mutationAdminLibraryUpdate,
  queryLibraryGet,
  queryAdminServerGet,
} from "@/api_client/@tanstack/react-query.gen";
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
  const { data: info } = useQuery(queryLibraryGet({ path: { library_id } }));
  if (!info) return null;
  return (
    <Sections>
      <Details key={info.id} info={info} />
      <MusicFolder key={`${info.id} folder`} info={info} />
      <Manage info={info} />
    </Sections>
  );
}

function Details({ info }: { info: LibraryInfo }) {
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationAdminLibraryUpdate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  return (
    <Section title="Library">
      <form
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) =>
          update.mutate({
            path: { library_id: info.id },
            body: { name: field("name") },
          })
        )}
      >
        <TextField label="Name" name="name" defaultValue={nameOf(info)} autoComplete="off" />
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

function MusicFolder({ info }: { info: LibraryInfo }) {
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationAdminLibraryUpdate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  const server = useQuery(queryAdminServerGet());
  return (
    <Section title="Music">
      <form
        className="max-w-md space-y-4"
        onSubmit={onSubmit((field) =>
          update.mutate({
            path: { library_id: info.id },
            body: { media_root_subpath: field("folder") },
          })
        )}
      >
        {info.media_root_subpath === null && (
          <p>
            The server couldn’t find this library’s music. Nothing plays until you set its folder.
          </p>
        )}
        <Field>
          <TextField
            label="Music folder"
            name="folder"
            required={false}
            defaultValue={info.media_root_subpath ?? ""}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
          />
          <p className="text-sm text-muted-foreground">
            A path inside <code className="wrap-anywhere">{server.data?.media_root}</code>. Leave it
            empty to use that folder itself.
          </p>
        </Field>
        <Problem error={update.error ?? server.error} />
        <div className="flex items-center gap-4">
          <Button type="submit" disabled={update.isPending}>
            Save Folder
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
