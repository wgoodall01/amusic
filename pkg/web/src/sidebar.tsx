import logo from "../../../assets/generated/logo-on-light.svg";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Home } from "@/home";
import { kinds } from "@/kind";
import { useCurrentLibrary } from "@/libraries";
import { usePlayer, useSmall } from "@/player";
import { MiniPlayer, useLeave } from "@/player_panel";
import { PenNibIcon, SpeakerHifiIcon, type Icon } from "@phosphor-icons/react";
import {
  linkOptions,
  Link,
  useLocation,
  useNavigate,
  type LinkProps,
} from "@tanstack/react-router";
import { useState } from "react";

type Place = { icon: Icon; label: string; link: LinkProps };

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
      icon: kinds.rec.icon,
      label: "Recordings",
      link: linkOptions({ to: "/lib_{$library}/rec", params }),
    },
    {
      icon: kinds.tag.icon,
      label: "Tags",
      link: linkOptions({ to: "/lib_{$library}/tag", params }),
    },
  ];
};

/** Goes down the left of every page, or on a phone, along the bottom. Inside a library, it has the
 * library's pages. */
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
        <PlayerButton />
        <HomeButton />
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

const isHome = ({ pathname }: { pathname: string }) =>
  /^\/(library|profile|(lib_[^/]+\/)?settings)(\/|$)/.test(pathname);
const logoClass =
  "grid size-14 place-items-center rounded-2xl outline-none hover:bg-sidebar-accent focus-visible:ring-3 focus-visible:ring-sidebar-ring/50 data-active:bg-sidebar-primary/15";

/** The logo, which opens `Home`: beside it, or on a phone, as a page. */
function HomeButton() {
  const [open, setOpen] = useState(false);
  const active = useLocation({ select: isHome });
  const icon = <img src={logo} alt="" className="size-10 max-md:size-8" />;
  return (
    <>
      <Link
        to="/library"
        aria-label="Menu"
        data-active={active || undefined}
        className={`${logoClass} md:hidden max-md:h-auto max-md:w-auto max-md:flex-1`}
      >
        {icon}
      </Link>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          aria-label="Menu"
          data-active={active || open || undefined}
          className={`${logoClass} self-center max-md:hidden`}
        >
          {icon}
        </PopoverTrigger>
        <PopoverContent
          side="right"
          align="end"
          sideOffset={8}
          aria-label="Menu"
          className="max-h-(--available-height) w-96 overflow-y-auto overscroll-contain"
        >
          <Home close={() => setOpen(false)} />
        </PopoverContent>
      </Popover>
    </>
  );
}
