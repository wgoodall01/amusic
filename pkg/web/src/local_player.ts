import {
  tracksToPlayList,
  type Action,
  type ActionKind,
  type ErrorResponse,
  type PlayerEntry,
  type PlayOn,
  type UpdatePlayer,
} from "@/api_client";
import { getToken, onToken } from "@/auth";
import { nowOn, type LivePlayer } from "@/player_stream";
import { useSyncExternalStore } from "react";

// Plays music in this tab, so that the rest of the app can treat it like any other player. The server
// doesn't know about it, and only says which tracks to play. The queue is lost with the tab.

export const HERE = "browser_this";

/** One of two audio elements. While one plays, the other gets the next track ready. */
type Deck = {
  audio: HTMLAudioElement;
  /** Undefined if there's nothing in it. */
  entry?: PlayerEntry;
  /** Whether the server had finished converting it. If not, only what has arrived can be skipped to. */
  whole: boolean;
};

type Here = { player: LivePlayer; queue: PlayerEntry[]; error: ErrorResponse | null };

let decks: [Deck, Deck] | undefined;
let queue: PlayerEntry[] = [];
let index = 0;
/** Whether it should play. It may still have to load. */
let playing = false;
/** Where to begin once there's something in the deck, in ms. */
let from = 0;
let error: ErrorResponse | null = null;
let volume = 100;
let muted = false;
/** Goes up with each new thing to play, so that whatever was waiting for the old one gives up. */
let turn = 0;
/** What the server is converting ahead of time. */
let preparing: PlayerEntry | undefined;
let here: Here | undefined;
const listeners = new Set<() => void>();

/** What this device plays. */
export function useHere(): Here {
  return useSyncExternalStore(subscribe, () => here ?? restore());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

// Where a tab keeps its queue. Change the number whenever what's in PlayerEntry changes, so that older ones are left alone.
const QUEUE = "queue.2";
const QUEUE_AT = "queueAt.2";

/** What a tab had before it was refreshed. Browsers don't let it play on without a tap. */
function restore() {
  try {
    queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? "[]");
    ({ index, from } = JSON.parse(sessionStorage.getItem(QUEUE_AT) ?? '{"index":0,"from":0}'));
  } catch {
    queue = [];
  }
  volume = Number(localStorage.getItem("volume") ?? 100);
  window.addEventListener("pagehide", remember);
  onToken(() => {
    if (!getToken()) clear();
  });
  return (here = look());
}

function remember() {
  sessionStorage.setItem(QUEUE_AT, JSON.stringify({ index, from: position() }));
}

function setQueue(entries: PlayerEntry[]) {
  queue = entries;
  try {
    sessionStorage.setItem(QUEUE, JSON.stringify(queue));
  } catch {
    sessionStorage.removeItem(QUEUE); // There's no room for it
  }
}

function clear() {
  turn++;
  decks?.forEach(empty);
  playing = false;
  [index, from, error] = [0, 0, null];
  setQueue([]);
  tell();
}

/** On an iPhone or iPad, only the buttons on its side change the volume. */
let settable: boolean | undefined;
function canSetVolume() {
  if (settable === undefined) {
    const audio = new Audio();
    audio.volume = 0.5;
    settable = audio.volume === 0.5;
  }
  return settable;
}

/** The deck that plays. The other is the next one. */
const deck = () => decks![0];

/** What's playing, or would be. */
const current = () => queue[index];

const isLoaded = () => !!decks && !!current() && deck().entry === current();

/** In ms. */
function position() {
  if (!isLoaded() || deck().audio.readyState === 0) return from;
  return Math.round(deck().audio.currentTime * 1000);
}

function look(): Here {
  const entry = current();
  const ready = isLoaded() && deck().audio.readyState > 2;
  const can: ActionKind[] = [];
  if (entry) can.push("play", "pause", "seek", "jump");
  if (index > 0) can.push("previous");
  if (index < queue.length - 1) can.push("next");
  const level = canSetVolume() ? volume : null;
  return {
    queue,
    error,
    player: {
      id: HERE,
      protocol_id: "browser",
      name: "This Device",
      icon: "speaker",
      groupable: "never",
      battery: null,
      requires_wake: false,
      heardAt: Date.now(),
      playback_state: {
        kind: "leader",
        volume: level,
        muted,
        group_volume: level,
        now: {
          transport: !entry ? "stopped" : !playing ? "paused" : ready ? "playing" : "loading",
          source: entry ? "queue" : "nothing",
          current: entry ?? null,
          index: entry ? index : null,
          position_ms: entry ? position() : null,
          can,
        },
      },
    },
  };
}

