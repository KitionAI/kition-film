import { useSyncExternalStore } from 'react'
import type { Previewed, SourceEdit } from './gestures.ts'

/** A bracket on a clip edge: what a press there would trim (upstream `paint_hover_bracket`). */
export type Bracket = { x: number; top: number; height: number; out: boolean; ripple: boolean }

/**
 * What the Timeline draws for a gesture, outside the engine: the clips a drag moves or resizes
 * (ticks), the snap indicator, the marquee, the hover feedback (the razor line, the edge
 * brackets), and a drop's preview. x is from the left of the track content, y from the panel's top.
 */
export type DragView = {
  previews: ReadonlyMap<number, Previewed>
  /** The clips whose media the drag changes (a trim, a roll, a slip): their waveforms are drawn from it. */
  sources: ReadonlyMap<number, SourceEdit>
  /** Where a clip dragged past the last track would land, on the track its drop adds. */
  newTrack: ReadonlyArray<{ clip: number; x: number; width: number; top: number; height: number }>
  snapX: number | null
  marquee: { left: number; top: number; width: number; height: number } | null
  razor: { x: number; top: number; height: number } | null
  brackets: readonly Bracket[]
  drop: { x: number; width: number; top: number; height: number; insert: boolean } | null
  /**
   * An effect from the Effects panel over a clip: the clip it would land on; a transition: the span
   * it would take on the cut (`cutX`) and its alignment there (upstream `effect_drop_preview`).
   */
  effectDrop: { x: number; width: number; top: number; height: number; transition: boolean; cutX: number | null; label: string | null } | null
  /** A transition whose end is being dragged: its span as drawn while the drag lasts (ticks). */
  transition: { id: number; start: number; duration: number } | null
  /**
   * An audio clip's Volume line under the pointer or being dragged: the line drawn thicker, or one
   * keyframe (its index) highlighted; a keyframe dragged along the clip is drawn at `keyTime` (seconds).
   */
  volume: { clip: number; line: boolean; key: number | null; keyTime: number | null } | null
  /** A clip's fade handle under the pointer or being dragged, and the ramp a drag would give it (x and width from the content's left). */
  fade: { clip: number; edge: 'in' | 'out'; ramp: { x: number; width: number; top: number; height: number } | null } | null
  /** The value next to the pointer while dragging (the level, a fade's length); x and y from the content's left and the panel's top. */
  tip: { x: number; y: number; text: string } | null
}

const EMPTY: DragView = { previews: new Map(), sources: new Map(), newTrack: [], snapX: null, marquee: null, razor: null, brackets: [], drop: null, effectDrop: null, transition: null, volume: null, fade: null, tip: null }

/** A value of the view to compare: a map by its entries, which JSON leaves out. */
const shape = (value: unknown) => JSON.stringify(value instanceof Map ? [...value.entries()] : value)

/** The store: a drag redraws the track halves and the overlay that read it, not the whole panel. */
export function createDragView() {
  let view = EMPTY
  const listeners = new Set<() => void>()
  return {
    get: () => view,
    subscribe(listener: () => void) {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    set(patch: Partial<DragView>) {
      const next = { ...view, ...patch }
      if ((Object.keys(patch) as Array<keyof DragView>).every((key) => shape(next[key]) === shape(view[key]))) return
      view = next
      for (const listener of listeners) listener()
    },
    clear() {
      if (view === EMPTY) return
      view = EMPTY
      for (const listener of listeners) listener()
    },
  }
}

export type DragViewStore = ReturnType<typeof createDragView>

export function useDragView<T>(store: DragViewStore, pick: (view: DragView) => T) {
  return useSyncExternalStore(store.subscribe, () => pick(store.get()))
}
