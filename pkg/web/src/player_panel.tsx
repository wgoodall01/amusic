import type { Action, PlayerEntry, PlayerInfo, UpdatePlayer } from "@/api_client";
import {
  mutationControlPlayer,
  mutationRefreshPlayers,
  mutationUpdatePlayer,
  queryGetPlayerQueue,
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
import { RadioGroup } from "@/components/ui/radio-group";
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { Slider } from "@/components/ui/slider";
import { CheckField, Problem, RadioCard } from "@/form";
import { duration, pageOf } from "@/music";
import {
  doing,
  isAboutPlayers,
  isPlaying,
  PlayerSummary,
  roomsOf,
  usePlayer,
  useSmall,
} from "@/player";
import {
  CaretDownIcon,
  CaretUpIcon,
  PauseIcon,
  PlayIcon,
  SkipBackIcon,
  SkipForwardIcon,
  SpeakerHifiIcon,
  SpeakerHighIcon,
  SpeakerXIcon,
  XIcon,
} from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useLocation, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";

/** Changes something about a player, and then asks how it is. */
function useChange() {
  const queryClient = useQueryClient();
  const onSettled = () => queryClient.invalidateQueries({ predicate: isAboutPlayers });
  const control = useMutation({ ...mutationControlPlayer(), onSettled });
  const update = useMutation({ ...mutationUpdatePlayer(), onSettled });
  return {
    control: (id: string, body: Action) =>
      control.mutateAsync({ path: { player_id: id }, body }).catch(() => {}),
    update: (id: string, body: UpdatePlayer) =>
      update.mutateAsync({ path: { player_id: id }, body }).catch(() => {}),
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
              className="h-dvh overscroll-contain rounded-l-2xl border-y-12 border-transparent bg-sidebar bg-clip-padding text-sidebar-foreground"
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
  const { chosen, all } = usePlayer();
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
          disabled={!chosen}
          onClick={() => setChoosing(!choosing)}
        >
          <SpeakerHifiIcon className="size-5" />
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
      {pick ? <Players close={() => setChoosing(false)} /> : <Now key={chosen.id} on={chosen} />}
    </aside>
  );
}

/** Chooses the player to control, and what's grouped to it. */
function Players({ close }: { close: () => void }) {
  const { all, chosen, choose } = usePlayer();
  const queryClient = useQueryClient();
  const { update, error } = useChange();
  const [joining, setJoining] = useState<PlayerInfo>();
  const refresh = useMutation({
    ...mutationRefreshPlayers(),
    onSettled: () => queryClient.invalidateQueries({ predicate: isAboutPlayers }),
  });
  const leaders = all?.filter(({ grouped_to }) => !grouped_to) ?? [];
  const others = all?.filter(({ id, can_group }) => can_group && id !== chosen?.id) ?? [];
  return (
    <>
      {all && all.length === 0 && (
        <p className="text-sm text-muted-foreground">
          No players found. If there are any, a firewall may hide them. Set <code>SONOS_HOST</code>{" "}
          on the server to the IP address of one.
        </p>
      )}
      <RadioGroup
        aria-label="Players"
        value={chosen?.id ?? null}
        onValueChange={(id: string) => {
          choose(id);
          close();
        }}
      >
        {leaders.map((leader) => (
          <RadioCard key={leader.id} value={leader.id} disabled={!leader.status}>
            <PlayerSummary leader={leader} />
          </RadioCard>
        ))}
      </RadioGroup>
      {chosen?.can_group && others.length > 0 && (
        <fieldset className="space-y-3">
          <legend className="mb-3 font-medium">Play along with {chosen.name}</legend>
          {others.map((other) => (
            <CheckField
              key={other.id}
              disabled={other.volume === null}
              checked={other.grouped_to === chosen.id}
              onCheckedChange={(checked) => {
                if (!checked) void update(other.id, { grouped_to: null });
                else if (isPlaying(other)) setJoining(other);
                else void update(other.id, { grouped_to: chosen.id });
              }}
            >
              {other.name}
            </CheckField>
          ))}
        </fieldset>
      )}
      <Problem error={error ?? refresh.error} />
      <Button
        variant="outline"
        className="self-start"
        disabled={refresh.isPending}
        onClick={() => refresh.mutate({})}
      >
        {refresh.isPending ? "Looking…" : "Look for players"}
      </Button>
      <AlertDialog open={!!joining} onOpenChange={(open) => !open && setJoining(undefined)}>
        {joining && chosen && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Interrupt {joining.name}?</AlertDialogTitle>
              <AlertDialogDescription>
                {doing(joining)}. It stops, and plays along with {chosen.name}.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  void update(joining.id, { grouped_to: chosen.id });
                  setJoining(undefined);
                }}
              >
                Play along
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
    </>
  );
}