/** Says how it is now, to the app and to the lock screen. */
function tell() {
  const before = nowOn(here?.player)?.current;
  here = look();
  remember();
  tellSystem(before !== nowOn(here.player)?.current);
  listeners.forEach((listener) => listener());
}

function tellSystem(changed: boolean) {
  if (!("mediaSession" in navigator)) return;
  const session = navigator.mediaSession;
  const entry = current();
  if (changed)
    session.metadata = entry
      ? new MediaMetadata({
          title: entry.title ?? "",
          artist: entry.artist ?? "",
          album: entry.album ?? "",
        })
      : null;
  session.playbackState = !entry ? "none" : playing ? "playing" : "paused";
  if (!entry?.duration_ms) return;
  const at = Math.min(position(), entry.duration_ms);
  session.setPositionState({ duration: entry.duration_ms / 1000, position: at / 1000 });
}

function listenToSystem() {
  if (!("mediaSession" in navigator)) return;
  const on = (name: MediaSessionAction, handler: MediaSessionActionHandler) =>
    navigator.mediaSession.setActionHandler(name, handler);
  on("play", () => controlHere({ kind: "play" }));
  on("pause", () => controlHere({ kind: "pause" }));
  on("nexttrack", () => controlHere({ kind: "next" }));
  on("previoustrack", () =>
    controlHere(position() > 3000 ? { kind: "seek", position_ms: 0 } : { kind: "previous" })
  );
  on("seekto", ({ seekTime }) =>
    controlHere({ kind: "seek", position_ms: (seekTime ?? 0) * 1000 })
  );
}

/** Call this right when the user taps. From then on, Safari lets these play whenever they want. */
export function unlock() {
  if (decks) return;
  const make = (): Deck => {
    const audio = new Audio();
    audio.preload = "auto";
    const made: Deck = { audio, whole: false };
    listen(made);
    audio.play().catch(() => {}); // It has nothing to play yet
    audio.pause();
    return made;
  };
  decks = [make(), make()];
  setLoudness();
  listenToSystem();
}

function listen(it: Deck) {
  const { audio } = it;
  const on = (names: string[], handler: () => void) => {
    for (const name of names)
      audio.addEventListener(name, () => {
        // The other one's business is its own, and so is what an empty one says
        if (it === deck() && isLoaded()) handler();
      });
  };
  on(["loadedmetadata"], () => {
    if (from > 0) audio.currentTime = from / 1000;
  });
  on(["playing"], () => void prepare());
  on(["playing", "waiting", "canplay", "seeked", "durationchange"], tell);
  on(["pause"], () => {
    // A phone call, or headphones that were unplugged
    if (!audio.paused || audio.ended) return;
    playing = false;
    tell();
  });
  on(["ended"], () => {
    if (!audio.ended) return;
    if (index < queue.length - 1) return void begin(index + 1);
    playing = false;
    empty(it);
    [index, from] = [0, 0];
    tell();
  });
  on(["error"], () => fail());
  audio.addEventListener("error", () => {
    if (it !== deck()) it.entry = undefined; // Then it's loaded again when it's needed
  });
}

function empty(it: Deck) {
  if (!it.entry) return;
  it.entry = undefined;
  it.audio.pause();
  it.audio.removeAttribute("src");
  it.audio.load();
}

function fill(it: Deck, entry: PlayerEntry, whole: boolean) {
  it.entry = entry;
  it.whole = whole;
  it.audio.src = address(entry, whole);
}

/** The server ignores what's after the `?`. It's so that the browser forgets what it knew about the file
 * while it was still being converted. */
function address({ track }: PlayerEntry, whole: boolean) {
  const path = `/api/v1/media/${track!.library_id}/${track!.id}/transcode.ogg`;
  return whole ? `${path}?whole` : path;
}

