/**
 * The clip selection as the Timeline shows it: the engine's, and until the engine has answered, what
 * the clicks and marquees sent to it will leave. A click is drawn at once instead of after a trip to
 * the engine and back. The selection stays the engine's: a select it refuses is taken back, and what
 * it answers replaces what was guessed. Nothing of this is written to the document.
 */

type Clip = { id: number; link: number | null }

/** `with_links`: `clips`, and while Linked Selection is on every clip linked to one of them. */
function withLinks(all: readonly Clip[], clips: readonly number[], linkedSelection: boolean) {
  const out = [...clips]
  if (!linkedSelection) return out
  const links = new Set(all.filter((clip) => clip.link != null && clips.includes(clip.id)).map((clip) => clip.link))
  for (const clip of all) if (clip.link != null && links.has(clip.link) && !out.includes(clip.id)) out.push(clip.id)
  return out
}

/** The selection `timeline.select` with `params` leaves, as the engine works it out. */
export function selectionAfter(all: readonly Clip[], linkedSelection: boolean, selection: readonly number[], params: Record<string, unknown>): number[] {
  const named = Array.isArray(params.clips) ? params.clips.filter((id): id is number => typeof id === 'number') : []
  const clips = params.linked === false ? named : withLinks(all, named, linkedSelection)
  if (params.toggle === true) return clips.reduce<number[]>((now, id) => (now.includes(id) ? now.filter((each) => each !== id) : [...now, id]), [...selection])
  if (params.add === true) return [...selection, ...clips.filter((id) => !selection.includes(id))]
  return clips
}

type Pending = { value: readonly number[]; answered: boolean }

const same = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((id, index) => id === b[index])

export function createClipSelection() {
  let engine: readonly number[] = []
  let pending: Pending[] = []
  let shown: readonly number[] | null = null
  const listeners = new Set<() => void>()
  const publish = () => {
    const next = pending.at(-1)?.value ?? null
    if (next === shown || (next && shown && same(next, shown))) return
    shown = next
    for (const listener of listeners) listener()
  }
  return {
    /** What to show instead of the engine's selection, or null while they are the same. */
    get: () => shown,
    subscribe(listener: () => void) {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    /** A select was sent that will leave `value`. Answers what to call with the selection the engine answers, or null when it refused. */
    sent(value: readonly number[]): (answer: readonly number[] | null) => void {
      const entry: Pending = { value, answered: false }
      pending.push(entry)
      publish()
      return (answer) => {
        const at = pending.indexOf(entry)
        if (at < 0) return
        if (!answer) pending = []
        else {
          entry.value = answer
          entry.answered = true
          // The editor may have read this selection already.
          pending = same(answer, engine) ? pending.slice(at + 1) : pending.slice(at)
        }
        publish()
      }
    },
    /** The editor read the document again: `selection` is the engine's now, and every select it has answered is in it. */
    read(selection: readonly number[]) {
      engine = selection
      pending = pending.filter((entry) => !entry.answered)
      publish()
    },
    /** Another document or sequence: what was sent belongs to the old one. */
    reset() {
      pending = []
      publish()
    },
  }
}

export type ClipSelectionStore = ReturnType<typeof createClipSelection>

/** `film` with `selection` as its clip selection; the clips it does not change stay the same objects, so they are not drawn again. */
export function withSelection<C extends { id: number; selected: boolean }, T extends { clips: C[] }, F extends { selection: number[]; tracks: T[] }>(film: F, selection: readonly number[] | null): F {
  if (!selection || same(selection, film.selection)) return film
  const chosen = new Set(selection)
  const tracks = film.tracks.map((track) => (track.clips.every((clip) => clip.selected === chosen.has(clip.id)) ? track : { ...track, clips: track.clips.map((clip) => (clip.selected === chosen.has(clip.id) ? clip : { ...clip, selected: chosen.has(clip.id) })) }))
  return { ...film, selection: [...selection], tracks }
}
