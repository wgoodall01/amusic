import { GoTo, MoreMenu } from "@/menu";
import {
  playerPlay as playThere,
  type ErrorResponse,
  type Playable,
  type PlayerInfo,
  type PlayOn,
  type StartAt,
  type When,
} from "@/api_client";
import { mutationPlayerWake, queryPlayerQueueGet } from "@/api_client/@tanstack/react-query.gen";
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
import { Battery, PlayerWell } from "@/player_icon";
import { Button } from "@/components/ui/button";
import { ButtonGroup, ButtonGroupSeparator } from "@/components/ui/button-group";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { HERE, playHere, unlock, useHere } from "@/local_player";
import { useLibrary } from "@/music";
import { Spinner } from "@/components/ui/spinner";
import { leaderOf, nowOn, usePlayerStream, type LivePlayer } from "@/player_stream";
import { usePermission } from "@/settings";
import { PlayIcon, QueueIcon, RowsPlusBottomIcon, ShuffleIcon } from "@phosphor-icons/react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
  createContext,
  type ReactNode,
  use,
  useEffect,
  useEffectEvent,
  useState,
  useSyncExternalStore,
} from "react";

// Which speaker plays the music, how to send it there, and the buttons for that. The panel that
// controls it is in player_panel.tsx.

type Request = Pick<PlayOn, "library_id" | "what" | "start_at" | "when" | "shuffle">;

type Player = {
  /** False if the user may not play music. Then there's nothing about it in the app. */
  allowed: boolean;
  /** Whether we hear what the chosen player does. If not, that's what it did before. */
  connected: boolean;
  /** The same, but about the players that the server knows. */
  online: boolean;
  /** This device, and then every other player, whether it leads a group or not. */
  all: LivePlayer[];
  /** The one that this device controls: always a leader. */
  chosen?: LivePlayer;
  /** Why it doesn’t control the one that was chosen, without a period. */
  missing?: string;
  choose: (id: string) => void;
  /** The chosen player is about to leave these, which it led. Then the one that takes over is chosen. */
  follow: (others: string[]) => void;
  play: (request: Request) => void;
  /** Whether it's beside the page, if there's room. */
  open: boolean;
  setOpen: (open: boolean) => void;
};

const Context = createContext<Player | null>(null);

export function usePlayer() {
  const player = use(Context);
  if (!player) throw new Error("There's no PlayerProvider");
  return player;
}

export const isPlaying = (player?: PlayerInfo) =>
  ["playing", "loading"].includes(nowOn(player)?.transport ?? "");

/** Whether a player is on something live, which has no queue to add to. */
const isLive = (player?: PlayerInfo) =>
  isPlaying(player) && !["queue", "nothing"].includes(nowOn(player)!.source);

/** The names of a leader and whoever is grouped to it. */
export const roomsOf = (leader: PlayerInfo, all: PlayerInfo[]) =>
  [leader, ...all.filter((other) => leaderOf(other) === leader.id)]
    .map(({ name }) => name)
    .join(" + ");

/** What a player is doing, in a few words. */
export function doing(player: PlayerInfo) {
  if (player.requires_wake) return "Asleep";
  const now = nowOn(player);
  if (!now) return "Connecting…";
  const { current, source, transport } = now;
  if (source === "tv") return transport === "playing" ? "Playing the TV" : "On the TV";
  if (!current) return "Nothing playing";
  const title = current.title ?? "something without a name";
  return isPlaying(player) ? `Playing ${title}` : `Paused on ${title}`;
}

/** Whether there's no room for the player beside a page, so that it's a page itself. */
export const small = () => !wide().matches;
const wide = () => window.matchMedia("(min-width: 64rem)");

/** The same, and keeps up when the window changes. */
export const useSmall = () =>
  useSyncExternalStore((changed) => {
    const query = wide();
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  }, small);

