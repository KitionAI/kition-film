import { useEffect, useMemo, useRef, useState } from 'react'
import { ContextMenu, MenuItem, TesseraIcons, TextInput, useReadOnly, type ContextMenuPoint, type Phrases } from '@kition/base/editor'
import { TreeView, type ListRow } from '@kition/tessera/ui'
import { focusAfterBlur } from '../workspace/editorFocus'
import { endEffectDrag, startEffectDrag } from '../timeline/effectDrag'
import { effectDefsOf, effectRows, isTransition, presetsOf, type EffectDef, type EffectPayload, type EffectPreset, type EffectRow } from './effectsTree'

const Effect = TesseraIcons.EffectIcon
const Folder = TesseraIcons.FolderIcon
const Search = TesseraIcons.SearchIcon

type Invoke = (id: string, params?: Record<string, unknown>) => Promise<unknown>
type Query = (id: string, params?: Record<string, unknown>) => Promise<unknown>

/** No effect chosen. */
const NONE: readonly string[] = []

/** The folders a person opened (upstream `app.ui.expanded_fx`), and the search, kept while the panel is hidden. */
const opened = new Set<string>()
let searched = ''

export type EffectsPanelProps = {
  /** Whether a document is open (the lists are the engine's). */
  open: boolean
  query: Query
  invoke: Invoke
  phrase: Phrases
}

/**
 * The Effects panel (upstream `panels/effects.rs` `show`): a search box over the folder tree of
 * presets, audio effects and transitions, video effects and transitions, and the legacy ones.
 * Double-click applies an effect to the selected clips (a transition at the edit point nearest the
 * playhead on the targeted tracks, a preset to the selected clips); a drag takes it to a clip or a
 * cut in the Timeline, or to the clip Effect Controls shows. Right-click a transition to make it the
 * default one (Cmd+D).
 */
