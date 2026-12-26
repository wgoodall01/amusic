import type { Attr, AttrInfo } from "@/api_client";
import {
  mutationLibraryAttrCreate,
  mutationLibraryAttrDelete,
  mutationLibraryAttrUpdate,
  queryLibraryAttrGet,
} from "@/api_client/@tanstack/react-query.gen";
import { attrKinds, nodeKinds, tagKinds, useAttrs } from "@/attrs";
import {
  AlertDialog,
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
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Field, FieldLabel } from "@/components/ui/field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { CheckField, onSubmit, Problem, TextField } from "@/form";
import { useDone } from "@/libraries";
import { Rows, useLibrary } from "@/music";
import { Section, Sections } from "@/page";
import { PencilSimpleIcon, PlusIcon, TrashIcon } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState, type ReactNode } from "react";

export const Route = createFileRoute("/_app/lib_{$library}/settings/attribute")({
  component: Attributes,
});

function Attributes() {
  const all = [...useAttrs().values()];
  const [editing, setEditing] = useState<AttrInfo | "new">();
  const [deleting, setDeleting] = useState<AttrInfo>();
  return (
    <>
      <Button onClick={() => setEditing("new")}>
        <PlusIcon data-icon="inline-start" /> New attribute
      </Button>
      <Sections>
        <Section title="Attributes">
          <Rows label="Attributes">
            {all
              .filter((attr) => !attr.builtin)
              .map((attr) => (
                <Line key={attr.slug} attr={attr}>
                  <Button
                    variant="ghost"
                    size="icon-lg"
                    aria-label={`Edit ${attr.name}`}
                    onClick={() => setEditing(attr)}
                  >
                    <PencilSimpleIcon className="size-5" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-lg"
                    aria-label={`Delete ${attr.name}`}
                    onClick={() => setDeleting(attr)}
                  >
                    <TrashIcon className="size-5" />
                  </Button>
                </Line>
              ))}
          </Rows>
        </Section>
        <Section title="Built in">
          <Rows label="Built in">
            {all
              .filter((attr) => attr.builtin)
              .map((attr) => (
                <Line key={attr.slug} attr={attr} />
              ))}
          </Rows>
        </Section>
      </Sections>
      <Dialog open={!!editing} onOpenChange={() => setEditing(undefined)}>
        {editing && (
          <EditDialog
            old={editing === "new" ? undefined : editing}
            close={() => setEditing(undefined)}
          />
        )}
      </Dialog>
      <AlertDialog open={!!deleting} onOpenChange={() => setDeleting(undefined)}>
        {deleting && <DeleteDialog attr={deleting} close={() => setDeleting(undefined)} />}
      </AlertDialog>
    </>
  );
}

function Line({ attr, children }: { attr: AttrInfo; children?: ReactNode }) {
  const about = [
    attrKinds[attr.kind],
    attr.applies_to.map((on) => nodeKinds[on]).join(", "),
    attr.searchable && "Searchable",
    attr.inheritable && "Inheritable",
    attr.list_format && "In lists",
  ];
  return (
    <li className="flex min-h-14 items-center gap-1 py-2.5 pr-1.5 pl-4">
      <div className="min-w-0 flex-1">
        <span className="mr-2 font-medium">{attr.name}</span>
        <code className="text-sm break-all text-muted-foreground">{attr.slug}</code>
        <span className="block text-sm text-muted-foreground">
          {about.filter(Boolean).join(" · ")}
        </span>
      </div>
      {children}
    </li>
  );
}

const slugFor = (name: string) => {
  const plain = name.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const words = plain.replace(/[^a-z0-9]+/g, "_").replace(/^[_0-9]+|_+$/g, "");
  return words && `_${words}`;
};

const blank: Attr = {
  slug: "",
  name: "",
  kind: "text",
  applies_to: [],
  tag_kinds: null,
  single: false,
  searchable: false,
  inheritable: false,
  display_format: null,
  url_format: null,
  list_format: null,
};