/** What's on, and everything to change about it. */
function Now({ on }: { on: PlayerInfo }) {
  const { control, update, error } = useChange();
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
      <Position on={on} seek={(position_ms) => control(on.id, { kind: "seek", position_ms })} />
      <Transport on={on} control={(action) => void control(on.id, action)} />
      <Volume on={on} update={update} />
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
 * keeps to the new one until the player reports it, within `near`, or for 4 seconds at most. */
function useHeld(reported: number, near: number) {
  const { heardAt } = usePlayer();
  const [held, setHeld] = useState<{ value: number; down: boolean; sentAt?: number }>();
  const { sentAt } = held ?? {};
  const arrived = !!sentAt && heardAt > sentAt && Math.abs(reported - held!.value) <= near;
  useEffect(() => {
    if (!sentAt) return;
    const left = arrived ? 0 : sentAt + 4000 - Date.now();
    const timer = setTimeout(() => setHeld(undefined), left);
    return () => clearTimeout(timer);
  }, [sentAt, arrived]);
  return {
    shown: held?.value ?? reported,
    drag: (value: number) => setHeld({ value, down: true }),
    drop: (value: number) => setHeld({ value, down: false }),
    /** The player has been told. If it was moved again meanwhile, this isn't about that. */
    sent: (value: number) =>
      setHeld((now) =>
        now && !now.down && now.value === value ? { ...now, sentAt: Date.now() } : now
      ),
  };
}

/** Where it is by now: we only ask every few seconds. */
function usePosition(on: PlayerInfo) {
  const { heardAt } = usePlayer();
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

function Position({ on, seek }: { on: PlayerInfo; seek: (ms: number) => Promise<unknown> }) {
  const position = usePosition(on);
  const { shown, drag, drop, sent } = useHeld(position, 5000);
  const length = on.status?.current?.duration_ms;
  if (!length) return null;
  return (
    <div className="space-y-1">
      <Slider
        aria-label="Position"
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
      <div className="flex justify-between text-xs text-muted-foreground tabular-nums">
        <span>{duration(shown)}</span>
        <span>{duration(length)}</span>
      </div>
    </div>
  );
}

function Transport({ on, control }: { on: PlayerInfo; control: (action: Action) => void }) {
  const position = usePosition(on);
  const can = on.status?.can ?? [];
  const playing = isPlaying(on);
  // Near its beginning, it goes to the one before
  const restart = can.includes("seek") && (position > 3000 || !can.includes("previous"));
  return (
    <div className="flex items-center justify-center gap-3">
      <Button
        variant="ghost"
        className="size-12"
        aria-label="Previous"
        disabled={!restart && !can.includes("previous")}
        onClick={() => control(restart ? { kind: "seek", position_ms: 0 } : { kind: "previous" })}
      >
        <SkipBackIcon weight="fill" className="size-6" />
      </Button>
      <PlayPause on={on} control={control} className="size-14 rounded-full" />
      <Button
        variant="ghost"
        className="size-12"
        aria-label="Next"
        disabled={!can.includes("next") || (!playing && !on.status?.current)}
        onClick={() => control({ kind: "next" })}
      >
        <SkipForwardIcon weight="fill" className="size-6" />
      </Button>
    </div>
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

function Volume(props: {
  on: PlayerInfo;
  update: (id: string, body: UpdatePlayer) => Promise<unknown>;
}) {
  const { on, update } = props;
  const { all } = usePlayer();
  const [each, setEach] = useState(false);
  const rooms = [on, ...(all?.filter(({ grouped_to }) => grouped_to === on.id) ?? [])];
  if (rooms.length === 1) return <Room room={on} update={update} label="Volume" />;
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2">
        <SpeakerHighIcon className="m-2 size-5 shrink-0" />
        <Loudness
          label="Volume of the group"
          volume={on.status?.group_volume ?? 0}
          change={(group_volume) => update(on.id, { group_volume })}
        />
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
            <Room room={room} update={update} label={`Volume of ${room.name}`} />
          </div>
        ))}
    </div>
  );
}

