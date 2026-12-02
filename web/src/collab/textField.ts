/**
 * The Program monitor's text field while it edits a title, for the co-editing marks and presence
 * (`Collaboration.tsx`), and the merge that keeps two people's typing in one title.
 *
 * A title's text is merged text in the document (typing takes no lease): the field sends its whole
 * value, and the engine writes only the characters that differ from the text it holds. While the
 * field has not yet sent what was typed (an input method composing), another person's typing may
 * land in the title: `merge3` puts the field's own change onto that text, so neither is lost.
 */

export type TextField = { element: HTMLTextAreaElement; clip: number; layer: number }

type Listener = () => void
let current: TextField | null = null
const listeners = new Set<Listener>()
/** The document revision after this editor's own last command: a later one came from someone else. */
let localRevision: number | null = null

export const textField = {
  get: () => current,
  set(next: TextField | null) {
    if (current?.element === next?.element && current?.clip === next?.clip && current?.layer === next?.layer) return
    current = next
    for (const listener of listeners) listener()
  },
  /** The field's selection moved, or its text changed. */
  changed() {
    for (const listener of listeners) listener()
  },
  subscribe(listener: Listener) {
    listeners.add(listener)
    return () => void listeners.delete(listener)
  },
}

export const localEdits = {
  ran(revision: number | null | undefined) {
    localRevision = revision ?? null
  },
  /** Whether `revision` is past this editor's own last command (a received change). */
  isRemote: (revision: number | null | undefined) => revision != null && revision !== localRevision,
}

/** The field's id in presence: the title's clip, and the layer as the field. */
export const titleObject = (clip: number) => `clip:${clip}`
export const titleField = (layer: number) => `text:${layer}`

/** A UTF-16 offset in `text` counted in Unicode scalar values, as the document counts text positions. */
export function scalarOffset(text: string, utf16: number): number {
  return [...text.slice(0, utf16)].length
}

/** A scalar offset in `text` as a UTF-16 offset. */
export function utf16Offset(text: string, scalars: number): number {
  return [...text].slice(0, scalars).join('').length
}

/** The one changed span between `a` and `b`: `[start, end in a, end in b]`. */
function splice(a: string, b: string): [number, number, number] {
  let start = 0
  const max = Math.min(a.length, b.length)
  while (start < max && a[start] === b[start]) start++
  let tail = 0
  while (tail < max - start && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++
  return [start, a.length - tail, b.length - tail]
}

/**
 * `mine` and `theirs` both changed `base`: `theirs` with `mine`'s change put in, moved past what
 * `theirs` inserted before it. Where both changed the same characters, both insertions are kept
 * and what either deleted stays deleted.
 */
export function merge3(base: string, mine: string, theirs: string): string {
  if (mine === base) return theirs
  if (theirs === base || theirs === mine) return mine
  const [ms, me, mEnd] = splice(base, mine)
  const [ts, te, tEnd] = splice(base, theirs)
  const inserted = mine.slice(ms, mEnd)
  const shift = tEnd - te
  if (me <= ts) return theirs.slice(0, ms) + inserted + theirs.slice(me)
  if (ms >= te) return theirs.slice(0, ms + shift) + inserted + theirs.slice(me + shift)
  // Overlapping: their insertion first, then mine, over the union of what both deleted.
  const from = Math.min(ms, ts)
  const to = Math.max(me, te)
  return base.slice(0, from) + theirs.slice(ts, tEnd) + inserted + base.slice(to)
}
