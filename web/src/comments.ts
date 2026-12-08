/**
 * Comment threads (KitCommon CM-C) as the editor shows them: the frame's comments button and panel
 * run the engine's `comment.*` commands; this module makes a new thread's anchor from what the
 * person is looking at, and keeps the threads' places for the pins the Timeline's ruler draws.
 *
 * A Film anchor is on a clip (`{ ids: ['clip:<id>'], page: 'sequence:<id>' }`, the pin at the
 * clip's start, following the clip) or at a time of a sequence (`{ page, point: { x: seconds } }`).
 * The engine stores the replica's ids and answers where each thread shows now (`comment.list`:
 * `sequence`, `clip`, `time` in ticks, or `orphaned`). Comments are not markers.
 *
 * No React or browser here, so it runs under `node --test`.
 */

/** Ticks in a second (kdm.Tick), as `film.ts` has it; kept here so this module needs no other. */
const TICKS_PER_SECOND = 254_016_000_000

/** A thread as `comment.list` answers it (the fields the pins read). */
export type ListedThread = {
  id: string
  resolved: boolean
  anchor: { label?: string }
  sequence?: number
  clip?: number
  /** Where it shows on the sequence, in ticks. */
  time?: number
  orphaned?: boolean
  comments: Array<{ body: string }>
}

/** A pin on the ruler: where a thread shows on the open sequence. */
export type CommentPin = { id: string; seconds: number; clip: number | null; resolved: boolean; label: string }

/** What a new thread's anchor is made from. */
export type AnchorSource = {
  sequence: number | null
  sequenceName: string
  selection: readonly number[]
  clipName: (clip: number) => string | null
  playheadSeconds: number
  /** "Sequence 01 at 00:00:03:12" and "Clip: Interview" in the person's words. */
  timeLabel: (sequence: string, seconds: number) => string
  clipLabel: (name: string) => string
}

/**
 * A new thread's anchor: on the first selected clip, else at the playhead of the open sequence;
 * `null` without an open sequence.
 */
export function anchorFor(source: AnchorSource): { ids?: string[]; page: string; point?: { x: number; y: number }; label: string } | null {
  if (source.sequence == null) return null
  const page = `sequence:${source.sequence}`
  const clip = source.selection[0]
  if (clip != null) return { ids: [`clip:${clip}`], page, label: source.clipLabel(source.clipName(clip) ?? String(clip)) }
  const seconds = Math.max(0, Math.round(source.playheadSeconds * 1000) / 1000)
  return { page, point: { x: seconds, y: 0 }, label: source.timeLabel(source.sequenceName, seconds) }
}

/** The pins of `sequence`: its threads that show on it, oldest first, orphans left out. */
export function pinsOf(threads: readonly ListedThread[], sequence: number | null): CommentPin[] {
  if (sequence == null) return []
  return threads
    .filter((thread) => !thread.orphaned && thread.sequence === sequence && typeof thread.time === 'number')
    .map((thread) => ({
      id: thread.id,
      seconds: (thread.time as number) / TICKS_PER_SECOND,
      clip: thread.clip ?? null,
      resolved: thread.resolved,
      label: thread.anchor.label ?? thread.comments[0]?.body ?? '',
    }))
}

type Listener = () => void

/** The pins shown now and what pressing one does, for the ruler (a store outside React). */
export function createPinStore() {
  let pins: readonly CommentPin[] = []
  let press: (pin: CommentPin) => void = () => undefined
  const listeners = new Set<Listener>()
  return {
    get: () => pins,
    set(next: readonly CommentPin[]) {
      if (next.length === pins.length && next.every((pin, i) => JSON.stringify(pin) === JSON.stringify(pins[i]))) return
      pins = next
      for (const listener of listeners) listener()
    },
    subscribe(listener: Listener) {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    press: (pin: CommentPin) => press(pin),
    onPress(handler: (pin: CommentPin) => void) {
      press = handler
    },
  }
}

/** The editor's one pin store. */
export const commentPins = createPinStore()
