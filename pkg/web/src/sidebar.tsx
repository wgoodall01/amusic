import { mutationDeleteSession, queryGetLibrary } from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { kinds } from "@/kind";
import { usePlayer, useSmall } from "@/player";
import { MiniPlayer, useLeave } from "@/player_panel";
import { usePermission } from "@/settings";
import {
  DotsNineIcon,
  DotsThreeIcon,
  GearIcon,
  PenNibIcon,
  SignOutIcon,
  SlidersHorizontalIcon,
  SpeakerHifiIcon,
  UserCircleIcon,
  UserIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import {
  linkOptions,
  Link,
  useLocation,
  useNavigate,
  useParams,
  type LinkProps,
} from "@tanstack/react-router";
import { useEffect } from "react";

type Place = { icon: Icon; label: string; link: LinkProps };

const libraries: Place = {
  icon: DotsNineIcon,
  label: "Libraries",
  link: linkOptions({ to: "/library" }),
};

const inLibrary = (library: string): Place[] => {
  const params = { library };
  return [
    {
      icon: PenNibIcon,
      label: "Composers",
      link: linkOptions({ to: "/lib_{$library}/composer", params }),
    },
    {
      icon: kinds.work.icon,
      label: "Works",
      link: linkOptions({ to: "/lib_{$library}/work", params }),
    },
    {
      icon: kinds.release.icon,
      label: "Releases",
      link: linkOptions({ to: "/lib_{$library}/release", params }),
    },
    {
      icon: kinds.tag.icon,
      label: "Tags",
      link: linkOptions({ to: "/lib_{$library}/tag", params }),
    },
  ];
};

/** The library in the address, or else the last one that was, unless it's gone. Each browser tab has
 * its own, and a refresh keeps it. */
function useCurrentLibrary() {
  const { library } = useParams({ strict: false });
  useEffect(() => {
    if (library) sessionStorage.setItem("library", library);
  }, [library]);
  const current = library ?? sessionStorage.getItem("library") ?? undefined;
  const { isError } = useQuery({
    ...queryGetLibrary({ path: { library_id: `lib_${current}` } }),
    enabled: !!current,
  });
  return library ?? (isError ? undefined : current);
}

/** Goes down the left of every page, or on a phone, along the bottom. Inside a library, it has the
 * library's pages, and a phone has everything else in one menu. */
export function Sidebar() {
  const library = useCurrentLibrary();
  return (
    <div className="sticky z-10 shrink-0 max-md:bottom-0 md:top-0 md:h-dvh">
      <MiniPlayer />
      <nav
        aria-label="Main"
        className="flex bg-sidebar text-sidebar-foreground max-md:px-1 max-md:pt-1 max-md:pb-[max(0.25rem,env(safe-area-inset-bottom))] md:h-full md:w-[calc(6rem+env(safe-area-inset-left))] md:flex-col md:gap-1 md:overflow-y-auto md:pt-[max(0.75rem,env(safe-area-inset-top))] md:pb-[max(0.75rem,env(safe-area-inset-bottom))] md:pr-2 md:pl-[calc(0.5rem+env(safe-area-inset-left))]"
      >
        {library && inLibrary(library).map((place) => <Item key={place.label} {...place} />)}
        <div className="grow max-md:hidden" />
        <div className={library ? "contents max-md:hidden" : "contents"}>
          <PlayerButton />
          <Item {...libraries} />
          <Menu icon={UserCircleIcon} label="Account" library={library} />
        </div>
        {library && (
          <div className="contents md:hidden">
            <Menu icon={DotsThreeIcon} label="More" library={library} places={[libraries]} />
          </div>
        )}
      </nav>
    </div>
  );
}

const itemClass =
  "group flex flex-col items-center gap-1 rounded-xl py-1.5 text-xs outline-none max-md:min-w-0 max-md:flex-1 max-md:gap-0 max-md:py-1 max-md:text-[0.6875rem] focus-visible:ring-3 focus-visible:ring-sidebar-ring/50";
const iconClass =
  "grid h-9 w-14 place-items-center rounded-full transition-colors group-hover:bg-sidebar-accent group-active:bg-sidebar-accent group-data-[status=active]:bg-sidebar-primary/15 group-data-[status=active]:text-primary";

function Item({ icon: Icon, label, link }: Place) {
  return (
    <Link {...link} className={itemClass}>
      {({ isActive }) => (
        <>
          <span className={iconClass}>
            <Icon className="size-6" weight={isActive ? "fill" : "regular"} />
          </span>
          <span className="group-data-[status=active]:font-medium">{label}</span>
        </>
      )}
    </Link>
  );
}

/** Shows and hides the player. A phone has the `MiniPlayer` for that. */
function PlayerButton() {
  const { allowed, open: beside, setOpen } = usePlayer();
  const small = useSmall();
  const navigate = useNavigate();
  const leave = useLeave();
  const here = useLocation({ select: ({ pathname }) => pathname === "/player" });
  const open = small ? here : beside;
  const toggle = () => {
    if (!small) setOpen(!open);
    else if (open) leave();
    else void navigate({ to: "/player" });
  };
  if (!allowed) return null;
  return (
    <button
      className={`${itemClass} max-md:hidden`}
      aria-expanded={open}
      data-status={open ? "active" : undefined}
      onClick={toggle}
    >
      <span className={iconClass}>
        <SpeakerHifiIcon className="size-6" weight={open ? "fill" : "regular"} />
      </span>
      <span className="group-data-[status=active]:font-medium">Player</span>
    </button>
  );
}

/** What's about the user, and the settings that they may change. */
function Menu(props: { icon: Icon; label: string; library?: string; places?: Place[] }) {
  const { icon: Icon, label, library, places = [] } = props;
  const permission = usePermission();
  const navigate = useNavigate();
  const active = useLocation({
    select: ({ pathname }) =>
      /^\/(lib_[^/]+\/)?(settings|profile)(\/|$)/.test(pathname) ||
      places.some(({ link }) => link.to === pathname),
  });
  const logOut = useMutation({
    ...mutationDeleteSession(),
    onSettled: async () => {
      await navigate({ to: "/library" }); // The next login, maybe somebody else's, doesn't start here
      setToken();
    },
  });
  const all = [
    ...places,
    { icon: UserIcon, label: "Profile", link: linkOptions({ to: "/profile" }) },
  ];
  if (permission?.write && library)
    all.push({
      icon: SlidersHorizontalIcon,
      label: "Library Setup",
      link: linkOptions({ to: "/lib_{$library}/settings", params: { library } }),
    });
  if (permission?.admin)
    all.push({
      icon: GearIcon,
      label: "Settings",
      link: linkOptions({ to: "/settings" }),
    });
  return (
    <DropdownMenu>
      <DropdownMenuTrigger className={itemClass} data-status={active ? "active" : undefined}>
        <span className={iconClass}>
          <Icon className="size-6" weight={active ? "fill" : "regular"} />
        </span>
        <span className="group-data-[status=active]:font-medium">{label}</span>
      </DropdownMenuTrigger>
      <DropdownMenuContent side="top" align="start" className="w-52">
        {all.map(({ icon: Icon, label, link }) => (
          <DropdownMenuItem key={label} render={<Link {...link} />}>
            <Icon /> {label}
          </DropdownMenuItem>
        ))}
        <DropdownMenuSeparator />
        <DropdownMenuItem disabled={logOut.isPending} onClick={() => logOut.mutate({})}>
          <SignOutIcon /> Log out
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
