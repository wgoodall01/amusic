/**
 * Declarative seed format. A seed file describes people, ensembles, and works
 * (comp trees) together with recordings that map iTunes tracks onto the leaves
 * of those trees. The builder in ./build.ts turns this into rows.
 *
 * This is also a sketch of the record the future import agent should emit:
 * small, declarative, and checkable, with the iTunes track IDs as the only
 * link back to the raw library.
 */

export interface PersonSpec {
  name: string;
  sort?: string;
  tags?: string[];
  aliases?: string[];
  notes?: string;
}

export interface EnsembleSpec {
  name: string;
  sort?: string;
  tags?: string[];
  aliases?: string[];
  /** [person handle, detail] */
  members?: [string, string?][];
  notes?: string;
}

export interface CreditSpec {
  /** handle into `people` or `ensembles` */
  who: string;
  role: string;
  detail?: string;
}

export interface CompSpec {
  title: string;
  tags?: string[];
  credits?: CreditSpec[];
  aliases?: string[];
  notes?: string;
  /** Children, in order. */
  parts?: CompSpec[];
}

/**
 * One iTunes track slot per leaf comp (depth-first, in order):
 *   number             the track that performs this leaf
 *   null               leaf not present in this recording (missing, or excerpted)
 *   { id, covers: n }  one track that performs the next n leaves
 */
export type TrackSlot = number | null | { id: number; covers: number };

export interface RecSpec {
  /** Title path from the work root to the comp this rec performs; [] / omitted = the whole work. */
  of?: string[];
  title?: string;
  tags?: string[];
  credits?: CreditSpec[];
  notes?: string;
  /** Movement-split recording: one slot per leaf under `of`. */
  tracks?: TrackSlot[];
  /** Un-split recording: one or more files covering the whole of `of`, in order. */
  whole?: number[];
}

export interface WorkSpec extends CompSpec {
  recs: RecSpec[];
}

export interface SampleSpec {
  people: Record<string, PersonSpec>;
  ensembles: Record<string, EnsembleSpec>;
  works: WorkSpec[];
}

/** iTunes track IDs `start, start+step, ...` (`count` of them). Track IDs in this export step by 2. */
export function ids(start: number, count: number, step = 2): number[] {
  return Array.from({ length: count }, (_, i) => start + i * step);
}
