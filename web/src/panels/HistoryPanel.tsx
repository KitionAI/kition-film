import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { oneInFlight, useReadOnly, type Phrases } from '@kition/base/editor'
import { ListBox, type ListRow } from '@kition/tessera/ui'
import type { InvokeOptions } from '../session/invoke'
import { createHistoryStepper, historyRows, type HistoryList } from './history'

/** History selects no row: a click walks to its step. */
const NONE: readonly string[] = []

export type HistoryPanelProps = {
  /** The engine's revision: the list is read again when it moves, and only while the panel is shown. */
  revision: number | null
  query: (id: string, params?: Record<string, unknown>) => Promise<unknown>
  invoke: (id: string, params?: Record<string, unknown>, options?: InvokeOptions) => Promise<unknown>
  phrase: Phrases
}

/**
 * History (upstream `misc.rs` `history`): Open, then the undo steps (the last is current), then
 * the undone steps, faint. A click undoes or redoes to that step, one `edit.undo` or `edit.redo`
 * per step as upstream; the editor refreshes once, after the last (see `createHistoryStepper`). Left and Right undo and redo
 * while it has focus (the engine's History table binds them): the list selects nothing and leaves every key to the editor.
 */
export function HistoryPanel({ revision, query, invoke, phrase }: HistoryPanelProps) {
  const [list, setList] = useState<HistoryList | null>(null)
  const mounted = useRef(true)
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])
  const read = useMemo(
    () =>
      oneInFlight(async () => {
        const answer = (await query('history.list')) as HistoryList | null
        if (mounted.current && answer) setList({ undo: answer.undo ?? [], redo: answer.redo ?? [] })
      }),
    [query],
  )
  useEffect(() => {
    void read()
  }, [read, revision])
  // A click walks to its row from the list as it is then (`createHistoryStepper`): a click while
  // one walks is ignored, the steps refresh nothing, and the editor refreshes once at the end
  // (through a `history.list` run, which refreshes everything), even when a step failed.
  const stepper = useMemo(
    () =>
      createHistoryStepper({
        read: async () => {
          const answer = (await query('history.list')) as HistoryList | null
          return answer ? { undo: answer.undo ?? [], redo: answer.redo ?? [] } : null
        },
        step: (command) => invoke(command, {}, { refresh: 'none' }),
        refresh: () => invoke('history.list', {}),
      }),
    [invoke, query],
  )
  // A viewer's history (UI-K7) is read: a click on a row undoes or redoes nothing.
  const readOnly = useReadOnly()
  const onStep = useCallback(
    (target: number) => {
      if (readOnly) return
      void stepper.goTo(target).then(() => read())
    },
    [stepper, read, readOnly],
  )
  const rows = useMemo(() => (list ? historyRows(list) : []), [list])
  const shown = useMemo<ListRow[]>(
    () =>
      // Keyed by place, so a row keeps its element (and the focus, for Left and Right) when its step is undone.
      rows.map((row, index) => ({
        key: String(index),
        label: phrase(row.label),
        className: 'film-history-row',
        current: row.current ? 'step' : undefined,
        data: { undone: row.undone ? 'true' : undefined },
        uiId: 'control:history.row',
        testId: `film-history-row-${index}`,
      })),
    [rows, phrase],
  )
  return (
    <ListBox
      className="film-history"
      label={phrase('History')}
      keys={false}
      selected={NONE}
      onSelect={(_, { key }) => {
        const row = key != null ? rows[Number(key)] : undefined
        if (row) onStep(row.target)
      }}
      rowHeight={20}
      rows={shown}
      testId="film-history"
    />
  )
}
