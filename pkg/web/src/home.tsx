import type { LibraryInfo } from "@/api_client";
import { mutationAdminLibraryUpdate } from "@/api_client/@tanstack/react-query.gen";
import { AlertDialog } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Skeleton } from "@/components/ui/skeleton";
import { Problem } from "@/form";
import {
  CreateDialog,
  DeleteDialog,
  nameOf,
  problems,
  ReplaceDialog,
  useCurrentLibrary,
  useLibraries,
} from "@/libraries";
import { useLogOut } from "@/log_out";
import { usePermission } from "@/settings";
import {
  ArrowsLeftRightIcon,
  BooksIcon,
  DotsThreeIcon,
  GearIcon,
  PlusIcon,
  SignOutIcon,
  SlidersHorizontalIcon,
  StarIcon,
  TrashIcon,
  UserIcon,
  WarningIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link, type LinkProps } from "@tanstack/react-router";
import { useState } from "react";

const well = "grid shrink-0 place-items-center rounded-xl bg-foreground/5";
// As tall as an item in any other menu
const row =
  "flex h-9 w-full items-center gap-2 rounded-xl px-2 text-left text-sm outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50 data-[status=active]:font-medium data-[status=active]:text-primary";
// It covers all of what it's in, except for what's `relative`
const cover =
  "outline-none after:absolute after:inset-0 after:rounded-xl focus-visible:after:ring-3 focus-visible:after:ring-ring/50";

/** Everything that isn't in a library, and the libraries. It's in the logo's popover, and on a phone,
 * a page. `close` is for when something else opens. */
export function Home({ close }: { close?: () => void }) {
  const permission = usePermission();
  const libraries = useLibraries();
  const current = useCurrentLibrary();
  const logOut = useLogOut();
  const [creating, setCreating] = useState(false);
  // Newest first, but for the favorite
  const all = libraries.data?.records.toSorted((a, b) => +b.favorite - +a.favorite);

  return (
    <div className="space-y-4">
      <div>
        <Row icon={UserIcon} label="Profile" link={{ to: "/profile" }} close={close} />
        <button disabled={logOut.isPending} onClick={() => logOut.mutate({})} className={row}>
          <SignOutIcon className="size-4" /> Sign Out
        </button>
        {permission?.admin && (
          <Row icon={GearIcon} label="Server Settings" link={{ to: "/settings" }} close={close} />
        )}
      </div>
      <section className="space-y-2">
        <h2 className="px-2">Libraries</h2>
        <Problem error={libraries.error} />
        {libraries.isPending && <Skeleton className="h-14 w-full" />}
        <ul data-testid="libraries">
          {all?.map((info) => (
            <Library
              key={info.id}
              info={info}
              others={all.filter((other) => other.id !== info.id && !other.problem)}
              chosen={info.id === `lib_${current}`}
              close={close}
            />
          ))}
        </ul>
        {all?.length === 0 && !permission?.admin && (
          <p className="px-2 text-muted-foreground">There are none yet.</p>
        )}
        {permission?.admin && (
          <button
            onClick={() => setCreating(true)}
            className="flex h-9 w-full items-center gap-3 rounded-xl px-2 text-left text-sm text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <span className="grid w-11 place-items-center">
              <PlusIcon className="size-4" />
            </span>
            New Library
          </button>
        )}
      </section>
      <Dialog open={creating} onOpenChange={setCreating}>
        {creating && <CreateDialog close={() => setCreating(false)} />}
      </Dialog>
    </div>
  );
}

function Row(props: { icon: Icon; label: string; link: LinkProps; close?: () => void }) {
  const { icon: Icon, label, link, close } = props;
  return (
    <Link {...link} onClick={close} className={row}>
      <Icon className="size-4" /> {label}
    </Link>
  );
}

function Library(props: {
  info: LibraryInfo;
  others: LibraryInfo[];
  chosen: boolean;
  close?: () => void;
}) {
  const { info, others, chosen, close } = props;
  const { problem, favorite } = info;
  const params = { library: info.id.replace(/^lib_/, "") };
  const note = problem
    ? problems[problem]
    : info.media_root_subpath === null && "Can’t play yet: set its music folder";
  return (
    <li className="relative flex items-center gap-3 rounded-xl p-2 has-[a:hover]:bg-muted">
      <span
        data-chosen={chosen || undefined}
        className={`${well} size-11 data-chosen:bg-primary data-chosen:text-primary-foreground`}
      >
        {problem ? (
          <WarningIcon className="size-6 text-destructive" />
        ) : (
          <BooksIcon className="size-6" />
        )}
      </span>
      <div className="min-w-0 grow">
        <p className="flex items-center gap-1.5 text-base wrap-anywhere">
          {problem ? (
            nameOf(info)
          ) : (
            <Link to="/lib_{$library}" params={params} onClick={close} className={cover}>
              {nameOf(info)}
            </Link>
          )}
          {favorite && (
            <StarIcon
              weight="fill"
              role="img"
              aria-label="Favorite"
              className="size-4 shrink-0 text-primary"
            />
          )}
        </p>
        {note && <p className="text-sm text-muted-foreground">{note}</p>}
      </div>
      <More info={info} others={others} close={close} />
    </li>
  );
}

/** A library's menu. One with a problem has no settings to open, so what helps then is here. */
function More(props: { info: LibraryInfo; others: LibraryInfo[]; close?: () => void }) {
  const { info, others, close } = props;
  const permission = usePermission();
  const queryClient = useQueryClient();
  const update = useMutation({
    ...mutationAdminLibraryUpdate(),
    onSettled: () => queryClient.invalidateQueries(),
  });
  const [action, setAction] = useState<"replace" | "delete">();
  const done = () => setAction(undefined);
  if (info.problem ? !permission?.admin : !permission?.write) return null;
  const params = { library: info.id.replace(/^lib_/, "") };
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button
              variant="ghost"
              size="icon-lg"
              className="relative"
              aria-label={`More about ${nameOf(info)}`}
            />
          }
        >
          <DotsThreeIcon weight="bold" className="size-6" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-56">
          {info.problem ? (
            <>
              <DropdownMenuItem disabled={others.length === 0} onClick={() => setAction("replace")}>
                <ArrowsLeftRightIcon /> Replace with…
              </DropdownMenuItem>
              <DropdownMenuItem variant="destructive" onClick={() => setAction("delete")}>
                <TrashIcon /> Delete…
              </DropdownMenuItem>
            </>
          ) : (
            <>
              <DropdownMenuItem
                onClick={close}
                render={<Link to="/lib_{$library}/settings" params={params} />}
              >
                <SlidersHorizontalIcon /> Library Settings
              </DropdownMenuItem>
              {permission?.admin && (
                <DropdownMenuItem
                  onClick={() =>
                    update.mutate({
                      path: { library_id: info.id },
                      body: { favorite: !info.favorite },
                    })
                  }
                >
                  <StarIcon weight={info.favorite ? "fill" : "regular"} />
                  {info.favorite ? "Remove Favorite" : "Make Favorite"}
                </DropdownMenuItem>
              )}
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      <Dialog open={action === "replace"} onOpenChange={done}>
        {action === "replace" && <ReplaceDialog info={info} others={others} close={done} />}
      </Dialog>
      <AlertDialog open={action === "delete"} onOpenChange={done}>
        {action === "delete" && <DeleteDialog info={info} close={done} />}
      </AlertDialog>
    </>
  );
}
