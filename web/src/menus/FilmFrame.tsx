import { useMemo } from 'react'
import { EditorFrame, useKitEditor, useUi, type EditorFrameProps } from '@kition/base/editor'
import type { ShortcutItem } from './kitMenus'

/** Global engine keys are already in the frame's commands. Add Film's panel bindings and
 * editor-only commands, with the same visibility as the corresponding menu rows. */
export function FilmFrame({ bindings, ...props }: EditorFrameProps & { bindings: readonly ShortcutItem[] }) {
  const { byId, t, phrase } = useKitEditor()
  const ui = useUi()
  const extraShortcuts = useMemo(() => {
    const rows = new Map<string, { group: string; label: string; keys: string[] }>()
    for (const item of bindings) {
      const command = byId.get(item.command)
      if (command && !item.panel) continue
      const menu = command?.menu ?? [item.category]
      const state = ui.state(`command:${item.command}`, menu)
      const control = ui.state(`control:${item.command}`, menu)
      if (state.hidden || state.denied || control.hidden || control.denied) continue
      const group = item.category ? phrase(item.category) : t('help.otherKeys')
      const label = item.panel ? `${phrase(item.label)} · ${phrase(item.panel)}` : phrase(item.label)
      const key = `${group}\n${label}`
      const row = rows.get(key)
      if (row) row.keys.push(item.keys)
      else rows.set(key, { group, label, keys: [item.keys] })
    }
    return [...rows.values()]
  }, [bindings, byId, ui.config, phrase, t])
  return <EditorFrame {...props} shortcuts={extraShortcuts} />
}
