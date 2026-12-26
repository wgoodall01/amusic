import type { LibraryInfo } from "@/api_client";
import { queryGetMe } from "@/api_client/@tanstack/react-query.gen";
import { AlertDialog } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item";
import { Skeleton } from "@/components/ui/skeleton";
import { Problem } from "@/form";
import {
  CreateDialog,
  DeleteDialog,
  Favorite,
  ForkDialog,
  nameOf,
  problems,
  RenameDialog,
  ReplaceDialog,
  useLibraries,
} from "@/libraries";
import { Page } from "@/page";
import {
  ArrowsLeftRightIcon,
  BooksIcon,
  DotsThreeIcon,
  GitForkIcon,
  PencilSimpleIcon,
  PlusIcon,
  TrashIcon,
  WarningIcon,
} from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link } from "@tanstack/react-router";
import { useState } from "react";

export const Route = createFileRoute("/_app/library")({ component: Libraries });

type Action = "rename" | "fork" | "replace" | "delete";

function Libraries() {
  const me = useQuery(queryGetMe());
  const libraries = useLibraries();
  const [creating, setCreating] = useState(false);
  // Newest first, but for the favorite
  const all = libraries.data?.records.toSorted((a, b) => +b.favorite - +a.favorite);
  const admin = me.data?.permission.admin ?? false;

  return (
    <Page
      title="Libraries"
      actions={
        admin && (
          <Button onClick={() => setCreating(true)}>
            <PlusIcon data-icon="inline-start" /> New library
          </Button>
        )
      }
    >
      <Problem error={libraries.error} />
      {libraries.isPending && <Skeleton className="h-18 w-full" />}
      {all?.length === 0 && <p className="text-muted-foreground">There are none yet.</p>}
      <ItemGroup data-testid="libraries">
        {all?.map((info) => (
          <LibraryItem
            key={info.id}
            info={info}
            others={all.filter((other) => other.id !== info.id && !other.problem)}
            admin={admin}
          />
        ))}
      </ItemGroup>
      <Dialog open={creating} onOpenChange={setCreating}>
        <CreateDialog close={() => setCreating(false)} />
      </Dialog>
    </Page>
  );
}

function LibraryItem(props: { info: LibraryInfo; others: LibraryInfo[]; admin: boolean }) {
  const { info, others, admin } = props;
  const [action, setAction] = useState<Action>();
  const close = () => setAction(undefined);
  const { id, library, problem } = info;

  return (
    <Item variant="outline" role="listitem" className="relative has-[a:hover]:bg-muted/50">
      <ItemMedia>
        {problem ? (
          <WarningIcon className="size-7 text-destructive" />
        ) : (
          <BooksIcon className="size-7 text-primary" />
        )}
      </ItemMedia>
      <ItemContent>
        <ItemTitle className="text-base">
          {problem ? (
            nameOf(info)
          ) : (
            // The link covers the whole item, except for the menu
            <Link
              to="/lib_{$library}"
              params={{ library: id.replace(/^lib_/, "") }}
              className="outline-none after:absolute after:inset-0 after:rounded-2xl focus-visible:after:ring-3 focus-visible:after:ring-ring/50"
            >
              {nameOf(info)}
            </Link>
          )}
        </ItemTitle>
        <ItemDescription>
          {problem
            ? problems[problem]
            : library && `Created ${new Date(library.created_at).toLocaleDateString()}`}
          {library && info.media_root_subpath === null && " · Can’t play yet: set its music folder"}
        </ItemDescription>
      </ItemContent>
      <ItemActions className="relative">
        {!problem && <Favorite info={info} admin={admin} />}
        {admin && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button variant="ghost" size="icon-lg" aria-label={`Change ${nameOf(info)}`} />
              }
            >
              <DotsThreeIcon weight="bold" className="size-6" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-52">
              {!problem && (
                <>
                  <DropdownMenuItem onClick={() => setAction("rename")}>
                    <PencilSimpleIcon /> Rename…
                  </DropdownMenuItem>
                  <DropdownMenuItem onClick={() => setAction("fork")}>
                    <GitForkIcon /> Fork…
                  </DropdownMenuItem>
                </>
              )}
              <DropdownMenuItem disabled={others.length === 0} onClick={() => setAction("replace")}>
                <ArrowsLeftRightIcon /> Replace with…
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem variant="destructive" onClick={() => setAction("delete")}>
                <TrashIcon /> Delete…
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </ItemActions>
      <Dialog open={action === "rename"} onOpenChange={close}>
        <RenameDialog info={info} close={close} />
      </Dialog>
      <Dialog open={action === "fork"} onOpenChange={close}>
        <ForkDialog info={info} close={close} />
      </Dialog>
      <Dialog open={action === "replace"} onOpenChange={close}>
        <ReplaceDialog info={info} others={others} close={close} />
      </Dialog>
      <AlertDialog open={action === "delete"} onOpenChange={close}>
        <DeleteDialog info={info} close={close} />
      </AlertDialog>
    </Item>
  );
}
