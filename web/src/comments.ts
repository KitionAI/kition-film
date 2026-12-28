/**
 * Comment threads (KitCommon CM-C) as the editor shows them: the frame's comments button and panel
 * run the engine's `comment.*` commands; this module makes a new thread's anchor from what the
 * person is looking at, and keeps the threads' places for the pins the Timeline's ruler draws.
 *
 * A Film anchor is on clips (`{ ids: ['clip:<id>', ...], page: 'sequence:<id>' }`, the pin at the
 * earliest clip's start, following the clips) or at a time of a sequence (`{ page, time }`, in
 * ticks). The engine stores the KDM state's ids and answers where each thread shows now
 * (`comment.list`: `sequence`, `clips` and `clip`, `time` in ticks, or `orphaned`). Comments are
 * not markers. Its marks: a pin on the Timeline's ruler, a pin on each of its clips, and a pin on
 * the Program monitor while the playhead is at its place.
 *
 * No React or browser here, so it runs under `node --test`.
 */

/** Ticks in a second (kdm.Tick), as `film.ts` has it; kept here so this module needs no other. */
const TICKS_PER_SECOND = 254_016_000_000

/** A thread as `comment.list` answers it (the fields the pins read). */
export type ListedThread = {
  id: string
  resolved: boolean
  anchor: { label?: string; page?: string; time?: number }
  sequence?: number
  clip?: number
  /** Its clips still on the sequence (the engine's ids), for a thread on clips. */
  clips?: number[]
  /** Where it shows on the sequence, in ticks. */
  time?: number
  orphaned?: boolean
  comments: Array<{ body: string }>
}

/** A pin on the ruler: where a thread shows on the open sequence. */
export type CommentPin = { id: string; seconds: number; clip: number | null; resolved: boolean; label: string }

/** What a new thread's anchor is made from. */
export type AnchorSource = {
  /** A moment the person pointed at (New Comment in the ruler's or the tracks' menu), in seconds: it wins over the selection. */
  at?: number | null
  sequence: number | null
  sequenceName: string
  selection: readonly number[]
  clipName: (clip: number) => string | null
  /** The clip a selected clip comes with: an audio clip's linked video, which the thread goes on in its place. */
  follows?: (clip: number) => number | null
  playheadSeconds: number
  /** "Sequence 01 at 00:00:03:12", "Clip: Interview" and "2 clips: Interview, B-roll" in the person's words. */
  timeLabel: (sequence: string, seconds: number) => string
  clipLabel: (name: string) => string
  clipsLabel: (names: readonly string[]) => string
}

/** The most characters an anchor's label has (the engine's `MAX_LABEL`). */
const MAX_LABEL = 200

/** `label` as the engine takes it: a longer one ends in `…`. */
const short = (label: string) => {
  const characters = [...label]
  return characters.length > MAX_LABEL ? `${characters.slice(0, MAX_LABEL - 1).join('')}…` : label
}

/**
 * A new thread's anchor: on every selected clip (H1: what is selected is what is commented on;
 * an audio clip selected with its linked video goes with that video), else at the playhead of the
 * open sequence; `null` without an open sequence.
 */
export function anchorFor(source: AnchorSource): { ids?: string[]; page: string; time?: number; label: string } | null {
  if (source.sequence == null) return null
  const page = `sequence:${source.sequence}`
  const selected = source.at == null ? source.selection : []
  const clips = selected.filter((clip) => {
    const lead = source.follows?.(clip)
    return lead == null || !selected.includes(lead)
  })
  if (clips.length) {
    const names = clips.map((clip) => source.clipName(clip) ?? String(clip))
    return { ids: clips.map((clip) => `clip:${clip}`), page, label: short(names.length === 1 ? source.clipLabel(names[0]) : source.clipsLabel(names)) }
  }
  const seconds = Math.max(0, Math.round((source.at ?? source.playheadSeconds) * 1000) / 1000)
  return { page, time: Math.round(seconds * TICKS_PER_SECOND), label: short(source.timeLabel(source.sequenceName, seconds)) }
}

