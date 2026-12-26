import { Checkbox } from "@base-ui/react/checkbox";
import type {
  Action,
  PlayerEntry,
  PlayerInfo,
  PlayerTrack,
  Tagging,
  UpdatePlayer,
} from "@/api_client";
import {
  mutationControlPlayer,
  mutationUpdatePlayer,
  queryGetComp,
  queryGetPlayerQueue,
  queryGetRec,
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
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import {
  DropdownMenuItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
} from "@/components/ui/dropdown-menu";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@/components/ui/popover";
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { Spinner } from "@/components/ui/spinner";
import { Slider } from "@/components/ui/slider";
import { Problem } from "@/form";
import { kinds } from "@/kind";
import { duration, pageOf } from "@/music";
import { doing, isPlaying, MoreMenu, PlayerSummary, roomsOf, usePlayer, useSmall } from "@/player";
import { PlayerIcon, SpeakerGroupIcon, PlayerWell } from "@/player_icon";
import type { LivePlayer } from "@/player_stream";
import { usePermission } from "@/settings";
import {
  CaretDownIcon,
  CaretUpIcon,
  CheckCircleIcon,
  CircleIcon,
  PauseIcon,
  PlayIcon,
  RewindIcon,
  FastForwardIcon,
  SpeakerHighIcon,
  SpeakerXIcon,
  UserSoundIcon,
  PenNibIcon,
  XIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useMutation, useQueries, useQuery } from "@tanstack/react-query";
import { Link, useLocation, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";

/** Changes something about a player. The server says what came of it. */
function useChange() {
  const control = useMutation(mutationControlPlayer());
  const update = useMutation(mutationUpdatePlayer());
  return {
    control: (id: string, body: Action) =>
      control.mutateAsync({ path: { player_id: id }, body }).catch(() => {}),
    /** Whether it worked. */
    update: (id: string, body: UpdatePlayer) =>
      update.mutateAsync({ path: { player_id: id }, body }).then(
        () => true,
        () => false
      ),
    error: control.error ?? update.error,
  };
}

// These would prevent zooming by pinching, and on a small screen, scrolling the window
const loose = { style: { overflow: "visible" }, className: "touch-auto!" };

/** The page, with the player down its right, where each scrolls by itself. Where there's no room for both, it's a page itself. */
export function BesidePlayer({ children }: { children: ReactNode }) {
  const { allowed, open, setOpen } = usePlayer();
  const shown = !useSmall() && allowed && open;
  const [width] = useState(() => Number(localStorage.getItem("playerWidth")) || 352);
  return (
    <ResizablePanelGroup
      {...loose}
      className="relative min-w-0 max-lg:h-auto! flex-1 touch-auto!"
      resizeTargetMinimumSize={{ coarse: 36, fine: 12 }}
    >
      <ResizablePanel id="page" minSize="24rem" {...loose}>
        <div data-scroll-restoration-id="page" className="lg:h-dvh lg:overflow-y-auto">
          {children}
        </div>
      </ResizablePanel>
      {shown && (
        <>
          <ResizableHandle
            withHandle
            aria-label="Width of the player"
            className="group w-3 bg-transparent"
          />
          <ResizablePanel
            id="player"
            defaultSize={width}
            minSize="18rem"
            maxSize="40rem"
            groupResizeBehavior="preserve-pixel-size"
            onResize={({ inPixels }) =>
              localStorage.setItem("playerWidth", String(Math.round(inPixels)))
            }
            {...loose}
          >
            <PlayerPanel
              close={() => setOpen(false)}
              className="h-dvh overscroll-contain bg-sidebar text-sidebar-foreground"
            />
          </ResizablePanel>
        </>
      )}
    </ResizablePanelGroup>
  );
}

/** Goes back to the page from before the player's own. */
export function useLeave() {
  const { history, navigate } = useRouter();
  return () => (history.canGoBack() ? history.back() : void navigate({ to: "/", replace: true }));
}

/** Everything about the player, in as much space as `className` gives it. */
export function PlayerPanel({ close, className }: { close: () => void; className: string }) {
  const { chosen, all, connected } = usePlayer();
  const [choosing, setChoosing] = useState(false);
  const pick = choosing || !chosen;
  return (
    <aside
      aria-label="Player"
      className={`flex flex-col gap-4 overflow-x-hidden overflow-y-auto pt-[max(0.75rem,env(safe-area-inset-top))] pr-[max(1rem,env(safe-area-inset-right))] pb-3 pl-4 wrap-anywhere ${className}`}
    >
      <div className="flex items-center gap-1">
        <Button
          variant="ghost"
          size="lg"
          className="-ml-2 min-w-0 flex-1 justify-start px-2"
          aria-expanded={pick}
          disabled={!chosen || !connected}
          onClick={() => setChoosing(!choosing)}
        >
          <PlayerIcon of={chosen} className="size-5" />
          <span className="truncate">
            {chosen ? roomsOf(chosen, all ?? []) : "Choose a player"}
          </span>
          {chosen && (pick ? <CaretUpIcon /> : <CaretDownIcon />)}
        </Button>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Close the player"
          className="-mr-2"
          onClick={close}
        >
          <XIcon className="size-5" />
        </Button>
      </div>
      <div className="relative flex min-h-0 flex-1 flex-col">
        <div
          inert={!connected}
          className="flex min-h-0 flex-1 flex-col gap-4 transition-opacity inert:opacity-30"
        >
          {pick ? <Players close={() => setChoosing(false)} /> : <Now on={chosen} />}
        </div>
        {!connected && (
          <p
            role="status"
            className="absolute inset-x-0 top-0 flex h-48 items-center justify-center gap-2 font-medium"
          >
            <Spinner aria-hidden className="size-5" /> Connecting…
          </p>
        )}
      </div>
    </aside>
  );
}

/** Chooses the player to control. */
function Players({ close }: { close: () => void }) {
  const { all, chosen, choose, missing } = usePlayer();
  const isAdmin = usePermission()?.admin;
  const leaders = all?.filter(({ grouped_to }) => !grouped_to) ?? [];
  return (
    <>
      {missing && <p className="text-sm text-muted-foreground">{missing} isn’t on the network.</p>}
      {all && all.length === 0 && (
        <p className="text-sm text-muted-foreground">
          No players found.{" "}
          {isAdmin && (
            <Link to="/settings/media-player" className="underline underline-offset-4">
              Media Players
            </Link>
          )}
        </p>
      )}
      <ul aria-label="Players" className="space-y-1">
        {leaders.map((leader) => (
          <li key={leader.id} className="-mx-2">
            <button
              aria-current={leader.id === chosen?.id || undefined}
              disabled={!leader.status}
              className="w-full rounded-2xl p-2 text-left outline-none hover:bg-sidebar-accent focus-visible:bg-sidebar-accent active:bg-sidebar-accent disabled:opacity-50"
              onClick={() => {
                if (leader.id !== chosen?.id) choose(leader.id);
                close();
              }}
            >
              <PlayerSummary leader={leader} />
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}

/** What's on, and everything to change about it. */
function Now({ on }: { on: LivePlayer }) {
  const { control, error } = useChange();
  const { status } = on;
  if (!status) return <p className="text-sm text-muted-foreground">{on.name} doesn’t answer.</p>;
  return (
    <>
      {status.current ? (
        <Current entry={status.current} tv={status.source === "tv"} />
      ) : (
        <p className="text-muted-foreground">
          {status.source === "tv" ? "Playing the TV" : "Nothing playing"}
        </p>
      )}
      <div className="space-y-2">
        <Position
          key={`position ${on.id}`}
          on={on}
          seek={(position_ms) => control(on.id, { kind: "seek", position_ms })}
        />
        <Transport on={on} control={(action) => void control(on.id, action)} />
        <Volume key={`volume ${on.id}`} on={on} />
      </div>
      <Problem error={error} />
      <Queue on={on} jump={(index) => void control(on.id, { kind: "jump", index })} />
    </>
  );
}

const linkClass = "underline-offset-4 hover:underline";

function Current({ entry, tv }: { entry: PlayerEntry; tv: boolean }) {
  const { track } = entry;
  return (
    <div className="space-y-1" data-testid="current">
      <p className="font-heading text-2xl leading-tight">
        {entry.title ?? (tv ? "TV" : "Something without a name")}
      </p>
      {track ? (
        <div className="text-sm text-muted-foreground">
          {track.comps.map((comp) => {
            const work = comp.path[0] ?? comp;
            return (
              <p key={comp.id}>
                <Link {...pageOf(track.library_id, work.id)} className={linkClass}>
                  {work.name}
                </Link>
              </p>
            );
          })}
          <p>
            <Link {...pageOf(track.library_id, track.rec_id)} className={linkClass}>
              {track.rec_name}
            </Link>
          </p>
        </div>
      ) : (
        <div className="text-sm text-muted-foreground">
          {entry.artist && <p>{entry.artist}</p>}
          {entry.album && entry.album !== entry.title && <p>{entry.album}</p>}
          {!tv && <p>From another app</p>}
        </div>
      )}
    </div>
  );
}

/** What a slider shows. A player goes on reporting the old value for a while after a change, so this
 * keeps to the new one until the player reports the `same`, or for 4 seconds at most. */
function useHeld<T>(reported: T, same: (held: T, reported: T) => boolean) {
  const { all = [] } = usePlayer();
  const heardAt = Math.max(0, ...all.map((player) => player.heardAt));
  const [held, setHeld] = useState<{ value: T; down: boolean; sentAt?: number }>();
  const { sentAt } = held ?? {};
  const arrived = !!sentAt && heardAt > sentAt && same(held!.value, reported);
  useEffect(() => {
    if (!sentAt) return;
    const left = arrived ? 0 : sentAt + 4000 - Date.now();
    const timer = setTimeout(() => setHeld(undefined), left);
    return () => clearTimeout(timer);
  }, [sentAt, arrived]);
  return {
    shown: held?.value ?? reported,
    drag: (value: T) => setHeld({ value, down: true }),
    drop: (value: T) => setHeld({ value, down: false }),
    /** The player has been told. If it was moved again meanwhile, this isn't about that. */
    sent: (value: T) =>
      setHeld((now) =>
        now && !now.down && now.value === value ? { ...now, sentAt: Date.now() } : now
      ),
  };
}

/** Where it is by now: nobody tells us while it only plays on. */
function usePosition(on: LivePlayer) {
  const { heardAt } = on;
  const [now, setNow] = useState(Date.now);
  const moves = on.status?.state === "playing";
  useEffect(() => {
    if (!moves) return;
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [moves]);
  const heard = on.status?.position_ms ?? 0;
  const position = moves ? heard + Math.max(0, now - heardAt) : heard;
  return Math.min(position, on.status?.current?.duration_ms ?? Infinity);
}

function Position({ on, seek }: { on: LivePlayer; seek: (ms: number) => Promise<unknown> }) {
  const position = usePosition(on);
  const { shown, drag, drop, sent } = useHeld(position, (a, b) => Math.abs(a - b) < 5000);
  const length = on.status?.current?.duration_ms;
  if (!length) return null;
  return (
    <Slider
      aria-label="Position"
      inside={
        <div className="flex h-full items-center justify-between px-2.5 text-[0.6875rem] leading-none font-medium tabular-nums">
          <span>{duration(shown)}</span>
          <span>{duration(length)}</span>
        </div>
      }
      value={shown}
      max={length}
      step={1000}
      disabled={!on.status?.can.includes("seek")}
      onValueChange={(value) => drag(Number(value))}
      onValueCommitted={(value) => {
        drop(Number(value));
        void seek(Math.round(Number(value))).then(() => sent(Number(value)));
      }}
    />
  );
}

function Transport({ on, control }: { on: LivePlayer; control: (action: Action) => void }) {
  const position = usePosition(on);
  const can = on.status?.can ?? [];
  const playing = isPlaying(on);
  const track = on.status?.current?.track;
  // Near its beginning, it goes to the one before
  const restart = can.includes("seek") && (position > 3000 || !can.includes("previous"));
  return (
    // Its circle fills the button, and theirs don't, so this makes the gaps look the same
    <div className="flex items-center">
      <PlayPause on={on} control={control} className="mr-3.25 size-11 rounded-full" />
      <Button
        variant="ghost"
        className="size-11"
        aria-label="Previous"
        disabled={!restart && !can.includes("previous")}
        onClick={() => control(restart ? { kind: "seek", position_ms: 0 } : { kind: "previous" })}
      >
        <RewindIcon weight="light" className="size-7" />
      </Button>
      <Button
        variant="ghost"
        className="size-11"
        aria-label="Next"
        disabled={!can.includes("next") || (!playing && !on.status?.current)}
        onClick={() => control({ kind: "next" })}
      >
        <FastForwardIcon weight="light" className="size-7" />
      </Button>
      <div className="-mr-2 ml-auto flex">
        <Group on={on} />
        {track && <GoTo key={track.id} track={track} />}
      </div>
    </div>
  );
}

/** Chooses which players play this together. */
function Group({ on }: { on: LivePlayer }) {
  const { all } = usePlayer();
  const small = useSmall();
  const able =
    all?.filter(
      ({ groupable, protocol_id }) =>
        groupable === "same_protocol" && protocol_id === on.protocol_id
    ) ?? [];
  if (on.groupable === "never" || able.length < 2) return null;
  const [Root, Trigger, Content, Title] = small
    ? [Dialog, DialogTrigger, DialogContent, DialogTitle]
    : [Popover, PopoverTrigger, PopoverContent, PopoverTitle];
  const place = small ? {} : ({ side: "left", align: "start", sideOffset: 0 } as const);
  return (
    <Root>
      <Trigger
        render={
          <Button variant="ghost" size="icon-lg" aria-label="Group">
            <SpeakerGroupIcon className="size-7" />
          </Button>
        }
      />
      <Content {...place}>
        <Title className="font-sans text-base font-medium">Group Players</Title>
        <Members on={on} able={able} />
      </Content>
    </Root>
  );
}

function Members({ on, able }: { on: PlayerInfo; able: PlayerInfo[] }) {
  return (
    <div className="space-y-3">
      {able.map((player) => (
        <Member
          key={player.id}
          player={player}
          on={on}
          others={able.filter(({ grouped_to }) => grouped_to === on.id).map(({ id }) => id)}
        />
      ))}
    </div>
  );
}

/** Whether a player plays along with `on`, which `others` do. */
function Member(props: { player: PlayerInfo; on: PlayerInfo; others: string[] }) {
  const { player, on, others } = props;
  const { follow } = usePlayer();
  const { update, error } = useChange();
  const [asking, setAsking] = useState(false);
  const leads = player.id === on.id;
  const joined = leads || player.grouped_to === on.id;

  // Speakers take a moment to do it, and we hear when they have
  const [wanted, setWanted] = useState<boolean>();
  if (wanted === joined) setWanted(undefined);
  useEffect(() => {
    if (wanted === undefined) return;
    const giveUp = setTimeout(() => setWanted(undefined), 10_000);
    return () => clearTimeout(giveUp);
  }, [wanted]);

  const busy = wanted !== undefined;
  const checked = wanted ?? joined;

  async function change(join: boolean) {
    setWanted(join);
    // The leader can leave too. Its music goes on in the other rooms, and so do we
    if (leads) follow(others);
    if (!(await update(player.id, { grouped_to: join ? on.id : null }))) setWanted(undefined);
  }

  return (
    <div>
      <Checkbox.Root
        className="flex w-full cursor-default items-center gap-3 rounded-xl text-left text-base font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/50 data-disabled:opacity-50"
        disabled={player.volume === null || (leads && others.length === 0)}
        readOnly={busy}
        aria-busy={busy}
        checked={checked}
        onCheckedChange={(join) => {
          if (join && isPlaying(player)) setAsking(true);
          else void change(join);
        }}
      >
        <PlayerWell of={player} />
        <span className="min-w-0 flex-1 leading-snug wrap-anywhere">{player.name}</span>
        {busy ? (
          <Spinner aria-hidden className="size-6 shrink-0 text-primary" />
        ) : checked ? (
          <CheckCircleIcon weight="fill" className="size-6 shrink-0 text-primary" />
        ) : (
          <CircleIcon className="size-6 shrink-0 text-muted-foreground" />
        )}
      </Checkbox.Root>
      <Problem error={error} />
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Interrupt {player.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              {doing(player)}. It stops, and plays along with {on.name}.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                setAsking(false);
                void change(true);
              }}
            >
              Play along
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

type Named = { id: string; name: string };

/** Leads to the pages about a track from a library. */
function GoTo({ track }: { track: PlayerTrack }) {
  const { library_id, rec_id, comps } = track;
  const rec = useQuery(queryGetRec({ path: { library_id, rec_id } })).data;
  const played = useQueries({
    queries: comps.map(({ id }) => queryGetComp({ path: { library_id, comp_id: id } })),
  });
  const composers = played
    .flatMap(({ data }) => (data ? [...data.taggings, ...data.inherited] : []))
    .filter(({ attr }) => attr === "composer");
  // Soloists, conductors, orchestras, and those that aren't said to be anything
  const artists = rec?.taggings.filter(
    ({ tag }) => tag?.kind === "person" || tag?.kind === "group"
  );
  return (
    <MoreMenu name="what’s playing">
      <GoToItem
        track={track}
        what="Work"
        icon={kinds.work.icon}
        all={comps.map((c) => c.path[0] ?? c)}
      />
      <GoToItem
        track={track}
        what="Recording"
        icon={kinds.rec.icon}
        all={[{ id: rec_id, name: track.rec_name }]}
      />
      <GoToItem track={track} what="Composer" icon={PenNibIcon} all={tagsOf(composers)} />
      <GoToItem track={track} what="Artist" icon={UserSoundIcon} all={tagsOf(artists)} />
    </MoreMenu>
  );
}

const tagsOf = (taggings: Tagging[] = []) => taggings.flatMap(({ tag }) => tag ?? []);

/** If there are several, they're in a menu of their own. */
function GoToItem(props: { track: PlayerTrack; what: string; icon: Icon; all: Named[] }) {
  const { track, what, icon: Icon } = props;
  const all = [...new Map(props.all.map((one) => [one.id, one])).values()];
  const label = (
    <>
      <Icon /> Go to {what}
    </>
  );
  // On a work's page, the recording that's playing is the chosen one
  const link = ({ id }: Named) => (
    <Link {...pageOf(track.library_id, id)} state={{ rec: track.rec_id }} />
  );
  if (all.length < 2)
    return (
      <DropdownMenuItem disabled={!all[0]} render={all[0] && link(all[0])}>
        {label}
      </DropdownMenuItem>
    );
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>{label}</DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="max-w-64">
        {all.map((one) => (
          <DropdownMenuItem key={one.id} render={link(one)}>
            {one.name}
          </DropdownMenuItem>
        ))}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}

function PlayPause(props: {
  on: PlayerInfo;
  control: (action: Action) => void;
  className: string;
  variant?: "ghost";
}) {
  const { on, control, className, variant } = props;
  const can = on.status?.can ?? [];
  // Radio and the like can't be paused, only stopped
  const halt = can.includes("pause") ? "pause" : "stop";
  const kind = isPlaying(on) ? halt : "play";
  const Icon = kind === "play" ? PlayIcon : PauseIcon;
  return (
    <Button
      variant={variant}
      className={className}
      aria-label={kind === "play" ? "Play" : "Pause"}
      disabled={!can.includes(kind) || !on.status?.current}
      onClick={() => control({ kind })}
    >
      <Icon weight="fill" className="size-6" />
    </Button>
  );
}

/** How loud each room is by its player's id, and the `group` as a whole. */
type Volumes = Record<string, number>;

function withoutGroup({ ...rooms }: Volumes) {
  delete rooms.group;
  return rooms;
}

const average = (volumes: number[]) => volumes.reduce((a, b) => a + b, 0) / volumes.length;

/** What Sonos does to each room when the group's volume changes: they all go the same part of the way to
 * 0, or to 100. So they keep their order, and get there together. */
function withGroup(volumes: Volumes, group: number): Volumes {
  const rooms = withoutGroup(volumes);
  const from = average(Object.values(rooms));
  const move = (volume: number) =>
    group < from
      ? (volume * group) / from
      : volume + ((100 - volume) * (group - from)) / (100 - from || 1);
  return { ...Object.fromEntries(Object.entries(rooms).map(([id, v]) => [id, move(v)])), group };
}

function withRoom(volumes: Volumes, id: string, volume: number): Volumes {
  const rooms = { ...withoutGroup(volumes), [id]: volume };
  return { ...rooms, group: average(Object.values(rooms)) };
}

/** The volumes of a leader and its group, which move together. While one is dragged, each change is sent at
 * least 50 ms after the one before, without those that it's only dragged past. */
function useVolumes(on: PlayerInfo, rooms: PlayerInfo[]) {
  const { update, error } = useChange();
  const reported: Volumes = { group: on.status?.group_volume ?? 0 };
  for (const { id, volume } of rooms) if (volume !== null) reported[id] = volume;
  // Our guess may be off by a little, since Sonos rounds
  const { shown, drag, drop, sent } = useHeld(reported, (held, now) =>
    Object.keys(held).every((id) => Math.abs(held[id]! - (now[id] ?? held[id]!)) < 2)
  );
  const wanted = useRef(new Map<string, Volumes>());
  const sending = useRef(false);
  // As the server does, so that dragging to 0 and back restores the differences between the rooms
  const before = useRef<{ volumes: Volumes; at: number }>(undefined);

  async function send() {
    if (sending.current) return;
    sending.current = true;
    for (;;) {
      await new Promise((done) => setTimeout(done, 50));
      const [next] = wanted.current;
      if (!next) break;
      const [id, volumes] = next;
      wanted.current.delete(id);
      const volume = Math.round(volumes[id]!);
      await (id === "group" ? update(on.id, { group_volume: volume }) : update(id, { volume }));
      sent(volumes);
    }
    sending.current = false;
  }

  function change(id: string, volume: number, down: boolean) {
    let volumes: Volumes;
    if (id === "group") {
      const now = Date.now();
      if (!before.current || now - before.current.at > 3000)
        before.current = { volumes: shown, at: now };
      before.current.at = now;
      volumes = withGroup(before.current.volumes, volume);
    } else {
      before.current = undefined;
      volumes = withRoom(shown, id, volume);
    }
    (down ? drag : drop)(volumes);
    wanted.current.set(id, volumes);
    void send();
  }

  return { volumes: { ...reported, ...shown }, change, error };
}

function Volume({ on }: { on: PlayerInfo }) {
  const { all } = usePlayer();
  const [each, setEach] = useState(false);
  const rooms = [on, ...(all?.filter(({ grouped_to }) => grouped_to === on.id) ?? [])];
  const { volumes, change, error } = useVolumes(on, rooms);
  const slider = (id: string, label: string) => (
    <Loudness
      label={label}
      volume={volumes[id] ?? 0}
      change={(volume, down) => change(id, volume, down)}
    />
  );
  if (rooms.length === 1)
    return (
      <>
        <Room room={on}>{slider(on.id, "Volume")}</Room>
        <Problem error={error} />
      </>
    );
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2">
        <SpeakerHighIcon className="m-2 size-5 shrink-0" />
        {slider("group", "Volume of the group")}
        <Button
          variant="ghost"
          size="icon"
          aria-label="Volume of each room"
          aria-expanded={each}
          onClick={() => setEach(!each)}
        >
          {each ? <CaretUpIcon /> : <CaretDownIcon />}
        </Button>
      </div>
      {each &&
        rooms.map((room) => (
          <div key={room.id}>
            <p className="ml-11 text-sm">{room.name}</p>
            <Room room={room}>{slider(room.id, `Volume of ${room.name}`)}</Room>
          </div>
        ))}
      <Problem error={error} />
    </div>
  );
}

function Room({ room, children }: { room: PlayerInfo; children: ReactNode }) {
  const { update, error } = useChange();
  if (room.volume === null)
    return <p className="ml-11 text-sm text-muted-foreground">Not answering</p>;
  return (
    <>
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Mute ${room.name}`}
          aria-pressed={room.muted}
          onClick={() => void update(room.id, { muted: !room.muted })}
        >
          {room.muted ? (
            <SpeakerXIcon className="size-5" />
          ) : (
            <SpeakerHighIcon className="size-5" />
          )}
        </Button>
        {children}
      </div>
      <Problem error={error} />
    </>
  );
}

function Loudness(props: {
  label: string;
  volume: number;
  change: (volume: number, down: boolean) => void;
}) {
  const { label, change } = props;
  const volume = Math.round(props.volume);
  return (
    <>
      <Slider
        aria-label={label}
        value={volume}
        onValueChange={(value) => change(Number(value), true)}
        onValueCommitted={(value) => change(Number(value), false)}
      />
      <span className="w-7 shrink-0 text-right text-sm text-muted-foreground tabular-nums">
        {volume}
      </span>
    </>
  );
}

function Queue({ on, jump }: { on: PlayerInfo; jump: (index: number) => void }) {
  const index = on.status?.index;
  const { data: queue = [] } = useQuery(queryGetPlayerQueue({ path: { player_id: on.id } }));
  const list = useRef<HTMLOListElement>(null);
  const current = useRef<HTMLLIElement>(null);
  const known = queue.length > 0;
  useEffect(() => {
    const [all, here] = [list.current, current.current];
    if (all && here) all.scrollTop = here.offsetTop - all.clientHeight / 3;
  }, [index, known]);
  if (!known) return null;
  return (
    <section className="flex min-h-48 flex-1 flex-col gap-2">
      <h2 className="text-xl">
        Queue
        <span className="ml-2 font-sans text-sm text-muted-foreground">{queue.length}</span>
      </h2>
      <ol ref={list} aria-label="Queue" className="relative -mx-2 min-h-0 flex-1 overflow-y-auto">
        {queue.map((entry, n) => (
          <li key={n} ref={n === index ? current : undefined}>
            <button
              aria-current={n === index || undefined}
              className="flex w-full items-baseline gap-3 rounded-lg px-2 py-2 text-left text-sm outline-none hover:bg-sidebar-accent focus-visible:bg-sidebar-accent active:bg-sidebar-accent aria-current:font-medium aria-current:text-primary"
              onClick={() => jump(n)}
            >
              <span className="min-w-0 flex-1">
                <span className="line-clamp-2">{entry.title ?? "Something without a name"}</span>
                {isNew(queue, n) && (
                  <span className="block truncate font-normal text-muted-foreground">
                    {entry.track?.rec_name ?? entry.artist}
                  </span>
                )}
              </span>
              <span className="font-normal text-muted-foreground tabular-nums">
                {duration(entry.duration_ms)}
              </span>
            </button>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** Whether it's by somebody else than the one before. An opera only has to say it once. */
const isNew = (queue: PlayerEntry[], n: number) => {
  const by = (entry?: PlayerEntry) => entry?.track?.rec_id ?? entry?.artist;
  return by(queue[n]) !== by(queue[n - 1]);
};

/** Fills as much of a line as has played of the track. */
function Played({ on }: { on: LivePlayer }) {
  const position = usePosition(on);
  const length = on.status?.current?.duration_ms;
  if (!length) return null;
  return (
    <div
      data-testid="played"
      className="h-full bg-primary"
      style={{ width: `${(100 * position) / length}%` }}
    />
  );
}

/** On a phone, above the bar along the bottom. Leads to the player's page. */
export function MiniPlayer() {
  const { allowed, all, chosen, connected, missing, remembered } = usePlayer();
  const { control } = useChange();
  const here = useLocation({ select: ({ pathname }) => pathname === "/player" });
  const any = all ? all.length > 0 || missing : remembered;
  if (here || !allowed || !any) return null;
  return (
    <div
      data-connected={connected || undefined}
      className="relative flex items-center gap-2 border-b border-background bg-sidebar px-2 pt-1.5 pb-1 md:hidden"
    >
      <div aria-hidden className="absolute inset-x-0 top-0 h-0.5 bg-primary/20">
        {chosen && <Played on={chosen} />}
      </div>
      <Link
        to="/player"
        className="flex min-h-14 min-w-0 flex-1 items-center gap-3 rounded-lg p-2 text-left text-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        aria-label="Open the player"
      >
        {connected ? (
          <PlayerIcon of={chosen} className="size-6 shrink-0" />
        ) : (
          <Spinner className="size-6 shrink-0" />
        )}
        {!connected ? (
          <span>Connecting…</span>
        ) : chosen ? (
          <span className="min-w-0">
            <span className="block truncate font-medium">
              {chosen.status?.current?.title ?? doing(chosen)}
            </span>
            <span className="block truncate text-muted-foreground">
              {roomsOf(chosen, all ?? [])}
            </span>
          </span>
        ) : (
          <span>{missing ? `${missing} isn’t on the network` : "Choose a player"}</span>
        )}
      </Link>
      {connected && chosen?.status?.current && (
        <PlayPause
          on={chosen}
          variant="ghost"
          className="size-11"
          control={(action) => void control(chosen.id, action)}
        />
      )}
    </div>
  );
}
