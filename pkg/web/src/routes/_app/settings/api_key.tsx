import { adminApiKeySearch, type ApiKeyInfo, type Permission } from "@/api_client";
import {
  mutationAdminApiKeyCreate,
  mutationAdminApiKeyDelete,
  queryAdminUserSearch,
} from "@/api_client/@tanstack/react-query.gen";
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
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { CopyField, onSubmit, Problem, TextField } from "@/form";
import { useDone } from "@/libraries";
import { Results, usePages } from "@/search";
import { PermissionFields, permissionNames } from "@/users";
import { ArrowSquareOutIcon, PlusIcon, TrashIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/settings/api_key")({ component: ApiKeys });

const SERVICE = "Service Account";

function ApiKeys() {
  const [issuing, setIssuing] = useState(false);
  const [deleting, setDeleting] = useState<ApiKeyInfo>();
  const keys = usePages(["api_keys"], (page, signal) =>
    adminApiKeySearch({ query: page, signal, throwOnError: true })
  );
  return (
    <>
      <Button onClick={() => setIssuing(true)}>
        <PlusIcon data-icon="inline-start" /> Issue key
      </Button>
      <Results list={keys}>
        {(records) => (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Owner</TableHead>
                <TableHead>Permissions</TableHead>
                <TableHead>Key</TableHead>
                <TableHead aria-label="Delete" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {records.map((key) => (
                <TableRow key={key.id}>
                  <TableCell className="font-medium">{key.name}</TableCell>
                  <TableCell className={key.owner ? "" : "text-muted-foreground"}>
                    {key.owner?.name ?? SERVICE}
                  </TableCell>
                  <TableCell>{permissionNames(key.permission)}</TableCell>
                  <TableCell>
                    <code>{key.hint}…</code>
                  </TableCell>
                  <TableCell className="text-right">
                    <Button
                      variant="ghost"
                      size="icon-lg"
                      aria-label={`Delete ${key.name}`}
                      onClick={() => setDeleting(key)}
                    >
                      <TrashIcon className="size-5" />
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </Results>
      <ul aria-label="API documentation" className="flex flex-wrap gap-2">
        {Object.entries({ "/api/docs": "API Docs", "/api/openapi.json": "OpenAPI JSON" }).map(
          ([url, name]) => (
            <li key={url}>
              <Badge variant="outline" render={<a href={url} target="_blank" rel="noreferrer" />}>
                {name}
                <ArrowSquareOutIcon data-icon="inline-end" />
              </Badge>
            </li>
          )
        )}
      </ul>
      <Dialog open={issuing} onOpenChange={setIssuing}>
        {issuing && <IssueDialog close={() => setIssuing(false)} />}
      </Dialog>
      <AlertDialog open={!!deleting} onOpenChange={() => setDeleting(undefined)}>
        {deleting && <DeleteDialog apiKey={deleting} close={() => setDeleting(undefined)} />}
      </AlertDialog>
    </>
  );
}

function IssueDialog({ close }: { close: () => void }) {
  const queryClient = useQueryClient();
  const [owner, setOwner] = useState<string | null>(null);
  const [permission, setPermission] = useState<Permission>({
    admin: false,
    read: true,
    write: false,
    play: true,
  });
  const users = useQuery(queryAdminUserSearch({ query: { limit: 200 } }));
  const create = useMutation({
    ...mutationAdminApiKeyCreate(),
    onSuccess: () => queryClient.invalidateQueries(),
  });
  const owners = [
    { value: null, label: SERVICE },
    ...(users.data?.records ?? []).map((user) => ({ value: user.id, label: user.name })),
  ];

  if (create.data)
    return (
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{create.data.api_key.name}</DialogTitle>
          <DialogDescription>Copy the key now. You can’t see it again.</DialogDescription>
        </DialogHeader>
        <CopyField label="Key" value={create.data.secret} />
        <DialogFooter>
          <Button onClick={close}>Done</Button>
        </DialogFooter>
      </DialogContent>
    );

  return (
    <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
      <form
        className="grid gap-6"
        onSubmit={onSubmit((field) =>
          create.mutate({ body: { name: field("name"), owner, permission } })
        )}
      >
        <DialogHeader>
          <DialogTitle>Issue API key</DialogTitle>
        </DialogHeader>
        <TextField label="Name" name="name" autoComplete="off" />
        <Field>
          <FieldLabel htmlFor="owner">Owner</FieldLabel>
          <Select items={owners} value={owner} onValueChange={setOwner}>
            <SelectTrigger id="owner" className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {owners.map(({ value, label }) => (
                <SelectItem key={value} value={value}>
                  {label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          {owner && (
            <p className="text-sm text-muted-foreground">
              The key can never do more than its owner, and is deleted with them.
            </p>
          )}
        </Field>
        <PermissionFields value={permission} onChange={setPermission} />
        <Problem error={users.error ?? create.error} />
        <DialogFooter>
          <Button type="submit" disabled={create.isPending}>
            Issue
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

function DeleteDialog({ apiKey, close }: { apiKey: ApiKeyInfo; close: () => void }) {
  const remove = useMutation({ ...mutationAdminApiKeyDelete(), onSuccess: useDone(close) });
  return (
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Delete {apiKey.name}?</AlertDialogTitle>
        <AlertDialogDescription>
          Whatever uses this key stops working at once.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <Problem error={remove.error} />
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction
          variant="destructive"
          disabled={remove.isPending}
          onClick={() => remove.mutate({ path: { id: apiKey.id } })}
        >
          Delete
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}