/** Around every page, so that the music doesn't depend on where we are. */
export function PlayerProvider({ children }: { children: ReactNode }) {
  const permission = usePermission();
  const allowed = permission?.read ?? false;
  // Without this, music only plays on this device
  const others = permission?.play ?? false;
  const queryClient = useQueryClient();
  const [remembered, setId] = useState(() => localStorage.getItem("player"));
  const id = permission && !others ? HERE : remembered;
  const [name, setName] = useState(() => localStorage.getItem("playerName"));
  const [open, setOpenNow] = useState(() => localStorage.getItem("playerOpen") === "1");
  const stream = usePlayerStream(others);
  const { player: here } = useHere();
  const known = !others || !!stream.all;
  const online = !others || stream.connected;
  const all = [here, ...((others && stream.all) || [])];
  const found = all.find((player) => player.id === id);
  // If it was grouped to another meanwhile, that's the one to control
  const leader = found && leaderOf(found);
  const leads = leader ? all.find((player) => player.id === leader) : found;
  const chosen = leads?.requires_wake ? undefined : leads;

  const [choosing, setChoosing] = useState<Request>();
  // Until we know whether the player from last time is there
  const [waiting, setWaiting] = useState<Request>();
  const [left, setLeft] = useState<{ leader: string; others: string[] }>();
  const [replacing, setReplacing] = useState<{ on: PlayerInfo; why: string; request: Request }>();
  const send = useMutation<void, ErrorResponse, { on: PlayerInfo; body: Request }>({
    mutationFn: async ({ on, body }) => {
      if (on.id === HERE) await playHere(body);
      else await playThere({ path: { player_id: on.id }, body, throwOnError: true });
    },
  });

  function setOpen(open: boolean) {
    localStorage.setItem("playerOpen", open ? "1" : "0");
    setOpenNow(open);
  }

  function choose(id: string) {
    localStorage.setItem("player", id);
    setId(id);
    setLeft(undefined);
    const name = all.find((player) => player.id === id)?.name ?? "";
    localStorage.setItem("playerName", name);
    setName(name);
  }

  function start(on: PlayerInfo, body: Request) {
    if (on.id === HERE) unlock();
    send.mutate({ on, body });
    if (!small()) setOpen(true);
  }

  async function playOn(on: PlayerInfo, request: Request) {
    // What plays here is the user's own, and Safari only lets it begin right after a tap
    if (on.id !== HERE && (request.when ?? "now") === "now") {
      const why = await whyAsk(on);
      if (why) return setReplacing({ on, why, request });
    }
    start(on, request);
  }

  /** What would be lost, if it's somebody else's. */
  async function whyAsk(on: PlayerInfo) {
    if (isLive(on)) return nowOn(on)?.source === "tv" ? "It’s playing the TV." : `${doing(on)}.`;
    const queue = await queryClient
      .fetchQuery(queryPlayerQueueGet({ path: { player_id: on.id } }))
      .catch(() => undefined); // Then playing fails too, and says why
    const others = (queue?.entries ?? []).filter(({ track }) => !track).length;
    return (
      others > 0 && `Its queue has ${others} ${others === 1 ? "track" : "tracks"} from another app.`
    );
  }

  function play(request: Request) {
    if (chosen) void playOn(chosen, request);
    else if (id && !known) setWaiting(request);
    else setChoosing(request);
  }

  const player: Player = {
    allowed,
    // Nothing chosen is nothing to wait for
    connected: online || !id || chosen?.id === HERE,
    online,
    all,
    chosen,
    missing:
      known && id && !chosen && name
        ? `${name} ${leads ? "is asleep" : "isn’t on the network"}`
        : undefined,
    choose,
    follow: (others) => chosen && setLeft({ leader: chosen.id, others }),
    play,
    open,
    setOpen,
  };
  return (
    <Context value={player}>
      {children}
      {left && <Follow heir={heirOf(left, all)} choose={choose} />}
      <Dialog open={!!choosing} onOpenChange={(open) => !open && setChoosing(undefined)}>
        {choosing && (
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Play on</DialogTitle>
              {player.missing && <DialogDescription>{player.missing}.</DialogDescription>}
            </DialogHeader>
            <PlayerList
              pick={(leader) => {
                choose(leader.id);
                setChoosing(undefined);
                void playOn(leader, choosing);
              }}
            />
          </DialogContent>
        )}
      </Dialog>
      {waiting && (
        <Waiting
          name={name}
          over={known}
          goOn={() => {
            setWaiting(undefined);
            play(waiting);
          }}
          stop={() => setWaiting(undefined)}
        />
      )}
      <AlertDialog open={!!replacing} onOpenChange={(open) => !open && setReplacing(undefined)}>
        {replacing && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Interrupt {roomsOf(replacing.on, all)}?</AlertDialogTitle>
              <AlertDialogDescription>
                {replacing.why} Playing this replaces it.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  start(replacing.on, replacing.request);
                  setReplacing(undefined);
                }}
              >
                Play
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
      <AlertDialog open={send.isError} onOpenChange={(open) => !open && send.reset()}>
        {send.isError && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Couldn’t play this</AlertDialogTitle>
              <AlertDialogDescription>
                {send.error.error ?? "The server can't be reached."}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Close</AlertDialogCancel>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
    </Context>
  );
}