export function EffectsPanel({ open, query, invoke, phrase }: EffectsPanelProps) {
  // A viewer's panel (UI-K7) lists the effects: none is applied, dragged, or made the default.
  const readOnly = useReadOnly()
  const [defs, setDefs] = useState<EffectDef[]>([])
  const [presets, setPresets] = useState<EffectPreset[]>([])
  const [search, setSearch] = useState(searched)
  const [folds, setFolds] = useState(0)
  const [chosen, setChosen] = useState<string | null>(null)
  const [menu, setMenu] = useState<{ at: ContextMenuPoint; effect: string } | null>(null)
  // The button of the last press in the tree: a right-click selects its row (Tessera's), which must not fold a folder.
  const pressed = useRef(0)
  useEffect(() => {
    if (!open) return undefined
    let live = true
    void Promise.all([query('effect.list'), query('preset.list')]).then(([effects, saved]) => {
      if (!live) return
      setDefs(effectDefsOf(effects))
      setPresets(presetsOf(saved))
    })
    return () => {
      live = false
    }
  }, [open, query])
  const rows = useMemo(() => effectRows(defs, presets, search, opened, phrase), [defs, presets, search, phrase, folds])
  const toggle = (key: string) => {
    if (opened.has(key)) opened.delete(key)
    else opened.add(key)
    setFolds((count) => count + 1)
  }
  const apply = (row: EffectRow) => {
    if (readOnly) return
    if (row.kind === 'effect') void invoke('effect.apply', { effect: row.def.id })
    else if (row.kind === 'preset') void invoke('preset.apply', { preset: row.preset.name })
  }
  const payloadOf = (row: EffectRow): EffectPayload | null => (row.kind === 'effect' ? { effect: row.def.id, kind: row.def.kind } : row.kind === 'preset' ? { preset: row.preset.name } : null)
  const keyOf = (row: EffectRow) => (row.kind === 'folder' ? `folder:${row.key}` : row.kind === 'effect' ? `effect:${row.def.id}` : `preset:${row.preset.name}`)
  const byKey = new Map(rows.map((row) => [keyOf(row), row]))
  const treeRows: ListRow[] = rows.map((row) => {
    if (row.kind === 'folder') {
      return {
        key: keyOf(row),
        text: phrase(row.name),
        depth: row.depth,
        expanded: row.open,
        draggable: false,
        className: 'film-fx-row film-fx-folder',
        lead: <Folder size={13} aria-hidden="true" />,
        label: <span className="film-fx-name">{phrase(row.name)}</span>,
        uiId: 'control:effects.folder',
        testId: `film-effects-folder-${row.key}`,
      }
    }
    const transition = row.kind === 'effect' && isTransition(row.def.kind)
    const name = row.kind === 'effect' ? row.def.name : row.preset.name
    return {
      key: keyOf(row),
      text: phrase(name),
      depth: row.depth,
      className: 'film-fx-row film-fx-item',
      title: row.kind === 'preset' && row.preset.description ? phrase(row.preset.description) : phrase(name),
      lead: (
        <span className="film-fx-icon" data-transition={transition || undefined} data-preset={row.kind === 'preset' || undefined} aria-hidden="true">
          {transition ? null : <Effect size={12} aria-hidden="true" />}
        </span>
      ),
      label: <span className="film-fx-name">{phrase(name)}</span>,
      uiId: row.kind === 'effect' ? 'control:effects.item' : 'control:effects.preset',
      testId: row.kind === 'effect' ? `film-effects-item-${row.def.id}` : `film-effects-preset-${row.preset.name}`,
    }
  })
  return (
    <div className="film-fx" data-testid="film-effects">
      <div className="film-fx-search-row">
        <TextInput
            size="2xs"
            wrapperClassName="film-project-search film-fx-search"
            prefix={<Search size={13} aria-hidden="true" />}
            type="search"
            value={search}
            placeholder={phrase('Search effects')}
            aria-label={phrase('Search effects')}
            data-kit-ui-id="control:effects.search"
            data-testid="film-effects-search"
            onChange={(event) => {
              searched = event.target.value
              setSearch(event.target.value)
            }}
            onKeyDown={(event) => {
              event.stopPropagation()
              if (event.key === 'Escape') focusAfterBlur(event.currentTarget, document)
            }}
          />
      </div>
      {/* Tessera's tree: a click on a folder opens or closes it (its arrow too), a click on an
          effect selects it; the keys stay the editor's. A right-click never folds. */}
      <div className="film-fx-tree-box" onPointerDownCapture={(event) => (pressed.current = event.button)}>
        <TreeView
          className="film-fx-tree"
          label={phrase('Effects')}
          keys={false}
          indent={16}
          rowHeight={20}
          rows={treeRows}
          selected={chosen ? [chosen] : NONE}
          onSelect={(_, { key }) => {
            const row = key != null ? byKey.get(key) : undefined
            if (!row) return
            if (row.kind !== 'folder') setChosen(key)
            else if (pressed.current === 0 && search.trim() === '') toggle(row.key)
          }}
          onToggle={(key) => {
            const row = byKey.get(key)
            if (row?.kind === 'folder' && search.trim() === '') toggle(row.key)
          }}
          onActivate={(key) => {
            const row = byKey.get(key)
            if (row) apply(row)
          }}
          onContextMenu={(key, event) => {
            event.preventDefault()
            const row = byKey.get(key)
            if (!readOnly && row?.kind === 'effect' && isTransition(row.def.kind) && 'clientX' in event) setMenu({ at: { x: event.clientX, y: event.clientY }, effect: row.def.id })
          }}
          draggable={!readOnly}
          onDragStart={(key, event) => {
            const row = byKey.get(key)
            const payload = row ? payloadOf(row) : null
            setChosen(key)
            if (payload) startEffectDrag(event.nativeEvent, payload)
          }}
          onDragEnd={() => endEffectDrag()}
          empty={defs.length > 0 ? phrase('No effects') : undefined}
          testId="film-effects-tree"
        />
      </div>
      {menu ? (
        <ContextMenu at={menu.at} onClose={() => setMenu(null)} label={phrase('Effects')} testId="film-effects-menu">
          <MenuItem
            label={phrase('Set Selected as Default Transition')}
            uiId="control:effects.itemMenu.setDefaultTransition"
            testId="film-effects-menu-default"
            onSelect={() => void invoke('effect.setDefaultTransition', { effect: menu.effect })}
          />
        </ContextMenu>
      ) : null}
    </div>
  )
}