/** Waits until the server has converted all of it. */
async function convert(entry: PlayerEntry) {
  const answer = await fetch(address(entry, true), { headers: { Range: "bytes=0-0" } });
  if (!answer.ok) throw await answer.json();
}

/** Goes to one in the queue, and plays it if something was playing. */
async function begin(at: number, position_ms = 0) {
  const mine = ++turn;
  index = at;
  from = position_ms;
  error = null;
  const entry = current();
  if (!entry || !decks) return tell();
  const ready = decks.find((it) => it.entry === entry && it.whole);
  if (ready) {
    const old = deck();
    if (ready !== old) decks.reverse();
    if (ready.audio.readyState > 0) ready.audio.currentTime = from / 1000;
    start();
    if (ready !== old) empty(old);
  } else {
    if (from > 0) {
      // It can't begin in the middle before that has been converted
      empty(deck());
      tell();
      try {
        await convert(entry);
      } catch (problem) {
        if (mine === turn) fail(problem as ErrorResponse);
        return;
      }
      if (mine !== turn) return;
    }
    fill(deck(), entry, from > 0);
    start();
  }
  tell();
}

function start() {
  if (!playing) return;
  const { audio, entry } = deck();
  audio.play().catch((problem: DOMException) => {
    if (problem.name !== "NotAllowedError" || deck().entry !== entry) return;
    playing = false;
    tell();
  });
}

function fail(problem?: ErrorResponse) {
  from = position();
  playing = false;
  empty(deck());
  error = { error: problem?.error ?? "This device couldn't play the track." };
  tell();
}

/** Gets the next track ready, so that there's hardly a gap. */
async function prepare() {
  const next = queue[index + 1];
  if (!next || preparing === next || decks!.some(({ entry }) => entry === next)) return;
  preparing = next;
  try {
    await convert(next);
  } catch {
    return; // It says why when it's the next one's turn
  } finally {
    if (preparing === next) preparing = undefined;
  }
  if (queue[index + 1] === next) fill(decks![1], next, true);
}

function setLoudness() {
  for (const { audio } of decks ?? []) {
    audio.volume = volume / 100;
    audio.muted = muted;
  }
}

/** Plays something here, or adds it to the queue. */
export async function playHere(body: PlayOn) {
  const adds = body.when === "next" || body.when === "last";
  const mine = adds ? turn : ++turn;
  const { data } = await tracksToPlayList({ body, throwOnError: true });
  if (adds) {
    const place = body.when === "next" && queue.length > 0 ? index + 1 : queue.length;
    setQueue(queue.toSpliced(place, 0, ...data.entries));
    if (playing && isLoaded()) void prepare();
    return tell();
  }
  if (mine !== turn) return; // Something else was chosen meanwhile
  setQueue(data.entries);
  playing = true;
  await begin(data.start_at);
}

export function controlHere(action: Action) {
  unlock();
  switch (action.kind) {
    case "play":
      playing = true;
      if (isLoaded()) start();
      else void begin(index, from);
      break;
    case "pause":
    case "stop":
      playing = false;
      decks![0].audio.pause();
      break;
    case "next":
      if (index < queue.length - 1) void begin(index + 1);
      break;
    case "previous":
      if (index > 0) void begin(index - 1);
      break;
    case "jump":
      playing = true;
      void begin(action.index);
      break;
    case "seek":
      seek(action.position_ms);
  }
  settle();
}

function seek(position_ms: number) {
  const { audio, whole } = deck();
  // Without a length, it's still being converted
  if (isLoaded() && (whole || Number.isFinite(audio.duration))) {
    from = position_ms;
    if (audio.readyState > 0) audio.currentTime = position_ms / 1000;
  } else if (playing) void begin(index, position_ms);
  else {
    empty(deck());
    from = position_ms;
  }
}

export function updateHere(update: UpdatePlayer) {
  if (typeof update.volume === "number") volume = update.volume;
  if (typeof update.muted === "boolean") muted = update.muted;
  localStorage.setItem("volume", String(volume));
  setLoudness();
  settle();
}

/** Sliders show what they were dragged to until they hear about it afterwards. */
function settle() {
  tell();
  setTimeout(tell, 60);
}