/** Who leads the others now, once we know what it's playing. */
function heirOf({ leader, others }: { leader: string; others: string[] }, all: PlayerInfo[]) {
  const other = all.find((player) => others.includes(player.id) && leaderOf(player) !== leader);
  const heir = all.find(({ id }) => other && id === (leaderOf(other) ?? other.id));
  return nowOn(heir) ? heir!.id : undefined;
}

function Follow({ heir, choose }: { heir?: string; choose: (id: string) => void }) {
  const onHeir = useEffectEvent(choose);
  useEffect(() => {
    if (heir) onHeir(heir);
  }, [heir]);
  return null;
}

/** Usually it takes no time, so this only shows if it does. */
function Waiting({
  name,
  over,
  goOn,
  stop,
}: {
  name: string | null;
  over: boolean;
  goOn: () => void;
  stop: () => void;
}) {
  const onOver = useEffectEvent(goOn);
  useEffect(() => {
    if (over) onOver();
  }, [over]);
  const [long, setLong] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLong(true), 1000);
    return () => clearTimeout(timer);
  }, []);
  return (
    <AlertDialog open={long} onOpenChange={(open) => !open && stop()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Connecting…</AlertDialogTitle>
          <AlertDialogDescription>
            This plays on {name || "your player"} as soon as the server answers.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** Whatever can play by itself: this device, and below a line, everything that the server knows. Those that
 * are asleep come last. */
export function PlayerList({ pick }: { pick: (leader: PlayerInfo) => void }) {
  const { all, chosen, online } = usePlayer();
  const permission = usePermission();
  const [here, ...rest] = all.filter((player) => !leaderOf(player));
  const others = [
    ...rest.filter((player) => !player.requires_wake),
    ...rest.filter((player) => player.requires_wake),
  ];
  const row = (leader: PlayerInfo) =>
    leader.requires_wake ? (
      <Sleeper player={leader} />
    ) : (
      <button
        aria-current={leader.id === chosen?.id || undefined}
        disabled={!nowOn(leader) || (leader.id !== HERE && !online)}
        className={ROW}
        onClick={() => pick(leader)}
      >
        <PlayerSummary leader={leader} />
      </button>
    );
  return (
    <div className="-mx-2">
      <ul aria-label="Players" className="space-y-1">
        <li>{row(here!)}</li>
        {others.map((leader) => (
          <li key={leader.id} className="nth-2:mt-2 nth-2:border-t nth-2:pt-2">
            {row(leader)}
          </li>
        ))}
      </ul>
      {permission?.play && others.length === 0 && (
        <div className="mt-2 border-t px-2 pt-4 text-sm text-muted-foreground">
          {online ? (
            <p>
              No other players found.{" "}
              {permission.admin && (
                <Link to="/settings/media_player" className="underline underline-offset-4">
                  Media Players
                </Link>
              )}
            </p>
          ) : (
            <p role="status" className="flex items-center gap-2">
              <Spinner aria-hidden /> Connecting…
            </p>
          )}
        </div>
      )}
    </div>
  );
}

const ROW =
  "w-full rounded-2xl p-2 text-left outline-none hover:bg-foreground/5 focus-visible:bg-foreground/5 active:bg-foreground/5 disabled:opacity-50";

/** Only wakes it. After that it's like any other. */
function Sleeper({ player }: { player: PlayerInfo }) {
  const { online } = usePlayer();
  const wake = useMutation(mutationPlayerWake());
  return (
    <button
      aria-busy={wake.isPending}
      disabled={!online}
      className={ROW}
      onClick={() => !wake.isPending && wake.mutate({ path: { player_id: player.id } })}
    >
      <PlayerSummary leader={player}>
        {wake.isPending ? (
          <span className="flex items-center gap-1.5">
            <Spinner aria-hidden className="size-3.5" /> Waking up…
          </span>
        ) : wake.isError ? (
          "Didn’t wake up"
        ) : undefined}
      </PlayerSummary>
    </button>
  );
}

/** `children` replace what it's doing. */
function PlayerSummary({ leader, children }: { leader: PlayerInfo; children?: ReactNode }) {
  const { all, chosen } = usePlayer();
  return (
    <span className="flex min-w-0 items-center gap-3">
      <PlayerWell of={leader} chosen={leader.id === chosen?.id} />
      <span className="block min-w-0">
        <span className="flex items-center gap-2 font-medium">
          <span className="min-w-0">{roomsOf(leader, all)}</span>
          {!all.some((player) => leaderOf(player) === leader.id) && !leader.requires_wake && (
            <Battery of={leader} />
          )}
        </span>
        <span className="block truncate text-sm font-normal text-muted-foreground">
          {children ?? doing(leader)}
        </span>
      </span>
    </span>
  );
}

/** What a button plays. `from` is where it starts in that, which only matters when it's played now. */
export type ToPlay = { what: Playable; from?: StartAt; shuffle?: boolean };

/** Whether this track, in this library, is what's on now. */
export function useIsOn() {
  const { library_id } = useLibrary();
  const { chosen } = usePlayer();
  const on = nowOn(chosen)?.current?.track;
  return (track_id: string) =>
    on?.library_id === library_id && on.id === track_id
      ? { playing: isPlaying(chosen) }
      : undefined;
}

/** Plays something from this library. Undefined if the user may not. */
export function usePlay() {
  const { library_id } = useLibrary();
  const { allowed, play } = usePlayer();
  if (!allowed) return undefined;
  return ({ what, from, shuffle }: ToPlay, when: When = "now") =>
    play({ library_id, what, when, shuffle, start_at: when === "now" ? from : undefined });
}

/** For the heading of a page: plays all of what it's about. */
export function PlayAll({ what }: ToPlay) {
  const play = usePlay();
  if (!play) return null;
  return (
    <div className="flex shrink-0 items-center gap-1">
      <MoreMenu name="playing this">
        <AddItems what={what} />
        {what.kind === "work" && <GoTo id={what.work_id} rec={what.rec_id ?? undefined} />}
        {what.kind === "rec" && <GoTo id={what.rec_id} />}
      </MoreMenu>
      <ButtonGroup>
        <Button size="lg" onClick={() => play({ what })}>
          <PlayIcon weight="fill" data-icon="inline-start" /> Play
        </Button>
        <ButtonGroupSeparator className="bg-primary-foreground/30" />
        <Button size="icon-lg" aria-label="Shuffle" onClick={() => play({ what, shuffle: true })}>
          <ShuffleIcon weight="bold" />
        </Button>
      </ButtonGroup>
    </div>
  );
}

/** For the heading of a section: plays all that's in it. `name` is the section's. */
export function PlaySection({ what, name }: ToPlay & { name: string }) {
  const play = usePlay();
  if (!play) return null;
  return (
    <ButtonGroup>
      <Button
        variant="secondary"
        size="sm"
        aria-label={`Play ${name}`}
        onClick={() => play({ what })}
      >
        <PlayIcon weight="fill" data-icon="inline-start" /> Play
      </Button>
      <ButtonGroupSeparator />
      <Button
        variant="secondary"
        size="icon-sm"
        aria-label={`Shuffle ${name}`}
        onClick={() => play({ what, shuffle: true })}
      >
        <ShuffleIcon weight="bold" />
      </Button>
    </ButtonGroup>
  );
}

/** For a `MoreMenu`. `add` is what the last two add to the queue, if that's less than `Play` plays. */
export function PlayItems({ add, ...now }: ToPlay & { add?: Playable }) {
  const play = usePlay();
  if (!play) return null;
  return (
    <>
      <DropdownMenuItem onClick={() => play(now)}>
        <PlayIcon /> Play
      </DropdownMenuItem>
      <AddItems what={add ?? now.what} />
    </>
  );
}

export function AddItems({ what }: { what: Playable }) {
  const play = usePlay();
  const { chosen } = usePlayer();
  if (!play) return null;
  const live = isLive(chosen);
  return (
    <>
      <DropdownMenuItem disabled={live} onClick={() => play({ what }, "next")}>
        <QueueIcon /> Play next
      </DropdownMenuItem>
      <DropdownMenuItem disabled={live} onClick={() => play({ what }, "last")}>
        <RowsPlusBottomIcon /> Play last
      </DropdownMenuItem>
    </>
  );
}
