/**
 * The person's view of the project (Kit UI protocol 7n, capability `view-state`): `{ v: 1, page,
 * view }`. `page` is the sequence shown (`sequence:<id>`, the name every kit gives the page shown);
 * `view` is Film's own: the open sequence tabs, the active one, the Timeline's nest toggle and how
 * each sequence is shown (its zoom, scroll and track heights, which stand for the camera other kits
 * keep). It is never written into the `.kfilm`: the engine answers it (`viewState`, the same fields
 * its `state.inspect` carries, which the editor reads after every change anyway, so it is taken
 * from there) and puts it back (`restoreView`, no edit). The host keeps it a second after the view
 * stops changing, at once when another sequence is shown, when the page goes away, and after each
 * save through `useKitSession`'s `viewState` option; it gives it back when the document opens
 * (`readViewState`). Without the capability it is kept for this page only.
 */
import { readViewState, writeViewState, type HostConnection, type KitEngine } from '@kition/base/editor'

/** The engine's view state with the shared page: `{ v: 1, page?, view: {...} }`. */
export type FilmViewState = Record<string, unknown>

/** How long the view rests before it is written, ms. */
export const VIEW_STATE_PAUSE_MS = 1000

export type FilmViewStateKeeper = {
  /** The latest view the engine answered (what the next save keeps), or what a reopened document carries. */
  kept: { current: FilmViewState | null }
  /** Puts the kept view (the host's, else this page's) back into a document that just opened. */
  restore: (engine: KitEngine) => Promise<void>
  /** Takes the view from the engine's `state.inspect` answer and keeps a changed one with the host. */
  take: (state: Record<string, unknown>) => void
  /** `useKitSession`'s `viewState` option. */
  option: () => { state: FilmViewState } | undefined
  /** Writes a view still waiting for its pause (the page goes away). */
  flush: () => void
}

const isObject = (value: unknown): value is FilmViewState => typeof value === 'object' && value !== null && !Array.isArray(value)

export function createFilmViewState(host: HostConnection, pause = VIEW_STATE_PAUSE_MS): FilmViewStateKeeper {
  const kept: { current: FilmViewState | null } = { current: null }
  let written: string | null = null
  let timer: ReturnType<typeof setTimeout> | null = null
  const write = () => {
    if (timer) clearTimeout(timer)
    timer = null
    const state = kept.current
    if (!state || JSON.stringify(state) === written) return
    written = JSON.stringify(state)
    void writeViewState(host.files, host.init.document.path, { state })
  }
  const keeper: FilmViewStateKeeper = {
    kept,
    async restore(engine) {
      const stored = (await readViewState(host.files, host.init.document.path))?.state
      const state = isObject(stored) ? stored : kept.current
      if (!state) return
      written = JSON.stringify(state)
      try {
        await engine.invoke<boolean>('restoreView', JSON.stringify(state))
      } catch (error) {
        console.warn('[film] could not restore the view', error)
      }
    },
    take(raw) {
      // The engine's `viewState`: `{ v: 1, view: ProjectView }`, from `state.inspect`'s members of the same names.
      const view: Record<string, unknown> = {
        sequencesAsClips: raw.sequencesAsClips ?? false,
        openSequences: raw.openSequences ?? [],
        sequences: raw.timelineViews ?? {},
      }
      if (typeof raw.activeSequence === 'number') view.activeSequence = raw.activeSequence
      const active = typeof raw.activeSequence === 'number' ? `sequence:${raw.activeSequence}` : null
      const state: FilmViewState = active ? { v: 1, page: active, view } : { v: 1, view }
      if (JSON.stringify(state) === JSON.stringify(kept.current)) return
      const paged = kept.current?.page !== state.page
      kept.current = state
      // Another sequence shown is written at once; zoom and scroll once the view rests.
      if (paged) write()
      else {
        if (timer) clearTimeout(timer)
        timer = setTimeout(write, pause)
      }
    },
    option: () => (kept.current ? { state: kept.current } : undefined),
    flush: write,
  }
  if (typeof window !== 'undefined') window.addEventListener('pagehide', write)
  return keeper
}
