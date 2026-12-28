import { useCallback, useMemo, useSyncExternalStore } from 'react'
import { catalogTabs, type FrameTab, type Phrases } from '@kition/base/editor'
import { FILM_MENUS, menuChecked, withLabelNames, withLiveShortcuts, withWorkspaces, workspaceSlug, type MenuState } from './catalog'
import { isHiddenOnWeb } from './hidden'
import { magnificationCommand } from '../monitors/monitorView'
import { registerWorkspaceIcons } from '../commandIcons'
import type { FilmLabels } from '../session/useFilmSession'
import type { ShortcutRow } from '../session/keys'
import type { TimelineViewStore } from '../timeline/view'

/** Menus kept in a read-only document. */
const VIEW_MENUS = ['View', 'Window', 'Help']

/**
 * Film's menus as the editor frame's tabs, as upstream's `menus.rs` `menu_bar`: upstream's nine
 * menus without the rows a browser hides, every row run through `invoke` (`onInvoke`, with no
 * values; a row whose command needs values opens kit-editor's parameters dialog). Rows show the
 * engine's live bindings, Edit > Label rows the label names, Window > Workspaces every workspace
 * in `workspaces` (the built-in ones and the person's own, `workspaces::menu`), and the workspace
 * in use and the focused monitor's view options are checked. Keep `onInvoke` stable.
 */
export function useFilmMenuTabs({ labels, shortcuts, workspaces, state, timelineView, reserved, onInvoke, phrase }: { labels: FilmLabels | null; shortcuts: readonly ShortcutRow[] | null; workspaces: readonly string[]; state: MenuState; timelineView: TimelineViewStore; reserved: (keys: string) => boolean; onInvoke: (command: string, params?: Record<string, unknown>) => void; phrase: Phrases }): FrameTab[] {
  const catalog = useMemo(() => {
    // A workspace the person saved shows the workspace mark in Window ▸ Workspaces.
    registerWorkspaceIcons(workspaces.map(workspaceSlug))
    return withLiveShortcuts(withLabelNames(withWorkspaces(FILM_MENUS, workspaces), labels), shortcuts, reserved)
  }, [labels, shortcuts, workspaces, reserved])
  const { workspace, views, focused } = state
  // Only Dynamic Audio Waveforms of the Timeline's view: its zoom frames do not build the menus again.
  const dynamicWaveforms = useSyncExternalStore(timelineView.subscribe, () => timelineView.get().dynamicWaveforms)
  const checked = useMemo(() => menuChecked({ workspace, views, focused, dynamicWaveforms }), [workspace, views, focused, dynamicWaveforms])
  // A View ▸ Magnification row runs `view.zoom {zoom}` or `view.zoomToFit`; every other kit row runs its id.
  const runKitRow = useCallback((id: string) => {
    const zoom = magnificationCommand(id)
    if (zoom) onInvoke(zoom.command, zoom.params)
    else onInvoke(id)
  }, [onInvoke])
  return useMemo(() => catalogTabs(catalog, { phrase, hidden: isHiddenOnWeb, onKitCommand: (command) => runKitRow(command.slice('kit:'.length)), onCommand: onInvoke, checked, view: VIEW_MENUS }), [catalog, checked, onInvoke, runKitRow, phrase])
}
