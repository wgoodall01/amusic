import {
  MicrophoneIcon,
  MusicNoteIcon,
  MusicNotesIcon,
  TagIcon,
  UserIcon,
  VinylRecordIcon,
  WaveformIcon,
  type Icon,
} from "@phosphor-icons/react";

/** What a page is about. */
export type Kind = { icon: Icon; label: string };

/** Each kind of thing has an icon, the same wherever it's shown. A part has one note of
 * the work's several. */
export const kinds = {
  work: { icon: MusicNotesIcon, label: "Work" },
  part: { icon: MusicNoteIcon, label: "Work part" },
  rec: { icon: MicrophoneIcon, label: "Recording" },
  track: { icon: WaveformIcon, label: "Track" },
  release: { icon: VinylRecordIcon, label: "Release" },
  tag: { icon: TagIcon, label: "Tag" },
  user: { icon: UserIcon, label: "User" },
} satisfies Record<string, Kind>;

/** A tag says what kind it is. The icon says that it's a tag. */
export const tagKind = (kind: string | null): Kind =>
  kind ? { ...kinds.tag, label: kind.charAt(0).toUpperCase() + kind.slice(1) } : kinds.tag;