function Room(props: {
  room: PlayerInfo;
  update: (id: string, body: UpdatePlayer) => Promise<unknown>;
  label: string;
}) {
  const { room, update, label } = props;
  if (room.volume === null)
    return <p className="ml-11 text-sm text-muted-foreground">Not answering</p>;
  return (
    <div className="flex items-center gap-2">
      <Button
        variant="ghost"
        size="icon"
        aria-label={`Mute ${room.name}`}
        aria-pressed={room.muted}
        onClick={() => void update(room.id, { muted: !room.muted })}
      >
        {room.muted ? <SpeakerXIcon className="size-5" /> : <SpeakerHighIcon className="size-5" />}
      </Button>
      <Loudness
        label={label}
        volume={room.volume}
        change={(volume) => update(room.id, { volume })}
      />
    </div>
  );
}

/** Changes while it's dragged, but sends one value at a time, at least 50 ms apart, and at last the
 * final one. */
function Loudness(props: {
  label: string;
  volume: number;
  change: (volume: number) => Promise<unknown>;
}) {
  const { label, volume, change } = props;
  const { shown, drag, drop, sent } = useHeld(volume, 1); // A group may round it
  const sending = useRef(false);
  const wanted = useRef<number>(undefined);

  async function send(value: number) {
    wanted.current = value;
    if (sending.current) return;
    sending.current = true;
    while (wanted.current !== undefined) {
      // Skips what it's only dragged past
      await new Promise((done) => setTimeout(done, 50));
      const next: number = wanted.current;
      wanted.current = undefined;
      await change(next);
      sent(next);
    }
    sending.current = false;
  }

  return (
    <>
      <Slider
        aria-label={label}
        value={shown}
        onValueChange={(value) => {
          drag(Number(value));
          void send(Number(value));
        }}
        onValueCommitted={(value) => {
          drop(Number(value));
          void send(Number(value));
        }}
      />
      <span className="w-7 shrink-0 text-right text-sm text-muted-foreground tabular-nums">
        {shown}
      </span>
    </>
  );
}

function Queue({ on, jump }: { on: PlayerInfo; jump: (index: number) => void }) {
  const index = on.status?.index;
  const { data: queue = [] } = useQuery({
    ...queryGetPlayerQueue({ path: { player_id: on.id } }),
    refetchInterval: 5000,
  });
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

/** On a phone, above the bar along the bottom. Leads to the player's page. */
export function MiniPlayer() {
  const { allowed, all, chosen } = usePlayer();
  const { control } = useChange();
  const here = useLocation({ select: ({ pathname }) => pathname === "/player" });
  if (here || !allowed || !all || all.length === 0) return null;
  return (
    <div className="flex items-center gap-2 border-b border-background bg-sidebar px-2 py-1 md:hidden">
      <Link
        to="/player"
        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg p-2 text-left text-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        aria-label="Open the player"
      >
        <SpeakerHifiIcon className="size-6 shrink-0" />
        {chosen ? (
          <span className="min-w-0">
            <span className="block truncate font-medium">
              {chosen.status?.current?.title ?? doing(chosen)}
            </span>
            <span className="block truncate text-muted-foreground">{roomsOf(chosen, all)}</span>
          </span>
        ) : (
          <span>Choose a player</span>
        )}
      </Link>
      {chosen?.status?.current && (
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
