import {
  DotsNineIcon,
  GearIcon,
  MusicNotesIcon,
  PenNibIcon,
  PlaylistIcon,
  TagIcon,
  UserCircleIcon,
  type Icon,
} from "@phosphor-icons/react";
import { linkOptions, Link, useParams, type LinkProps } from "@tanstack/react-router";

/** Goes down the left of every page. Inside a library, it has the library's pages too. */
export function Sidebar() {
  const { library } = useParams({ strict: false });
  return (
    <div className="sticky top-0 h-dvh shrink-0 py-3">
      <nav
        aria-label="Main"
        className="flex h-full w-24 flex-col gap-1 overflow-y-auto rounded-r-2xl border border-l-0 bg-sidebar px-2 py-3 text-sidebar-foreground"
      >
        <Item icon={DotsNineIcon} label="Libraries" link={linkOptions({ to: "/" })} />
        {library && (
          <>
            <hr className="mx-3 my-1" />
            <Item
              icon={MusicNotesIcon}
              label="Works"
              link={linkOptions({ to: "/lib_{$library}/work", params: { library } })}
            />
            <Item
              icon={PenNibIcon}
              label="Composers"
              link={linkOptions({ to: "/lib_{$library}/composer", params: { library } })}
            />
            <Item
              icon={TagIcon}
              label="Tags"
              link={linkOptions({ to: "/lib_{$library}/tag", params: { library } })}
            />
            <Item
              icon={PlaylistIcon}
              label="Playlists"
              link={linkOptions({ to: "/lib_{$library}/playlist", params: { library } })}
            />
          </>
        )}
        <div className="grow" />
        <Item icon={GearIcon} label="Settings" link={linkOptions({ to: "/settings" })} />
        <Item icon={UserCircleIcon} label="Profile" link={linkOptions({ to: "/profile" })} />
      </nav>
    </div>
  );
}

function Item({ icon: Icon, label, link }: { icon: Icon; label: string; link: LinkProps }) {
  return (
    <Link
      {...link}
      activeOptions={{ exact: link.to === "/" }}
      className="group flex flex-col items-center gap-1 rounded-xl py-1.5 text-xs outline-none focus-visible:ring-3 focus-visible:ring-sidebar-ring/50"
    >
      {({ isActive }) => (
        <>
          <span className="grid h-9 w-14 place-items-center rounded-full transition-colors group-hover:bg-sidebar-accent group-active:bg-sidebar-accent group-data-[status=active]:bg-sidebar-primary/15 group-data-[status=active]:text-primary">
            <Icon className="size-6" weight={isActive ? "fill" : "regular"} />
          </span>
          <span className="group-data-[status=active]:font-medium">{label}</span>
        </>
      )}
    </Link>
  );
}
