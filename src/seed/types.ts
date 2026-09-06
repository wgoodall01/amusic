/**
 * Declarative seed format. Describes people, groups and works (comp trees)
 * with recordings that map iTunes tracks onto the leaves of those trees.
 *
 * Tokens: a bare token is a tag handle ("symphony"); "key=E minor" is a property.
 * Handles: every person/group key in the seed becomes that thing's handle.
 */

export interface PersonSpec {
  name: string;
  sort?: string;
  tags?: string[];          // tokens
  aliases?: string[];
  description?: string;
}

export interface GroupSpec {
  name: string;
  sort?: string;
  tags?: string[];
  aliases?: string[];
  /** [person handle, label such as "piano" or "bass, 1959–65"] */
  members?: [string, string?][];
  description?: string;
}

/** A credit becomes a link (rec/comp <type> person/group); `role` maps to a link type, `detail` becomes the label. */
export interface CreditSpec {
  who: string;
  role: string;
  detail?: string;
}

export interface CompSpec {
  title: string;
  handle?: string;           // optional; most comps have none
  tags?: string[];
  credits?: CreditSpec[];
  aliases?: string[];
  description?: string;
  parts?: CompSpec[];
}

/**
 * One iTunes track slot per leaf comp (depth-first):
 *   number             the track that performs this leaf
 *   null               leaf not present in this recording
 *   { id, covers: n }  one track that performs the next n leaves
 */
export type TrackSlot = number | null | { id: number; covers: number };

export interface RecSpec {
  of?: string[];
  title?: string;
  handle?: string;
  tags?: string[];
  credits?: CreditSpec[];
  description?: string;
  tracks?: TrackSlot[];
  whole?: number[];
}

export interface WorkSpec extends CompSpec {
  recs: RecSpec[];
}

export interface SampleSpec {
  people: Record<string, PersonSpec>;
  groups: Record<string, GroupSpec>;
  works: WorkSpec[];
}

export function ids(start: number, count: number, step = 2): number[] {
  return Array.from({ length: count }, (_, i) => start + i * step);
}
