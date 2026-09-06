/**
 * Typed view of an iTunes Library.xml export.
 */
import { readFileSync } from "node:fs";
import { parsePlist, type PlistValue } from "./plist.ts";

export interface Track {
  trackId: number;
  persistentId: string;
  name?: string;
  artist?: string;
  albumArtist?: string;
  composer?: string;
  album?: string;
  genre?: string;
  grouping?: string;
  work?: string;
  movementName?: string;
  movementNumber?: number;
  movementCount?: number;
  comments?: string;
  year?: number;
  releaseDate?: Date;
  totalTimeMs?: number;
  discNumber?: number;
  discCount?: number;
  trackNumber?: number;
  trackCount?: number;
  kind?: string;
  bitRate?: number;
  sampleRate?: number;
  size?: number;
  playCount?: number;
  playDate?: Date;
  skipCount?: number;
  rating?: number;
  ratingComputed?: boolean;
  compilation?: boolean;
  dateAdded?: Date;
  location?: string;
  sortName?: string;
  sortAlbum?: string;
  sortArtist?: string;
  hasVideo?: boolean;
  podcast?: boolean;
  movie?: boolean;
}

export interface Playlist {
  playlistId: number;
  persistentId: string;
  name: string;
  parentPersistentId?: string;
  smart: boolean;
  folder: boolean;
  distinguishedKind?: number;
  trackIds: number[];
}

export interface Library {
  applicationVersion?: string;
  date?: Date;
  tracks: Track[];
  playlists: Playlist[];
}

type Dict = { [key: string]: PlistValue };

const str = (d: Dict, k: string) => (typeof d[k] === "string" ? (d[k] as string) : undefined);
const num = (d: Dict, k: string) => (typeof d[k] === "number" ? (d[k] as number) : undefined);
const bool = (d: Dict, k: string) => (typeof d[k] === "boolean" ? (d[k] as boolean) : undefined);
const date = (d: Dict, k: string) => (d[k] instanceof Date ? (d[k] as Date) : undefined);

export function trackFromDict(d: Dict): Track {
  return {
    trackId: num(d, "Track ID")!,
    persistentId: str(d, "Persistent ID")!,
    name: str(d, "Name"),
    artist: str(d, "Artist"),
    albumArtist: str(d, "Album Artist"),
    composer: str(d, "Composer"),
    album: str(d, "Album"),
    genre: str(d, "Genre"),
    grouping: str(d, "Grouping"),
    work: str(d, "Work"),
    movementName: str(d, "Movement Name"),
    movementNumber: num(d, "Movement Number"),
    movementCount: num(d, "Movement Count"),
    comments: str(d, "Comments"),
    year: num(d, "Year"),
    releaseDate: date(d, "Release Date"),
    totalTimeMs: num(d, "Total Time"),
    discNumber: num(d, "Disc Number"),
    discCount: num(d, "Disc Count"),
    trackNumber: num(d, "Track Number"),
    trackCount: num(d, "Track Count"),
    kind: str(d, "Kind"),
    bitRate: num(d, "Bit Rate"),
    sampleRate: num(d, "Sample Rate"),
    size: num(d, "Size"),
    playCount: num(d, "Play Count"),
    playDate: date(d, "Play Date UTC"),
    skipCount: num(d, "Skip Count"),
    rating: num(d, "Rating"),
    ratingComputed: bool(d, "Rating Computed"),
    compilation: bool(d, "Compilation"),
    dateAdded: date(d, "Date Added"),
    location: str(d, "Location"),
    sortName: str(d, "Sort Name"),
    sortAlbum: str(d, "Sort Album"),
    sortArtist: str(d, "Sort Artist"),
    hasVideo: bool(d, "Has Video"),
    podcast: bool(d, "Podcast"),
    movie: bool(d, "Movie"),
  };
}

export function loadLibrary(path: string): Library {
  const xml = readFileSync(path, "utf8");
  const root = parsePlist(xml) as Dict;
  const tracksDict = (root["Tracks"] ?? {}) as Dict;
  const tracks = Object.values(tracksDict).map((v) => trackFromDict(v as Dict));
  const playlists = ((root["Playlists"] ?? []) as Dict[]).map((p) => ({
    playlistId: num(p, "Playlist ID")!,
    persistentId: str(p, "Playlist Persistent ID")!,
    name: str(p, "Name") ?? "",
    parentPersistentId: str(p, "Parent Persistent ID"),
    smart: p["Smart Info"] !== undefined,
    folder: bool(p, "Folder") ?? false,
    distinguishedKind: num(p, "Distinguished Kind"),
    trackIds: ((p["Playlist Items"] ?? []) as Dict[]).map((i) => num(i, "Track ID")!),
  }));
  return {
    applicationVersion: str(root, "Application Version"),
    date: date(root, "Date"),
    tracks,
    playlists,
  };
}
