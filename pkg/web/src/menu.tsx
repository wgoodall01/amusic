import type { Related } from "@/api_client";
import {
  queryLibraryRecRelatedGet,
  queryLibraryWorkRelatedGet,
} from "@/api_client/@tanstack/react-query.gen";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { kinds } from "@/kind";
import { pageOf } from "@/music";
import { DotsThreeIcon, PenNibIcon, UserSoundIcon, type Icon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useLocation, useParams } from "@tanstack/react-router";
import type { ReactNode } from "react";

/** The three dots at the end of a line. For a work or a recording, `GoTo` is always its last part. */
export function MoreMenu(props: { name: string; className?: string; children: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            className={props.className}
            aria-label={`More about ${props.name}`}
          />
        }
      >
        <DotsThreeIcon weight="bold" className="size-6" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-48">
        {props.children}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** For the `MoreMenu` of a work or a recording: leads to what it has to do with. */
export function GoTo(props: {
  id: string;
  /** If it may be another one than we're in. */
  library_id?: string;
  /** It isn't part of anything, so it doesn't lead to something of its own kind. */
  whole?: boolean;
  /** The recording to choose on a work's page, if `id` is a work. */
  rec?: string;
  /** We're on the page of what this recording is in, so it leads to its own page instead. */
  own?: boolean;
}) {
  const { id, whole, rec, own } = props;
  const { library } = useParams({ strict: false });
  const here = useHere();
  const library_id = props.library_id ?? `lib_${library}`;
  const isWork = id.startsWith("wrk_");
  const ofWork = useQuery({
    ...queryLibraryWorkRelatedGet({ path: { library_id, work_id: id } }),
    enabled: isWork,
  });
  const ofRec = useQuery({
    ...queryLibraryRecRelatedGet({ path: { library_id, rec_id: id } }),
    enabled: !isWork,
  });
  const related: Related | undefined = isWork ? ofWork.data : ofRec.data;
  const works = related?.works.map((work) => ({ ...work, rec: work.rec_id ?? rec }));
  const above = related?.recs.map(({ id, name, path }) => {
    // Two of the same people and year are told apart by their albums
    const album = path.map(({ name }) => name).join(" › ");
    return { id, name, detail: album === name ? undefined : album };
  });
  const recs = own && id !== here ? [{ id, name: "" }] : above;
  const item = { library_id };
  return (
    <DropdownMenuGroup className="not-first:mt-1 not-first:border-t not-first:pt-1">
      {!(whole && isWork) && <Item {...item} what="Work" icon={kinds.work.icon} all={works} />}
      {!(whole && !isWork) && <Item {...item} what="Recording" icon={kinds.rec.icon} all={recs} />}
      <Item {...item} what="Composer" icon={PenNibIcon} all={related?.composers} />
      <Item {...item} what="Artist" icon={UserSoundIcon} all={related?.artists} />
    </DropdownMenuGroup>
  );
}

/** The id of what the page is about. */
const useHere = () => useLocation({ select: ({ pathname }) => pathname.split("/").at(-1) });

type Place = { id: string; name: string; detail?: string; rec?: string };

/** If there are several, they're in a menu of their own. */
function Item(props: { library_id: string; what: string; icon: Icon; all?: Place[] }) {
  const { library_id, what, icon: Icon, all = [] } = props;
  const here = useHere();
  const label = (
    <>
      <Icon /> Go to {what}
    </>
  );
  const link = ({ id, rec }: Place) => <Link {...pageOf(library_id, id)} state={{ rec }} />;
  const [first] = all;
  if (all.length < 2) {
    const to = first?.id === here ? undefined : first;
    return (
      <DropdownMenuItem disabled={!to} render={to && link(to)}>
        {label}
      </DropdownMenuItem>
    );
  }
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>{label}</DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="max-w-72">
        {all.map((place) => (
          <DropdownMenuItem key={place.id} render={link(place)}>
            <span className="min-w-0">
              {place.name}
              {place.detail && (
                <span className="block text-xs text-muted-foreground">{place.detail}</span>
              )}
            </span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}
