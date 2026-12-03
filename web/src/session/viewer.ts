// Imports carry `.ts` so `node --test` loads this module as it is.
import { routeOf, toolFromName } from './invoke.ts'
import { VIEWING_TOOLS } from '../tools/catalog.ts'

type Params = Record<string, unknown>

/** The file dialogs a viewer may open: they write a copy or read a file's facts, never the document. */
const VIEWER_FILE_DIALOGS: ReadonlySet<string> = new Set(['file.export', 'file.saveCopy', 'file.mediaPropertiesFile'])

/**
 * Whether a read-only document (a viewer's, Kit UI protocol UI-K7) refuses `id` before anything of
 * it shows: a tool that edits (the Razor, the Pen), Clip ▸ Rename…'s inline field, Begin Text
 * Editing, Import and the proxy pickers, and a dialog of a command the shared editor counts as an
 * edit (`edits`, kit-editor's `editsDocument` on the command `command` names: the dialog route
 * refuses the same ones). The editor's own views (the workspace, the Timeline's and the monitors'
 * views, playback) stay, and an engine command is the engine's to refuse: one that leaves the
 * document as it was (a selection, a copy) runs. A key the viewer refuses does nothing, with no notice.
 */
export function viewerRefuses(id: string, params: Params, focused: string, command: { id: string; mutates?: boolean } | undefined, edits: (command: { id: string; mutates?: boolean }, params: Params) => boolean): boolean {
  if (id.startsWith('tool.')) {
    const tool = toolFromName(id.slice('tool.'.length))
    return tool == null || !VIEWING_TOOLS.has(tool)
  }
  switch (routeOf(id, params, focused)) {
    case 'projectPanel':
      return id === 'clip.rename'
    case 'program':
      return true
    case 'fileDialog':
      return !VIEWER_FILE_DIALOGS.has(id)
    case 'dialog':
      return command != null && edits(command, params)
    default:
      return false
  }
}

/**
 * What a read-only document's press on the Timeline may send (a viewer's): selecting clips, nothing
 * that edits. A viewer's press never becomes a move, a trim or a band or fade drag, and its
 * right-click and double-click open nothing (`useGestures`).
 */
export const viewerCommands = <C extends { id: string }>(commands: readonly C[]): C[] => commands.filter((command) => command.id === 'timeline.select')
