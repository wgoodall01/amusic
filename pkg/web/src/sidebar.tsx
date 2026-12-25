import {
  DotsNineIcon,
  GearIcon,
  MusicNotesIcon,
  PenNibIcon,
  PlaylistIcon,
  TagIcon,
  UserCircleIcon,
  VinylRecordIcon,
  type Icon,
} from "@phosphor-icons/react";
import { linkOptions, Link, useParams, type LinkProps } from "@tanstack/react-router";

/** Goes down the left of every page, or on a phone, along the bottom. Inside a library, it has the
 * library's pages too. A phone has no room then for the settings and profile, which are a tap away at
 * Libraries. */
export function Sidebar() {
  const { library } = useParams({ strict: false });
  return (
    <div className="sticky z-10 shrink-0 max-md:bottom-0 md:top-0 md:h-dvh md:py-3">
      <nav
        aria-label="Main"
        className="flex bg-sidebar text-sidebar-foreground max-md:border-t max-md:px-1 max-md:pt-1 max-md:pb-[max(0.25rem,env(safe-area-inset-bottom))] md:h-full md:w-[calc(6rem+env(safe-area-inset-left))] md:flex-col md:gap-1 md:overflow-y-auto md:rounded-r-2xl md:border md:border-l-0 md:py-3 md:pr-2 md:pl-[calc(0.5rem+env(safe-area-inset-left))]"
      >
        <Item icon={DotsNineIcon} label="Libraries" link={linkOptions({ to: "/" })} />
        {library && (
          <>
            <hr className="mx-3 my-1 max-md:hidden" />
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
              icon={VinylRecordIcon}
              label="Releases"
              link={linkOptions({ to: "/lib_{$library}/release", params: { library } })}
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
        <div className="grow max-md:hidden" />
        <div className={library ? "contents max-md:hidden" : "contents"}>
          <Item icon={GearIcon} label="Settings" link={linkOptions({ to: "/settings" })} />
          <Item icon={UserCircleIcon} label="Profile" link={linkOptions({ to: "/profile" })} />
        </div>
      </nav>
    </div>
  );
}

function Item({ icon: Icon, label, link }: { icon: Icon; label: string; link: LinkProps }) {
  return (
    <Link
      {...link}
      activeOptions={{ exact: link.to === "/" }}
      className="group flex flex-col items-center gap-1 rounded-xl py-1.5 text-xs outline-none max-md:min-w-0 max-md:flex-1 max-md:gap-0 max-md:py-1 max-md:text-[0.6875rem] focus-visible:ring-3 focus-visible:ring-sidebar-ring/50"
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