/** Display labels for unnamed moments. Keep the original page and ticks so shared pins stay together. */
export function momentAnchors(threads: readonly ListedThread[], label: (sequence: number, seconds: number) => string) {
  const anchors: Record<string, ListedThread['anchor']> = {}
  for (const { id, anchor, sequence, orphaned } of threads) {
    if (orphaned || sequence == null || anchor.time == null || anchor.label?.trim()) continue
    anchors[id] = { ...anchor, label: label(sequence, anchor.time / TICKS_PER_SECOND) }
  }
  return anchors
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

/** The clips of the open sequence's threads: each clip's threads, oldest first, orphans left out. */
export function clipThreadsOf(threads: readonly ListedThread[], sequence: number | null): Map<number, string[]> {
  const out = new Map<number, string[]>()
  if (sequence == null) return out
  for (const thread of threads) {
    if (thread.orphaned || thread.sequence !== sequence) continue
    for (const clip of thread.clips ?? (thread.clip != null ? [thread.clip] : [])) {
      const list = out.get(clip)
      if (list) list.push(thread.id)
      else out.set(clip, [thread.id])
    }
  }
  return out
}

/** How near the playhead a moment's thread shows on the Program monitor, in seconds either side. */
export const MOMENT_NEAR = 0.5

/**
 * Whether the Program monitor shows a thread with the playhead at `seconds`: a thread on clips
 * while the playhead is inside one of them (`spans`, each clip's start and end in seconds), a
 * moment's within MOMENT_NEAR of its time.
 */
export function showsAt(pin: { seconds: number; clips: readonly number[] }, seconds: number, spans: (clip: number) => { start: number; end: number } | null): boolean {
  if (!pin.clips.length) return Math.abs(seconds - pin.seconds) <= MOMENT_NEAR
  return pin.clips.some((clip) => {
    const span = spans(clip)
    return span != null && seconds >= span.start && seconds < span.end
  })
}

/**
 * Where a comment being written is (the anchor of the panel's new-thread field), to mark it while
 * it is written: its clips (the engine's ids), or its time in seconds on the sequence.
 */
export function pendingOf(anchor: { ids?: readonly string[]; time?: number } | null | undefined): { clips: number[]; seconds: number | null } {
  if (!anchor) return { clips: [], seconds: null }
  const clips = (anchor.ids ?? []).map((id) => /^clip:(\d+)$/.exec(id)?.[1]).filter((id): id is string => id != null).map(Number)
  return { clips, seconds: clips.length || typeof anchor.time !== 'number' ? null : anchor.time / TICKS_PER_SECOND }
}

/**
 * A moment the person pointed at for the next New Comment (a menu's time): read once by the
 * anchor, and only for a moment after it was asked for, so a New Comment that never asked for its
 * anchor leaves nothing behind.
 */
export function createMomentRequest(now: () => number = () => Date.now()) {
  let asked: { seconds: number; at: number } | null = null
  return {
    ask(seconds: number) {
      asked = { seconds, at: now() }
    },
    take(): number | null {
      const found = asked && now() - asked.at < 2000 ? asked.seconds : null
      asked = null
      return found
    },
  }
}

/** The editor's one moment request. */
export const commentMoment = createMomentRequest()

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

/** The open sequence's threads by clip (`clipThreadsOf`), for the marks on clips and the Program monitor (a store outside React). */
export function createClipThreadStore() {
  let byClip: ReadonlyMap<number, readonly string[]> = new Map()
  const listeners = new Set<Listener>()
  const same = (a: ReadonlyMap<number, readonly string[]>, b: ReadonlyMap<number, readonly string[]>) =>
    a.size === b.size && [...a].every(([clip, ids]) => JSON.stringify(b.get(clip)) === JSON.stringify(ids))
  return {
    get: () => byClip,
    set(next: ReadonlyMap<number, readonly string[]>) {
      if (same(next, byClip)) return
      byClip = next
      for (const listener of listeners) listener()
    },
    subscribe(listener: Listener) {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
  }
}

/** The editor's one store of threads by clip. */
export const commentClips = createClipThreadStore()