function EditDialog({ old, close }: { old?: AttrInfo; close: () => void }) {
  const { library_id } = useLibrary();
  const [attr, setAttr] = useState<Attr>(old ?? blank);
  const [ownSlug, setOwnSlug] = useState(false);
  const change = (some: Partial<Attr>) => setAttr((attr) => ({ ...attr, ...some }));
  const create = useMutation({ ...mutationLibraryAttrCreate(), onSuccess: useDone(close) });
  const update = useMutation({ ...mutationLibraryAttrUpdate(), onSuccess: useDone(close) });

  function save() {
    const { slug, kind, ...rest } = {
      slug: attr.slug,
      kind: attr.kind,
      name: attr.name,
      applies_to: attr.applies_to,
      tag_kinds: attr.kind === "tag" && attr.tag_kinds?.length ? attr.tag_kinds : null,
      single: attr.single,
      searchable: attr.searchable,
      inheritable: attr.inheritable,
      display_format: attr.kind === "tag" ? null : attr.display_format || null,
      url_format: attr.kind === "tag" ? null : attr.url_format || null,
      list_format: attr.list_format,
    };
    if (old) update.mutate({ path: { library_id, slug }, body: rest });
    else create.mutate({ path: { library_id }, body: { slug, kind, ...rest } });
  }

  return (
    <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
      <form className="grid gap-6" onSubmit={onSubmit(save)}>
        <DialogHeader>
          <DialogTitle>{old ? old.name : "New attribute"}</DialogTitle>
        </DialogHeader>
        <TextField
          label="Name"
          autoComplete="off"
          value={attr.name}
          onChange={({ target: { value: name } }) =>
            change(old || ownSlug ? { name } : { name, slug: slugFor(name) })
          }
        />
        {!old && (
          <>
            <TextField
              label="Slug"
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              value={attr.slug}
              onChange={({ target }) => {
                setOwnSlug(true);
                change({ slug: target.value });
              }}
            />
            <Field>
              <FieldLabel htmlFor="kind">Takes</FieldLabel>
              <Select
                items={attrKinds}
                value={attr.kind}
                onValueChange={(kind) => kind && change({ kind })}
              >
                <SelectTrigger id="kind" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {Object.entries(attrKinds).map(([kind, label]) => (
                    <SelectItem key={kind} value={kind}>
                      {label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <p className="text-sm text-muted-foreground">
                You can’t change this or the slug later.
              </p>
            </Field>
          </>
        )}
        <Choices
          label="Applies to"
          all={nodeKinds}
          value={attr.applies_to}
          onChange={(applies_to) => change({ applies_to })}
        />
        {attr.kind === "tag" ? (
          <Choices
            label="Kinds of tag"
            hint="Check none to take any tag."
            all={tagKinds}
            value={attr.tag_kinds ?? []}
            onChange={(tag_kinds) => change({ tag_kinds })}
          />
        ) : (
          <>
            <TextField
              label="Display format"
              required={false}
              autoComplete="off"
              placeholder="No. {}"
              value={attr.display_format ?? ""}
              onChange={({ target }) => change({ display_format: target.value })}
            />
            <Field>
              <TextField
                label="Link"
                required={false}
                autoComplete="off"
                autoCapitalize="none"
                placeholder="https://example.com/{}"
                value={attr.url_format ?? ""}
                onChange={({ target }) => change({ url_format: target.value })}
              />
              <p className="text-sm text-muted-foreground">
                In a format or a link, {"{}"} becomes the value.
              </p>
            </Field>
          </>
        )}
        <div className="space-y-3">
          <CheckField
            checked={attr.single}
            onCheckedChange={(single) => change({ single: single === true })}
          >
            Only one each
          </CheckField>
          <CheckField
            checked={attr.searchable}
            onCheckedChange={(searchable) => change({ searchable: searchable === true })}
          >
            Searchable
          </CheckField>
          <CheckField
            checked={attr.inheritable}
            onCheckedChange={(inheritable) => change({ inheritable: inheritable === true })}
          >
            Also true of what’s inside, such as the tracks of an album
          </CheckField>
          <CheckField
            checked={!!attr.list_format}
            onCheckedChange={(on) => change({ list_format: on ? { format: "{}", sort: 0 } : null })}
          >
            Show in lists
          </CheckField>
        </div>
        {attr.list_format && (
          <div className="grid grid-cols-[1fr_7rem] gap-4">
            <TextField
              label="List format"
              autoComplete="off"
              value={attr.list_format.format}
              onChange={({ target }) =>
                change({ list_format: { ...attr.list_format!, format: target.value } })
              }
            />
            <TextField
              label="Order"
              type="number"
              step={1}
              value={attr.list_format.sort}
              onChange={({ target }) =>
                change({ list_format: { ...attr.list_format!, sort: target.valueAsNumber || 0 } })
              }
            />
          </div>
        )}
        <Problem error={create.error ?? update.error} />
        <DialogFooter>
          <Button type="submit" disabled={create.isPending || update.isPending}>
            {old ? "Save" : "Create"}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

function Choices<T extends string>(props: {
  label: string;
  hint?: string;
  all: Record<T, string>;
  value: string[];
  onChange: (value: T[]) => void;
}) {
  const { label, hint, all, value, onChange } = props;
  const keys = Object.keys(all) as T[];
  return (
    <div role="group" aria-label={label} className="space-y-3">
      <p className="text-sm font-medium">{label}</p>
      {hint && <p className="text-sm text-muted-foreground">{hint}</p>}
      <div className="grid grid-cols-2 gap-3">
        {keys.map((key) => (
          <CheckField
            key={key}
            checked={value.includes(key)}
            onCheckedChange={(on) =>
              onChange(keys.filter((k) => (k === key ? on : value.includes(k))))
            }
          >
            {all[key]}
          </CheckField>
        ))}
      </div>
    </div>
  );
}

function DeleteDialog({ attr: { slug, name }, close }: { attr: AttrInfo; close: () => void }) {
  const { library_id } = useLibrary();
  const path = { library_id, slug };
  const { data, error } = useQuery(queryLibraryAttrGet({ path }));
  const remove = useMutation({ ...mutationLibraryAttrDelete(), onSuccess: useDone(close) });
  return (
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Delete {name}?</AlertDialogTitle>
        <AlertDialogDescription>
          {data &&
            (data.uses === 0
              ? "Nothing uses it."
              : `This also deletes the ${data.uses} ${data.uses === 1 ? "fact" : "facts"} that use it. You can’t undo this.`)}
        </AlertDialogDescription>
      </AlertDialogHeader>
      <Problem error={remove.error ?? error} />
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction
          variant="destructive"
          disabled={!data || remove.isPending}
          onClick={() => remove.mutate({ path })}
        >
          Delete
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}
