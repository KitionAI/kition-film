import { useLayoutEffect, useRef, useState } from 'react'
import { TesseraIcons } from '@kition/base/editor'
import { Button, ContextMenu, IconButton, MenuItem, MenuSeparator, type ContextMenuPoint, type Phrases } from '@kition/base/editor'
import { workspaceSlug } from '../menus/catalog'

const PanelsTopLeft = TesseraIcons.PanelsTopLeftIcon
const Search = TesseraIcons.SearchIcon

export type TopBarActionsProps = {
  names: readonly string[]
  current: string
  /** Runs a command through `invoke`. */
  onInvoke: (command: string) => void
  phrase: Phrases
}

/**
 * Film's own buttons in the frame's top bar, before the document actions: the workspace name and
 * its menu, and Search (it shows the Effects panel), from upstream's header (`header.rs`). The
 * editor has no row of its own under the top bar, and its bars show no document name: the host's
 * tab names the file.
 */
export function TopBarActions({ names, current, onInvoke, phrase }: TopBarActionsProps) {
  const [popup, setPopup] = useState<ContextMenuPoint | null>(null)
  const button = useRef<HTMLButtonElement>(null)
  /**
   * Whether the popup was open when its button was pressed: that press closes it (a press outside
   * a menu does), and the click that follows must not open it again. Read in a window listener
   * added before the menu's own, so it sees the popup still open.
   */
  const wasOpen = useRef(false)
  const openNow = useRef(false)
  openNow.current = popup !== null
  useLayoutEffect(() => {
    const onDown = (event: PointerEvent) => {
      if (button.current?.contains(event.target as Node)) wasOpen.current = openNow.current
    }
    window.addEventListener('pointerdown', onDown, true)
    return () => window.removeEventListener('pointerdown', onDown, true)
  }, [])
  return (
    <span className="film-actions" data-testid="film-actions">
      <Button
        ref={button}
        variant="ghost"
        className="film-actions-workspace"
        aria-haspopup="menu"
        aria-expanded={popup !== null}
        title={phrase('Workspaces')}
        data-testid="film-header-workspaces"
        data-kit-ui-id="control:header.workspaces"
        onClick={() => {
          const box = button.current?.getBoundingClientRect()
          setPopup(wasOpen.current || !box ? null : { x: box.left, y: box.bottom + 4 })
          wasOpen.current = false
        }}
      >
        <span>{phrase(current).toUpperCase()}</span>
        <PanelsTopLeft size={16} aria-hidden="true" />
      </Button>
      <IconButton icon={Search} label={phrase('Search')} data-testid="film-header-search" data-kit-ui-id="control:header.search" onClick={() => onInvoke('window.panel.Effects')} />
      <ContextMenu
        at={popup}
        onClose={() => setPopup(null)}
        label={phrase('Workspaces')}
        testId="film-workspaces-popup"
      >
        {names.map((name) => (
          <MenuItem key={name} label={phrase(name)} checked={name === current} uiId={`control:window.workspace.${workspaceSlug(name)}`} testId={`film-workspaces-${workspaceSlug(name)}`} onSelect={() => onInvoke(`window.workspace.${workspaceSlug(name)}`)} />
        ))}
        <MenuSeparator />
        <MenuItem label={phrase('Reset to Saved Layout')} uiId="control:window.workspace.reset" testId="film-workspaces-reset" onSelect={() => onInvoke('window.workspace.reset')} />
      </ContextMenu>
    </span>
  )
}
