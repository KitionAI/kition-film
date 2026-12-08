import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type CSSProperties, type DragEvent as ReactDragEvent, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { TesseraIcons } from '@kition/sdk/editor'
import { IconButton, MenuButton, MenuItem, RenameField, TextInput, isMac, oneInFlight, useReadOnly, type ContextMenuPoint, type Phrases } from '@kition/sdk/editor'
import { ColumnHeader, Gallery, Slider, Tabs, TreeView, renameStem, type GalleryCellDrop, type GalleryItem, type ListColumn, type ListHandle, type ListRow } from '@kition/tessera/ui'
import { isSequenceKind, itemKindLabel, type FilmBin, type FilmSearchBin } from '../film'
import type { FilmLabels } from '../session/useFilmSession'
import { endFilmDrag, filmDrag, startFilmDrag } from '../timeline/drop'
import { FONT_POINTS, binWindowFocus, findBin, keptWidths, iconRows, itemCount, listRows, posterTicks, rowsStillShown, shownBin, type ProjectColumn, type ProjectRow, type ProjectRows, type ProjectUi, type ProjectUiState, type ProjectView } from './projectModel'
import { BackgroundMenu, BinMenu, FreeformCanvasMenu, FreeformCardMenu, ItemMenu, NewItemRows, SearchBinMenu, SortIconsRows } from './projectMenus'
import { CardArt, ICONS, OFFLINE, Thumb, labelColor, shortDuration, type ProjectThumbnails } from './projectCards'
import { FreeformView, useFreeformLayout, type FreeformActions, type FreeformPreview } from './FreeformView'
import { cardMenuItems, freeformOptions, layoutCards, previewFreeformCards, visibleCards, type FreeformCard } from './freeform'
import { binPath, openBin, parentBin, type BinOpen, type ProjectRouteDeps } from './projectRoute'
import { previewProjectRows, previewProjectSelection, previewRowKey, previewSearchBins, projectCovers, searchBinMatches, searchBinsShown, thumbStamp, type RowMark, type SearchBinRow } from './projectPreview'
import type { PreviewPictureSource } from '../timeline/media'
import type { PreviewCovers, PreviewDiff } from '../dialogs/preview'
import { previewPictureItems } from '../dialogs/previewViews'
import { PreviewContext, previewCacheKey, useDrawsPreview, usePreviewState } from '../dialogs/usePreview'
import { focusAfterBlur, tabClosePress, tabPressEndsEdit } from '../workspace/editorFocus'
import { NAME_COLUMN, builtinColumn, columnLabel } from './projectColumns'

const ArrowDownWideNarrow = TesseraIcons.ArrowDownWideNarrowIcon
const FileInput = TesseraIcons.FileInputIcon
const FilePlus2 = TesseraIcons.FilePlusCornerIcon
const Film = TesseraIcons.FilmIcon
const Folder = TesseraIcons.FolderIcon
const FolderPlus = TesseraIcons.FolderPlusIcon
const FolderUp = TesseraIcons.FolderUpIcon
const LayoutGrid = TesseraIcons.LayoutGridIcon
const List = TesseraIcons.ListIcon
const Search = TesseraIcons.SearchIcon
const Shapes = TesseraIcons.ShapesIcon
const Trash2 = TesseraIcons.TrashIcon
const WandSparkles = TesseraIcons.WandSparklesIcon

type Invoke = (id: string, params?: Record<string, unknown>) => Promise<unknown>
type Query = (id: string, params?: Record<string, unknown>) => Promise<unknown>

export type { ProjectThumbnails }
type ViewMode = ProjectView['view']['mode']

/** The width of the label chip before the Name column (upstream `LEAD`). */
const LEAD = 26
/** Upstream's bin orange (`project_views.rs` `BIN_COLOR`). */
const BIN_COLOR = '#ed963a'
/** The project file's extension in the breadcrumb (kit.json's format; upstream shows its own project file's). */
const PROJECT_EXTENSION = 'kfilm'

type Data = { view: ProjectView; rows: ProjectRows | null; mode: ViewMode; bin: number | null }

/**
 * `project.items`' params for a view: the List view's whole tree; the Icon view's icon order, which
 * the Freeform view reads too (every item under the bin, for the count; its cards are the bin's own).
 */
const rowParams = (mode: ViewMode, params: { bin?: number }) => (mode === 'list' ? { ...params, recursive: true } : { ...params, order: 'icon' })

/** A row's key: its bin or item. */
const rowKey = (row: ProjectRow) => (row.bin != null ? `b${row.bin}` : `i${row.item}`)

/**
 * The rows read again, each unchanged row keeping the object it had, so a revision that changes
 * one item (a label) draws that row again and no other.
 */
export function shareRows(previous: readonly ProjectRow[] | undefined, next: ProjectRow[]): ProjectRow[] {
  if (!previous?.length) return next
  const old = new Map(previous.map((row) => [rowKey(row), row]))
  return next.map((row) => {
    const before = old.get(rowKey(row))
    return before && JSON.stringify(before) === JSON.stringify(row) ? before : row
  })
}

/**
 * What the panel reads from the engine: the view settings (`project.view.get`) and the rows of
 * the shown bin for the shown view (`project.items`, recursive for the List view, in icon order
 * for the Icon and Freeform views, the Freeform view's cards saying where each sits), one
 * read in flight, again on every revision and every view change. A
 * `viewRefresh` (the view may have changed with no revision) reads the view, and the rows only
 * when the view differs (`rowsStillShown`).
 */
function useProjectData(query: Query, revision: number | null, viewTick: number, viewRefresh: number, bin: number | null, tabMode: ViewMode | null) {
  const [data, setData] = useState<Data | null>(null)
  const want = useRef({ bin, tabMode })
  want.current = { bin, tabMode }
  // Full reads asked for and done (the rows stored): a read is view-only while every one asked is done.
  const fullAsked = useRef(1)
  const fullDone = useRef(0)
  const last = useRef<Data | null>(null)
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
        const asked = fullAsked.current
        const viewOnly = asked === fullDone.current
        const read = (await query('project.view.get')) as ProjectView | null
        if (!read) return
        const { bin: shown, tabMode: own } = want.current
        const mode = own ?? read.view.mode
        if (rowsStillShown({ onlyView: viewOnly, before: last.current, view: read, mode, bin: shown })) return
        const params = shown != null ? { bin: shown } : {}
        const answer = (await query('project.items', rowParams(mode, params))) as ProjectRows | null
        if (!mounted.current) return
        const before = last.current
        const view = before && JSON.stringify(before.view) === JSON.stringify(read) ? before.view : read
        const same = before?.rows && answer && before.mode === mode && JSON.stringify(before.rows.columns) === JSON.stringify(answer.columns)
        const rows = answer ? { ...answer, columns: same ? before.rows!.columns : answer.columns, rows: shareRows(before?.mode === mode ? before.rows?.rows : undefined, answer.rows) } : null
        const next = { view, rows, mode, bin: shown }
        last.current = next
        setData(next)
        // Done only once the rows are stored: a failed or empty read leaves the next one full.
        if (answer) fullDone.current = Math.max(fullDone.current, asked)
      }),
    [query],
  )
  useEffect(() => {
    fullAsked.current += 1
    void read()
  }, [read, revision, viewTick, bin, tabMode])
  const firstRefresh = useRef(true)
  useEffect(() => {
    if (firstRefresh.current) {
      firstRefresh.current = false
      return
    }
    void read()
  }, [read, viewRefresh])
  return data
}

/**
 * The project's search bins with their matches (`project.searchBins`), read once per revision
 * while `on` (the List view of the root is shown), one read in flight; the last list stays while
 * the next loads, the same object while nothing in it changed.
 */
function useSearchBins(query: Query, revision: number | null, on: boolean): readonly FilmSearchBin[] {
  const [bins, setBins] = useState<readonly FilmSearchBin[]>(NO_SEARCH_BINS)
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
        const answer = (await query('project.searchBins')) as FilmSearchBin[] | null
        if (!mounted.current || !Array.isArray(answer)) return
        setBins((shown) => (JSON.stringify(shown) === JSON.stringify(answer) ? shown : answer))
      }),
    [query],
  )
  useEffect(() => {
    if (on) void read()
  }, [read, revision, on])
  return on ? bins : NO_SEARCH_BINS
}

/** What the Project panel draws of a dialog's preview: the preview's view and rows of the bin shown, its selection, and its diff, all of one preview. */
/** `layout`: the Freeform view's cards on the preview's copy (`project.freeform.layout`), laid out for `width`. */
type PreviewData = { key: string; view: ProjectView | null; rows: ProjectRows | null; mode: Data['mode']; bin: number | null; diff: PreviewDiff | null; highlight: readonly number[] | null; searchBins: FilmSearchBin[]; layout: FreeformCard[] | null; width: number }

const parse = (raw: unknown) => {
  if (typeof raw !== 'string') return raw ?? null
  try {
    return JSON.parse(raw)
  } catch {
    return null
  }
}

/**
 * A dialog's preview as the Project panel reads it: under the `project` kind its view
 * (`project.view.get`) and the shown bin's rows (`project.items`) through `previewQuery` on the
 * scratch session once per preview, one read in flight, and in the Freeform view its cards
 * (`project.freeform.layout` for the panel's width); under `selection` its diff (the Project
 * selection is the document's with the diff's changes, `previewProjectSelection`). A read for another preview (or document) is dropped (lesson 6);
 * the last one stays while the next loads.
 */
function useProjectPreview(project: boolean, selection: boolean, bin: number | null, tabMode: ViewMode | null, width: number): PreviewData | null {
  const context = useContext(PreviewContext)
  const state = usePreviewState()
  const key = (project || selection) && context ? previewCacheKey(state) : null
  const [data, setData] = useState<PreviewData | null>(null)
  // The reads one after another: a read queued behind one in flight runs only if it is still wanted.
  const chain = useRef<Promise<void>>(Promise.resolve())
  useEffect(() => {
    if (!key || !context) {
      setData(null)
      return undefined
    }
    let live = true
    const current = () => live && previewCacheKey(context.preview.get()) === key
    const { diff, highlight } = context.preview.get()
    chain.current = chain.current.then(async () => {
      if (!current()) return
      const engine = context.preview.engine()
      if (!engine) return
      const ask = (command: string, params: Record<string, unknown> = {}) => engine.invoke('previewQuery', command, JSON.stringify(params)).then(parse, () => null)
      const view = project ? ((await ask('project.view.get')) as ProjectView | null) : null
      const mode = tabMode ?? view?.view.mode ?? 'icon'
      const params = bin != null ? { bin } : {}
      const rows = project && view ? ((await ask('project.items', rowParams(mode, params))) as ProjectRows | null) : null
      // The Freeform view's cards on the copy, once the panel's width is known.
      const layout = project && view && mode === 'freeform' && width > 0 ? layoutCards(await ask('project.freeform.layout', { ...params, width })) : null
      // A search bin the preview adds (Create Search Bin), with its matches: an added bin that is no search bin answers nothing.
      const searchBins: FilmSearchBin[] = []
      if (project && mode === 'list')
        for (const entry of diff?.bins?.added ?? []) {
          const found = (await ask('project.searchBinItems', { bin: entry.id })) as { bin?: number; name?: string; items?: number[] } | null
          if (found && Array.isArray(found.items)) searchBins.push({ bin: found.bin ?? entry.id, name: found.name ?? '', items: found.items })
        }
      if (!current()) return
      setData({ key, view, rows, mode, bin, diff, highlight: highlight?.items ?? null, searchBins, layout, width })
    }).catch(() => undefined)
    return () => {
      live = false
    }
  }, [key, context, project, selection, bin, tabMode, width])
  const open = state.open && data != null && data.key.split(':')[0] === String(state.document)
  return open ? data : null
}

/** `card` and `canvas`: the Freeform view's card menu (with the items it acts on, named as it opens) and canvas menu. */
type Menu = { kind: 'card'; at: ContextMenuPoint; row: ProjectRow; card: FreeformCard; items: readonly number[] } | { kind: 'canvas'; at: ContextMenuPoint } | { kind: 'item'; at: ContextMenuPoint; row: ProjectRow } | { kind: 'bin'; at: ContextMenuPoint; bin: number } | { kind: 'searchBin'; at: ContextMenuPoint; bin: number } | { kind: 'background'; at: ContextMenuPoint }

/** The rename in progress on one row, or null. */
type Renaming = { text: string } | null

/**
 * What a row or card does, the same object for the panel's life: it reads the panel's latest
 * selection, rows, and state when it acts, so the rows (memoized) do not draw again for it.
 */
type Actions = {
  clickItem: (event: ReactMouseEvent, item: number) => void
  nameClick: (event: ReactMouseEvent, row: ProjectRow) => void
  openItem: (row: ProjectRow) => void
  clickBin: (event: ReactMouseEvent, bin: number, toggleIfSelected: boolean) => void
  openBin: (event: ReactMouseEvent, bin: number) => void
  toggleBin: (bin: number) => void
  dragItem: (event: ReactDragEvent, item: number) => void
  /** Whether a bin takes what is dragged over it (an item, files from the computer); sets the copy cursor. */
  binTakes: (event: ReactDragEvent) => boolean
  binDrop: (event: ReactDragEvent, bin: number) => void
  menu: (event: ReactMouseEvent, menu: { row: ProjectRow } | { bin: number } | { searchBin: number }) => void
  renameText: (text: string) => void
  renameDone: (commit: boolean) => void
  sort: (column: string) => void
  /** Answers whether the engine took the width. */
  resize: (column: string, width: number) => Promise<boolean>
}

/** Whether a drag carries files from the computer (the browser's `Files` type). */
const hasFiles = (data: DataTransfer | null) => data != null && Array.from(data.types).includes('Files')

export type ProjectPanelProps = {
  root: FilmBin | null
  projectName: string
  selection: readonly number[]
  labels: FilmLabels | null
  revision: number | null
  ui: ProjectUi
  /** Moves when the view may have changed with no revision (`useFilmSession`'s `projectView`). */
  viewRefresh: number
  thumbnails: ProjectThumbnails
  /** The open preview's pictures (`TimelineMedia.previewThumbnails`), for the items only it has or whose picture it changes. */
  previewPictures: (key: string, source: PreviewPictureSource) => ProjectThumbnails
  deps: ProjectRouteDeps
  invoke: Invoke
  query: Query
  phrase: Phrases
  notAvailable: string
  status: (text: string) => void
  /** The status bar for engine and error text (`App`'s `errorStatus`); `status` when absent. */
  errorStatus?: (text: string) => void
  /**
   * Imports files dropped from the computer into a bin (`App`'s `dropFiles`); absent where the
   * panel takes no such drop.
   */
  dropFiles?: (files: readonly File[], bin: number | null) => Promise<number[]>
  /** What the panel says while files from the computer are dragged over it. */
  dropHint?: string
  /**
   * The floating bin window this instance draws (upstream `floating`'s body, `Inst::Tab`), with
   * `ui` its instance; absent for the panel itself. A window draws no tab strip.
   */
  window?: string
}

/**
 * The Project panel (upstream `panels/project.rs` and `project_views.rs`): bin tabs, the
 * breadcrumb with Up One Level, the search and item count, the Preview Area, the List or Icon
 * view, and the footer. View settings, sorting, columns, and the selection are the engine's;
 * the search, the open bins, the bin shown, and the rename are the panel's (`ProjectUi`).
 */
export const ProjectPanel = memo(function ProjectPanel({ root, projectName, selection, labels, revision, ui, viewRefresh, thumbnails, previewPictures, deps, invoke, query, phrase, notAvailable, status, errorStatus = status, dropFiles: droppedFiles, dropHint, window: floating }: ProjectPanelProps) {
  // A viewer's panel (UI-K7): it browses, selects and opens items; it imports, renames, moves,
  // creates and clears nothing, opens no menu, and takes no drop. Its views (List, Icon, Freeform,
  // the icon size and sort) are kept in the project, which a viewer cannot change: not offered.
  const readOnly = useReadOnly()
  const dropFiles = readOnly ? undefined : droppedFiles
  const state = useSyncExternalStore(ui.subscribe, ui.get)
  const rootId = root?.id ?? null
  const tab = state.activeTab != null ? (state.tabs[state.activeTab] ?? null) : null
  const { bin, top } = shownBin(state, root)
  const data = useProjectData(query, revision, state.viewTick, viewRefresh, bin, tab?.mode ?? null)
  // A dialog's preview: the panel draws its project and selection kinds while shown.
  const previewState = usePreviewState()
  const previewContext = useContext(PreviewContext)
  const previewKinds = previewState.open ? previewState.kinds : NO_KINDS
  const previewData = useProjectPreview(previewKinds.includes('project'), previewKinds.includes('selection'), bin, tab?.mode ?? null, state.freeformWidth)
  const view = previewData?.view ?? data?.view ?? null
  const mode = tab?.mode ?? view?.view.mode ?? 'icon'
  const iconSizeShown = tab?.iconSize ?? view?.view.iconSize ?? 110
  const [dragSize, setDragSize] = useState<number | null>(null)
  const iconSize = dragSize ?? iconSizeShown
  const font = FONT_POINTS[view?.view.fontSize ?? 'medium']
  const documentRows = useMemo(() => (data && data.mode === mode && data.bin === bin ? (data.rows?.rows ?? []) : []), [data, mode, bin])
  // The preview's rows: each unchanged one the document's own object, so only the rows it changes draw again.
  const merged = useMemo(() => {
    if (!previewData?.rows || previewData.mode !== mode || previewData.bin !== bin) return null
    const comparable = data != null && data.mode === mode && data.bin === bin
    return comparable ? previewProjectRows(documentRows, previewData.rows.rows, previewData.diff) : { rows: previewData.rows.rows, marks: NO_MARKS }
  }, [previewData, data, documentRows, mode, bin])
  const rows = merged?.rows ?? documentRows
  const columns = (merged ? previewData?.rows?.columns : null) ?? data?.rows?.columns ?? view?.view.columns ?? []
  // The columns a preview shows that the document does not (Metadata Display), outlined in the header.
  const documentColumns = data?.rows?.columns
  const addedColumns = useMemo(() => (merged && previewData?.rows && documentColumns ? new Set(previewData.rows.columns.filter((column) => !documentColumns.some((each) => each.name === column.name)).map((column) => column.name)) : NO_NAMES), [merged, previewData, documentColumns])
  // Named by the open preview, as the Timeline names it: one cache, dropped when the preview closes.
  const pictureKey = previewData ? previewCacheKey(previewState) : null
  const previewView = useMemo<PreviewRows>(() => {
    const key = pictureKey
    const pictures = key && previewContext ? previewPictures(key, { engine: previewContext.preview.engine, current: () => previewCacheKey(previewContext.preview.get()) }) : undefined
    const chosen = previewData && previewKinds.includes('selection') ? previewProjectSelection(selection, previewData.diff, previewData.highlight) : null
    const stamps = merged ? new Map(documentRows.flatMap((row) => (row.item != null ? [[row.item, row.stamp] as const] : []))) : NO_STAMPS
    return { marks: merged?.marks ?? NO_MARKS, selection: chosen, pictures, pictureItems: previewPictureItems(previewData?.diff ?? null), stamps }
  }, [previewData, merged, documentRows, previewContext, previewPictures, pictureKey, previewKinds, selection])
  // The Freeform view: the bin's cards where the engine puts them, read per document,
  // bin, revision, width, and options; an open preview's where its copy puts them, with the cards
  // it removes at their places. The search shows the cards of the items whose name holds it.
  const freeformShown = mode === 'freeform'
  const documentOptions = useMemo(() => (data ? freeformOptions(data.view) : null), [data?.view])
  const shownOptions = useMemo(() => freeformOptions(view), [view])
  const documentLayout = useFreeformLayout(query, { on: freeformShown, document: rootId, bin, revision, width: state.freeformWidth, options: documentOptions })
  const freeformCards = useMemo(() => {
    if (!freeformShown) return NO_CARDS
    const own = documentLayout ?? NO_CARDS
    return previewData?.layout && previewData.mode === 'freeform' && previewData.bin === bin ? previewFreeformCards(own, previewData.layout) : own
  }, [freeformShown, documentLayout, previewData, bin])
  const rowsByItem = useMemo(() => new Map(rows.flatMap((row) => (row.item != null ? [[row.item, row] as const] : []))), [rows])
  const shownCards = useMemo(() => (freeformShown ? visibleCards(freeformCards, rowsByItem, state.search) : NO_CARDS), [freeformShown, freeformCards, rowsByItem, state.search])
  const freeformPreview = useMemo<FreeformPreview>(() => ({ marks: previewView.marks, selection: previewView.selection, picture: (row) => ({ thumbnails: pictureSource(previewView, row, thumbnails), stamp: pictureStamp(previewView, row) }) }), [previewView, thumbnails])
  const colorOf = useCallback((row: ProjectRow) => labelColor(labels, row.label), [labels])
  const [menu, setMenu] = useState<Menu | null>(null)
  const selected = useMemo(() => new Set(selection), [selection])
  const parentForNew = bin != null && bin !== rootId ? bin : null
  // Files from the computer are dragged over the panel: it is outlined and says it imports them.
  const [filesOver, setFilesOver] = useState(false)

  // The latest of what the actions read.
  const now = useRef({ selection, selected, rows, root, state })
  now.current = { selection, selected, rows, root, state }
  const slow = useRef<number | null>(null)
  useEffect(() => () => {
    if (slow.current != null) window.clearTimeout(slow.current)
  }, [])

  const open = useCallback(
    (target: number, how: BinOpen | null, mods: { command?: boolean; alt?: boolean } = {}) => {
      // In place in this instance (the panel, or this window); a new tab or window is the panel's.
      void openBin({ ...deps, ui }, target, how, mods).catch((error: unknown) => errorStatus(error instanceof Error ? error.message : String(error)))
    },
    [deps, errorStatus, ui],
  )

  const actions = useMemo<Actions>(() => {
    const payloadOf = (event: ReactDragEvent) => {
      const payload = filmDrag(event.dataTransfer)
      return payload && payload.sourceIn === undefined ? payload : null
    }
    // Files dragged from the computer onto a bin go into that bin.
    const carriesFiles = (event: ReactDragEvent) => dropFiles != null && hasFiles(event.dataTransfer)
    return {
      /** A click on an item (upstream `item_interactions`): Cmd (Ctrl) or Shift toggles it in the selection. */
      clickItem(event, item) {
        const { selection: chosen, selected: has, state: shown } = now.current
        const toggle = (isMac() ? event.metaKey : event.ctrlKey) || event.shiftKey
        const next = toggle ? (has.has(item) ? chosen.filter((each) => each !== item) : [...chosen, item]) : [item]
        if (shown.selectedBin != null) ui.set({ selectedBin: null })
        void invoke('project.select', { items: next })
      },
      /** A second click on the only selected item's name, after the double-click time, renames it (upstream `slow_click_rename`). */
      nameClick(event, row) {
        if (slow.current != null) window.clearTimeout(slow.current)
        slow.current = null
        const chosen = now.current.selection
        if (readOnly || row.item == null || event.detail > 1 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
        if (!(chosen.length === 1 && chosen[0] === row.item)) return
        const item = row.item
        slow.current = window.setTimeout(() => {
          slow.current = null
          ui.set({ rename: { item, bin: null, text: row.name } })
        }, 500)
      },
      /**
       * A double-click opens a sequence in the Timeline and anything else in the Source monitor; on
       * a Color Matte it selects it and opens its colour picker (upstream `item_interactions`).
       */
      openItem(row) {
        if (row.item == null) return
        if (row.matte && !readOnly) {
          const item = row.item
          void invoke('project.select', { items: [item] }).then(() => invoke('project.matteColor', {}))
          return
        }
        void invoke(isSequenceKind(row.kind) ? 'sequence.open' : 'source.open', { item: row.item })
      },
      /** A click on a bin selects it; in the List view a click on the selected bin folds or opens it. */
      clickBin(event, target, toggleIfSelected) {
        if (event.detail > 1) return
        if (toggleIfSelected && now.current.state.selectedBin === target) ui.toggleBin(target)
        ui.set({ selectedBin: target })
        void invoke('project.select', { items: [] })
      },
      openBin(event, target) {
        open(target, null, { command: isMac() ? event.metaKey : event.ctrlKey, alt: event.altKey })
      },
      toggleBin: (target) => ui.toggleBin(target),
      /** Dragging an item: onto the Timeline (its drop target), or onto a bin (upstream `accept_bin_drop`). */
      dragItem(event, item) {
        if (readOnly) {
          event.preventDefault()
          return
        }
        startFilmDrag(event.nativeEvent, { item })
      },
      binTakes(event) {
        if (readOnly) return false
        if (!payloadOf(event) && !carriesFiles(event)) return false
        event.dataTransfer.dropEffect = 'copy'
        return true
      },
      binDrop(event, target) {
        if (readOnly) return
        const payload = payloadOf(event)
        if (!payload && carriesFiles(event)) {
          event.preventDefault()
          event.stopPropagation()
          setFilesOver(false)
          void dropFiles?.([...event.dataTransfer.files], target)
          return
        }
        if (!payload) return
        event.preventDefault()
        endFilmDrag()
        const { selection: chosen, selected: has } = now.current
        void invoke('project.moveToBin', { items: has.has(payload.item) ? [...chosen] : [payload.item], bin: target })
      },
      menu(event, which) {
        event.preventDefault()
        if (readOnly) return
        const at = { x: event.clientX, y: event.clientY }
        setMenu('row' in which ? { kind: 'item', at, row: which.row } : 'searchBin' in which ? { kind: 'searchBin', at, bin: which.searchBin } : { kind: 'bin', at, bin: which.bin })
      },
      renameText(text) {
        const rename = ui.get().rename
        if (rename) ui.set({ rename: { ...rename, text } })
      },
      renameDone(commit) {
        const rename = ui.get().rename
        ui.set({ rename: null })
        if (!commit || !rename) return
        const name = rename.text.trim()
        if (!name) return
        if (rename.item != null) {
          if (now.current.rows.find((row) => row.item === rename.item)?.name !== name) void invoke('clip.rename', { item: rename.item, name })
        } else if (rename.bin != null && findBin(now.current.root, rename.bin)?.name !== name) void invoke('project.renameBin', { bin: rename.bin, name })
      },
      sort: (column) => void invoke('project.sort', { column }),
      resize: async (column, width) => {
        const answer = await invoke('project.columns.resize', { column, width })
        return answer != null
      },
    }
  }, [dropFiles, invoke, notAvailable, open, readOnly, status, ui])

  // The Freeform view's actions: a card's own menu acts on the items named as it opens (the card,
  // or the selection holding it), never a selection that lands later.
  const emptyNow = useRef<{ onClick: () => void; onDoubleClick: () => void } | null>(null)
  const freeformActions = useMemo<FreeformActions>(
    () => ({
      clickItem: actions.clickItem,
      openItem: actions.openItem,
      renameText: actions.renameText,
      renameDone: actions.renameDone,
      cardMenu(event, row, card) {
        if (readOnly) return
        setMenu({ kind: 'card', at: { x: event.clientX, y: event.clientY }, row, card, items: cardMenuItems(now.current.selection, card.item) })
      },
      canvasMenu(event) {
        if (readOnly) return
        setMenu({ kind: 'canvas', at: { x: event.clientX, y: event.clientY } })
      },
      emptyClick: () => emptyNow.current?.onClick(),
      emptyDoubleClick: () => emptyNow.current?.onDoubleClick(),
      move: (params) => void (readOnly || invoke('project.freeform.move', params)),
    }),
    [actions, invoke, readOnly],
  )

  // A rename whose item or bin has left the rows (deleted, moved away) is dropped.
  useEffect(() => {
    const rename = state.rename
    if (!rename || !data) return
    const there = rows.some((row) => (rename.item != null ? row.item === rename.item : row.bin === rename.bin))
    if (!there) ui.set({ rename: null })
  }, [data, rows, state.rename, ui])

  const total = itemCount(previewView.marks.size ? rows.filter((row) => previewView.marks.get(previewRowKey(row))?.mark !== 'removed') : rows)
  const count =
    selection.length > 0
      ? (total === 1 ? phrase('{sel} of 1 item selected') : phrase('{sel} of {total} items selected').replace('{total}', String(total))).replace('{sel}', String(selection.length))
      : (total === 1 ? phrase('1 item') : phrase('{total} items').replace('{total}', String(total)))
  const crumb = [`${projectName}.${PROJECT_EXTENSION}`, ...binPath(root, bin)].join(' / ')
  const canUp = bin !== top

  // Upstream's footer `set_mode`: the Freeform view has no command of its own (a bin tab's view is its own).
  const setMode = (next: ViewMode) => {
    if (next !== 'freeform') return void invoke(next === 'list' ? 'projectPanel.viewList' : 'projectPanel.viewIcon', {})
    if (tab) ui.setTab({ mode: 'freeform' })
    else void invoke('project.view.set', { view: 'freeform' })
  }
  const commitSize = (size: number) => {
    setDragSize(null)
    if (size === iconSizeShown) return
    if (tab) ui.setTab({ iconSize: size })
    else void invoke('project.view.set', { iconSize: size })
  }
  const preview = view?.previewArea ? (rows.find((row) => row.item != null && row.item === selection[0]) ?? null) : null

  const empty = useMemo(
    () => ({
      onClick: () => {
        if (ui.get().selectedBin != null) ui.set({ selectedBin: null })
        void invoke('project.select', { items: [] })
      },
      // Upstream's double-click on empty space imports; here several files at once (`multiple`).
      onDoubleClick: () => void (readOnly || invoke('file.import', { multiple: true, ...(bin != null ? { bin } : {}) })),
      onContextMenu: (event: ReactMouseEvent) => {
        event.preventDefault()
        if (readOnly) return
        setMenu({ kind: 'background', at: { x: event.clientX, y: event.clientY } })
      },
    }),
    [bin, invoke, readOnly, ui],
  )
  emptyNow.current = empty
  const shownList = useMemo(() => listRows(rows, state.expanded, state.search), [rows, state.expanded, state.search])
  // The search bins (upstream `search_bin_rows`): in the List view of the project's root, after
  // its rows, read once per revision while shown (`project.searchBins`).
  const listsSearchBins = searchBinsShown({ mode, tab: tab != null, bin, root: rootId })
  const searchBins = useSearchBins(query, revision, listsSearchBins)
  const previewSearch = previewData?.searchBins ?? null
  const shownSearchBins = useMemo(() => (listsSearchBins ? previewSearchBins(searchBins, previewSearch) : NO_SEARCH_BINS), [listsSearchBins, searchBins, previewSearch])
  const shownIcons = useMemo(() => iconRows(rows, state.search), [rows, state.search])
  // What it draws of a preview: the rows on show (the bin shown, its open bins, the search; the
  // Freeform view's cards); the strip lists the rest.
  const drawnKeys = useMemo(
    () => new Set([...(mode === 'list' ? shownList.map(previewRowKey) : mode === 'icon' ? shownIcons.map(previewRowKey) : shownCards.map((card) => `i${card.item}`)), ...shownSearchBins.map((each) => `b${each.bin}`)]),
    [mode, shownList, shownIcons, shownCards, shownSearchBins],
  )
  // A bin whose only change is its items is drawn once the rows it gains and loses are (projectCovers).
  const previewDiff = previewData?.diff ?? null
  const coversProject = useMemo<PreviewCovers>(() => projectCovers(drawnKeys, previewDiff), [drawnKeys, previewDiff])
  const coverKey = useMemo(() => ({ drawnKeys, previewDiff }), [drawnKeys, previewDiff])
  const panelRoot = useRef<HTMLDivElement>(null)
  useDrawsPreview('project', true, coversProject, coverKey, panelRoot)
  useDrawsPreview('selection:project', true, coversProject, coverKey, panelRoot)
  // The List view on screen draws a view preference's preview (Metadata Display's columns), and the
  // Freeform view Freeform View Options' (its cards laid out with them).
  useDrawsPreview('project:view', mode === 'list', undefined, undefined, panelRoot)
  useDrawsPreview('project:freeform', freeformShown, undefined, undefined, panelRoot)
  const shared = { state, selected, labels, revision, thumbnails, phrase, actions, empty, preview: previewView }
  // Files from the computer dropped on the List view's rows (but a bin's) go into the bin shown, as on the panel.
  const filesHere = useCallback(
    (files: File[]) => {
      setFilesOver(false)
      if (dropFiles) void dropFiles(files, bin)
    },
    [dropFiles, bin],
  )

  const body = !data ? null : mode === 'freeform' ? (
    <FreeformView
      cards={shownCards}
      rows={rowsByItem}
      options={shownOptions}
      font={font}
      hoverScrub={view?.hoverScrub ?? true}
      touchScrub={view?.thumbnailControlsAllDevices === true}
      selection={selection}
      selected={selected}
      state={state}
      colors={colorOf}
      revision={revision}
      preview={freeformPreview}
      ui={ui}
      actions={freeformActions}
      phrase={phrase}
    />
  ) : mode === 'list' ? (
    <ListView rows={shownList} searchBins={shownSearchBins} allRows={rows} columns={columns} available={view?.available ?? NO_COLUMNS} addedColumns={addedColumns} previewing={merged != null} invoke={invoke} onFilesHere={filesHere} sort={view?.view.sort ?? { column: NAME_COLUMN, descending: false }} font={font} thumbs={view?.thumbnails === true} {...shared} />
  ) : (
    <IconView rows={shownIcons} size={iconSize} font={font} hoverScrub={view?.hoverScrub ?? true} touchScrub={view?.thumbnailControlsAllDevices === true} ui={ui} {...shared} />
  )

  return (
    <div
      ref={panelRoot}
      className="film-project"
      style={{ '--film-project-font': `${font}px` } as CSSProperties}
      data-testid={floating != null ? `film-project-window-${floating}` : 'film-project'}
      data-view={mode}
      data-files-over={filesOver || undefined}
      // Seen before the List view's rows, which keep their drags to themselves.
      onDragOverCapture={(event) => {
        if (dropFiles && hasFiles(event.dataTransfer) && !filesOver) setFilesOver(true)
      }}
      onDragOver={(event) => {
        if (!dropFiles || !hasFiles(event.dataTransfer)) return
        event.preventDefault()
        event.dataTransfer.dropEffect = 'copy'
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFilesOver(false)
      }}
      onDrop={(event) => {
        setFilesOver(false)
        if (!dropFiles || !hasFiles(event.dataTransfer)) return
        event.preventDefault()
        void dropFiles([...event.dataTransfer.files], bin)
      }}
    >
      {filesOver ? (
        <div className="film-project-files-over" data-testid="film-project-files-over">
          {dropHint}
        </div>
      ) : null}
      {state.tabs.length && floating == null ? (
        // The Project tab, then the bins opened as tabs (each closes by its ×, a middle click, or Delete while it has the keys).
        // A press on a tab or its × leaves the keys where they were (keepFocus) and ends an edit: the field lets go and the editor takes the keys (pressEndsEdit; tabClosePress for the ×).
        <div className="film-project-tabs" onMouseDown={(event) => tabClosePress(event, document)}>
          <Tabs
            size="3xs"
            keepFocus
            pressEndsEdit={tabPressEndsEdit}
            items={[
              { key: 'project', label: phrase('Project: {name}').replace('{name}', projectName), closable: false, uiId: 'control:project.tab.project', testId: 'film-project-tab-project' },
              ...state.tabs.map((each, k) => ({ key: String(k), label: phrase('Bin: {name}').replace('{name}', findBin(root, each.bin)?.name ?? ''), uiId: 'control:project.tab', closeUiId: 'control:project.tab.close', testId: `film-project-tab-${k}` })),
            ]}
            activeKey={state.activeTab == null ? 'project' : String(state.activeTab)}
            onChange={(key) => ui.set({ activeTab: key === 'project' ? null : Number(key) })}
            onClose={(key) => ui.closeTab(Number(key))}
          />
        </div>
      ) : null}
      <div className="film-project-head">
        <IconButton
          className="film-project-up"
          icon={FolderUp}
          iconSize={14}
          label={phrase('Up one level')}
          disabled={!canUp}
          data-kit-ui-id="control:project.up"
          data-testid="film-project-up"
          onClick={() => ui.navigate(parentBin(root, bin), rootId)}
        />
        <span className="film-project-crumb" title={crumb} data-kit-ui-id="control:project.breadcrumb" data-testid="film-project-breadcrumb">
          {crumb}
        </span>
        {previewData ? (
          <span className="film-preview-badge film-project-preview-badge" data-testid="film-project-preview-badge">
            {phrase('Preview')}
          </span>
        ) : null}
      </div>
      <div className="film-project-search-row">
        <TextInput
            size="2xs"
            wrapperClassName="film-project-search"
            prefix={<Search size={13} aria-hidden="true" />}
            type="search"
            value={state.search}
            placeholder={phrase('Search')}
            aria-label={phrase('Search')}
            data-film-search={floating != null ? binWindowFocus(floating) : 'project'}
            data-kit-ui-id="control:project.search"
            data-testid="film-project-search"
            onChange={(event) => ui.set({ search: event.target.value })}
            onKeyDown={(event) => {
              event.stopPropagation()
              // Escape lets go of the field: its window (or the editor) keeps the keys (lesson 2).
              if (event.key === 'Escape') focusAfterBlur(event.currentTarget, document)
            }}
          />
        {readOnly ? null : <IconButton className="film-project-tool" icon={Search} iconSize={14} label={phrase('Find…')} data-kit-ui-id="control:project.find" data-testid="film-project-find" onClick={() => void invoke('project.find', {})} />}
        <span className="film-project-count" data-kit-ui-id="control:project.count" data-testid="film-project-count">
          {count}
        </span>
      </div>
      {/* The Preview Area's picture comes from the same cache, under the same stamp, as the item's row (`pictureSource`, `pictureStamp`). */}
      {view?.previewArea ? <PreviewArea row={preview} thumbnails={preview ? pictureSource(previewView, preview, thumbnails) : thumbnails} stamp={preview ? pictureStamp(previewView, preview) : null} revision={revision} phrase={phrase} /> : null}
      <div className="film-project-content">{body}</div>
      <div className="film-project-footer">
        {/* Find… is a dialog of the project's (`project.find`), which a read-only document refuses. */}
        {readOnly ? null : (
          <>
            <span className="film-project-footer-group">
              <IconButton icon={List} label={phrase('List View')} pressed={mode === 'list'} onClick={() => setMode('list')} data-kit-ui-id="control:project.view" data-testid="film-project-view-list" />
              <IconButton icon={LayoutGrid} label={phrase('Icon View')} pressed={mode === 'icon'} onClick={() => setMode('icon')} data-kit-ui-id="control:project.view" data-testid="film-project-view-icon" />
              <IconButton icon={Shapes} label={phrase('Freeform View')} pressed={mode === 'freeform'} onClick={() => setMode('freeform')} data-kit-ui-id="control:project.view" data-testid="film-project-view-freeform" />
              <Slider
                className="film-project-size"
                min={48}
                max={400}
                value={Math.round(iconSize)}
                label={phrase('Zoom')}
                title={phrase('Zoom')}
                data-kit-ui-id="control:project.iconSize"
                testId="film-project-icon-size"
                onChange={(value) => setDragSize(value)}
                onCommit={(value) => commitSize(value)}
                onBlur={(event) => dragSize != null && commitSize(Number(event.currentTarget.value))}
              />
              {mode === 'icon' ? (
                <MenuButton placement="auto" trigger={({ toggle, open: shown }) => <IconButton icon={ArrowDownWideNarrow} label={phrase('Sort Icons')} aria-expanded={shown} onClick={toggle} data-kit-ui-id="control:project.sortIcons" data-testid="film-project-sort-icons" />}>
                  <SortIconsRows sort={view?.view.iconSort ?? { column: '', descending: false }} phrase={phrase} run={(params) => void invoke('project.view.set', params)} />
                </MenuButton>
              ) : null}
            </span>
            <span className="film-project-footer-group">
              <IconButton icon={WandSparkles} label={phrase('Automate to Sequence')} onClick={() => void invoke('clip.automateToSequence', {})} data-kit-ui-id="control:project.button.clip.automateToSequence" data-testid="film-project-automate" />
              <IconButton icon={Search} label={phrase('Find')} onClick={() => void invoke('project.find', {})} data-kit-ui-id="control:project.button.find" data-testid="film-project-footer-find" />
              <IconButton icon={FileInput} label={phrase('Import…')} onClick={() => void invoke('file.import', { multiple: true, ...(bin != null ? { bin } : {}) })} data-kit-ui-id="control:project.button.file.import" data-testid="film-project-import" />
              <IconButton icon={FolderPlus} label={phrase('New Bin')} onClick={() => void invoke('bin.add', { name: phrase('New Bin'), parent: parentForNew })} data-kit-ui-id="control:project.button.file.newBin" data-testid="film-project-new-bin" />
              <MenuButton align="end" placement="auto" trigger={({ toggle, open: shown }) => <IconButton icon={FilePlus2} label={phrase('New Item')} aria-expanded={shown} onClick={toggle} data-kit-ui-id="control:project.button.new-item" data-testid="film-project-new-item" />}>
                <NewItemRows invoke={invoke} phrase={phrase} />
              </MenuButton>
              <IconButton
                icon={Trash2}
                label={phrase('Clear (Delete)')}
                onClick={() => (selection.length ? void invoke('project.delete', {}) : status(phrase('Select items to clear')))}
                data-kit-ui-id="control:project.button.project.delete"
                data-testid="film-project-delete"
              />
            </span>
          </>
        )}
      </div>
      <FreeformCardMenu
        at={menu?.kind === 'card' ? menu.at : null}
        row={menu?.kind === 'card' ? menu.row : null}
        card={menu?.kind === 'card' ? menu.card : null}
        items={menu?.kind === 'card' ? menu.items : NO_ITEMS}
        cardSize={shownOptions.cardSize}
        width={state.freeformWidth}
        onClose={() => setMenu(null)}
        invoke={invoke}
        phrase={phrase}
        labels={labels}
        ui={ui}
      />
      <FreeformCanvasMenu at={menu?.kind === 'canvas' ? menu.at : null} bin={bin} root={rootId} width={state.freeformWidth} onClose={() => setMenu(null)} invoke={invoke} query={query} phrase={phrase} />
      <ItemMenu at={menu?.kind === 'item' ? menu.at : null} row={menu?.kind === 'item' ? menu.row : null} onClose={() => setMenu(null)} invoke={invoke} phrase={phrase} labels={labels} ui={ui} />
      <BinMenu at={menu?.kind === 'bin' ? menu.at : null} bin={menu?.kind === 'bin' ? menu.bin : null} onClose={() => setMenu(null)} invoke={invoke} phrase={phrase} open={(target, how) => open(target, how)} />
      <SearchBinMenu at={menu?.kind === 'searchBin' ? menu.at : null} bin={menu?.kind === 'searchBin' ? menu.bin : null} onClose={() => setMenu(null)} invoke={invoke} phrase={phrase} />
      <BackgroundMenu at={menu?.kind === 'background' ? menu.at : null} onClose={() => setMenu(null)} invoke={invoke} phrase={phrase} bin={bin != null ? bin : null} />
    </div>
  )
})

/** Upstream's Preview Area: the selected item's poster frame and its properties. */
function PreviewArea({ row, thumbnails, stamp, revision, phrase }: { row: ProjectRow | null; thumbnails: ProjectThumbnails; stamp: string | null; revision: number | null; phrase: Phrases }) {
  if (!row)
    return (
      <div className="film-project-preview" data-kit-ui-id="control:project.previewArea" data-testid="film-project-preview">
        <span className="film-project-preview-empty">{phrase('Select an item to preview it')}</span>
      </div>
    )
  const info = row.info
  const lines = [
    `${phrase(itemKindLabel(row.kind))}${row.hasVideo && info?.videoInfo ? `, ${info.videoInfo}` : ''}`,
    [info?.mediaDuration, info?.frameRate].filter(Boolean).join(', '),
    info?.audioInfo ?? '',
    phrase('Video Usage: {vu}  Audio Usage: {au}').replace('{vu}', String(row.usage?.[0] ?? 0)).replace('{au}', String(row.usage?.[1] ?? 0)),
  ].filter(Boolean)
  return (
    <div className="film-project-preview" data-kit-ui-id="control:project.previewArea" data-testid="film-project-preview">
      {/* Each item its own picture: the last item's never shows for the next (a sound after a movie). */}
      <Thumb key={row.item} row={row} width={142} height={80} ticks={posterTicks(row)} thumbnails={thumbnails} stamp={stamp} revision={revision} testId="film-project-preview-thumb" />
      <span className="film-project-preview-lines">
        <strong>{row.name}</strong>
        {lines.map((line) => (
          <span key={line}>{line}</span>
        ))}
      </span>
    </div>
  )
}

/** What the rows draw of a preview: the marks by row key, the preview's selection, and its pictures with the items that read them. */
/** `stamps`: the document's rows' stamps while a preview shows its rows (`thumbStamp`). */
type PreviewRows = { marks: ReadonlyMap<string, RowMark>; selection: ReadonlySet<number> | null; pictures: ProjectThumbnails | undefined; pictureItems: ReadonlySet<number>; stamps: ReadonlyMap<number, string | null | undefined> }
const NO_STAMPS: ReadonlyMap<number, string | null | undefined> = new Map()
const NO_MARKS: ReadonlyMap<string, RowMark> = new Map()
const NO_SEARCH_BINS: readonly SearchBinRow[] = []
const NO_KINDS: readonly string[] = []
const NO_CARDS: readonly FreeformCard[] = []
const NO_ITEMS: readonly number[] = []
const NO_NAMES: ReadonlySet<string> = new Set()
const NO_COLUMNS: readonly string[] = []

type ViewProps = {
  preview: PreviewRows
  state: ProjectUiState
  selected: ReadonlySet<number>
  labels: FilmLabels | null
  revision: number | null
  thumbnails: ProjectThumbnails
  phrase: Phrases
  actions: Actions
  empty: { onClick: () => void; onDoubleClick: () => void; onContextMenu: (event: ReactMouseEvent) => void }
}

/** Where a row's picture comes from: the open preview's, for an item only it has or whose picture it changes, else the panel's cache. */
const fromPreview = (preview: PreviewRows, row: ProjectRow) => preview.pictures != null && row.item != null && preview.pictureItems.has(row.item)
const pictureSource = (preview: PreviewRows, row: ProjectRow, own: ProjectThumbnails) => (fromPreview(preview, row) ? (preview.pictures as ProjectThumbnails) : own)
/** The stamp `row`'s thumbnail is keyed on, for the cache `pictureSource` names. */
const pictureStamp = (preview: PreviewRows, row: ProjectRow) => thumbStamp(row, fromPreview(preview, row), preview.stamps)

/**
 * The rename field on a row or card. `stem`: a clip of a file opens with its name selected
 * without the extension (`renameStem`), so typing keeps `.mov`; a bin or a sequence, all of it.
 */
function RenameSpot({ renaming, stem, actions, phrase, testId }: { renaming: NonNullable<Renaming>; stem?: boolean; actions: Actions; phrase: Phrases; testId: string }) {
  return (
    <span className="film-project-rename" data-kit-ui-id="control:project.rename">
      <RenameField value={renaming.text} label={phrase('Rename')} selection={stem ? renameStem(renaming.text) : undefined} onChange={actions.renameText} onDone={actions.renameDone} testId={testId} />
    </span>
  )
}

/** The rename on this item or bin, or null. */
const renamingOf = (state: ProjectUiState, item: number | null, bin: number | null): Renaming => {
  const rename = state.rename
  return rename && rename.item === item && rename.bin === bin ? { text: rename.text } : null
}

/** Column widths for the rows: the engine's, a resize in progress over them. */
type ListLayout = { columns: readonly ProjectColumn[]; widths: readonly number[]; total: number; rowHeight: number; thumbs: boolean }

/** What a List view row is, by its key: a bin (`b`), an item (`i`), a search bin (`q`), or a search bin's match (`q<bin>-i`). */
type ListEntry = { kind: 'bin'; row: ProjectRow } | { kind: 'item'; row: ProjectRow } | { kind: 'searchBin'; bin: number } | { kind: 'match'; row: ProjectRow }

/** A tree row's room before its name: the indent, then the fold toggle's 14 px (Tessera's TreeView draws both). */
const INDENT = 14
const TOGGLE = 14

/**
 * The List view (upstream `list_view`, `list_bin`): Tessera's ColumnHeader pinned over the shown
 * columns (a click sorts, the edge resizes, a right-click shows and hides columns, with Metadata
 * Display… at its end), and a TreeView of bins that fold and item rows, the label chip before the
 * indent and each column's text in the header's widths; the Label column shows the swatch and the
 * label's name. The selection is the engine's: a click selects as upstream's rows did (Cmd or Shift
 * toggles an item, a click on the selected bin folds it), a right-click opens the row's menu and
 * selects nothing; the tree takes no keys (they stay the editor's).
 */
function ListView({ rows, searchBins, allRows, columns, available, addedColumns, previewing, sort, font, thumbs, invoke, onFilesHere, ...props }: ViewProps & { rows: ProjectRow[]; searchBins: readonly SearchBinRow[]; allRows: readonly ProjectRow[]; columns: readonly ProjectColumn[]; available: readonly string[]; addedColumns: ReadonlySet<string>; previewing: boolean; sort: { column: string; descending: boolean }; font: number; thumbs: boolean; invoke: Invoke; onFilesHere: (files: File[]) => void }) {
  const { state, selected, labels, phrase, actions } = props
  const [widths, setWidths] = useState<Record<string, number>>({})
  // A local width gives way once the engine's agrees with it (the resize landed), or its column goes.
  useEffect(() => {
    setWidths((local) => keptWidths(local, columns) as Record<string, number>)
  }, [columns])
  const rowHeight = thumbs ? Math.max(font * 3.6, 44) : Math.max(font * 2, 22)
  const layout = useMemo<ListLayout>(() => {
    const shown = columns.map((column) => widths[column.name] ?? column.width)
    return { columns, widths: shown, total: LEAD + shown.reduce((sum, width) => sum + width, 0) + 8, rowHeight, thumbs }
  }, [columns, widths, rowHeight, thumbs])
  const byItem = useMemo(() => new Map(allRows.flatMap((row) => (row.item != null ? [[row.item, row] as const] : []))), [allRows])
  const headerHeight = Math.max(font * 1.8, 20)
  const header = useRef<HTMLDivElement>(null)
  const tree = useRef<ListHandle>(null)
  // The header's columns: the shown ones in the engine's order, then every other field hidden (its
  // menu lists them all). While a dialog's preview draws the list, its menu shows and hides none:
  // the columns drawn are the preview's, and the document's view does not change under it. A
  // field not shown is greyed then (`disabled`); a shown one stays (`required`), still sorting and
  // resizing as before.
  const headerColumns = useMemo<ListColumn[]>(() => {
    const column = (name: string, width: number, hidden: boolean): ListColumn => ({
      key: name,
      label: builtinColumn(name) ? phrase(columnLabel(name)) : name,
      text: builtinColumn(name) ? phrase(columnLabel(name)) : name,
      width,
      hidden,
      required: (previewing && !hidden) || name === NAME_COLUMN,
      disabled: previewing && hidden,
      className: 'film-project-column',
      uiId: 'control:project.list.header',
      testId: `film-project-column-${name}`,
      resizeUiId: 'control:project.list.resize',
      resizeTestId: `film-project-resize-${name}`,
      data: { preview: addedColumns.has(name) ? 'added' : undefined },
    })
    const shown = columns.map((each, index) => column(each.name, layout.widths[index] ?? each.width, false))
    return [...shown, ...available.filter((name) => !columns.some((each) => each.name === name)).map((name) => column(name, 100, true))]
  }, [columns, available, addedColumns, previewing, layout.widths, phrase])
  const resize = (name: string, width: number, final: boolean) => {
    setWidths((shown) => ({ ...shown, [name]: width }))
    if (!final) return
    // A width the engine refuses does not stay on screen.
    void actions.resize(name, width).then((took) => {
      if (!took)
        setWidths((local) => {
          const { [name]: _dropped, ...rest } = local
          return rest
        })
    })
  }
  // A field checked in the header's menu goes at the end, as Metadata Display adds it; one cleared goes (Name stays).
  const showColumn = (name: string, shown: boolean) => {
    if (previewing) return
    const names = columns.map((each) => each.name)
    void invoke('project.columns.set', { columns: shown ? [...names, name] : names.filter((each) => each !== name) })
  }

  // The rows, each with what its key names.
  const entries = new Map<string, ListEntry>()
  const treeRows: ListRow[] = []
  const chosen: string[] = []
  const lead = (color?: string, title?: string) => (
    <span className="film-project-lead" style={{ width: LEAD }}>
      {color ? <span className="film-project-chip" style={{ background: color }} title={title} data-kit-ui-id="control:project.item.label" /> : null}
    </span>
  )
  const itemRow = (row: ProjectRow, key: string, testId: string, depth: number, mark: RowMark['mark'] | undefined, cells: string, renamable: boolean) => {
    const item = row.item as number
    const color = labelColor(labels, row.label)
    const labelName = phrase(labels?.colors[(row.label ?? '').toLowerCase()]?.name ?? row.label ?? '')
    if (selected.has(item)) chosen.push(key)
    treeRows.push({
      key,
      text: row.name,
      depth,
      start: lead(color, labelName),
      label: (
        <ItemCells
          row={row}
          cells={cells}
          renaming={renamable ? (renamingOf(state, item, null)?.text ?? null) : null}
          nameWidth={Math.max(40, (layout.widths[0] ?? 200) - depth * INDENT - TOGGLE)}
          labelName={labelName}
          color={color}
          layout={layout}
          revision={isSequenceKind(row.kind) ? props.revision : null}
          thumbnails={pictureSource(props.preview, row, props.thumbnails)}
          stamp={pictureStamp(props.preview, row)}
          actions={actions}
          phrase={phrase}
        />
      ),
      draggable: !(renamable && renamingOf(state, item, null)),
      className: 'film-project-row',
      uiId: 'control:project.item',
      testId,
      data: { preview: mark, 'preview-selected': props.preview.selection?.has(item) || undefined },
    })
  }
  for (const row of rows) {
    if (row.bin != null) {
      const key = `b${row.bin}`
      entries.set(key, { kind: 'bin', row })
      if (state.selectedBin === row.bin) chosen.push(key)
      treeRows.push({
        key,
        text: row.name,
        depth: row.depth,
        expanded: state.search !== '' || state.expanded.has(row.bin),
        start: lead(),
        label: (
          <span className="film-project-name">
            <Folder size={14} color={BIN_COLOR} aria-hidden="true" style={{ flex: 'none' }} />
            {renamingOf(state, null, row.bin) ? <RenameSpot renaming={renamingOf(state, null, row.bin) as NonNullable<Renaming>} actions={actions} phrase={phrase} testId={`film-project-rename-bin-${row.bin}`} /> : <span className="film-project-text">{row.name}</span>}
          </span>
        ),
        draggable: false,
        className: 'film-project-row film-project-bin-row',
        uiId: 'control:project.bin',
        toggleUiId: 'control:project.bin.toggle',
        testId: `film-project-bin-${row.bin}`,
        data: { preview: props.preview.marks.get(key)?.mark },
      })
    } else {
      const key = `i${row.item}`
      entries.set(key, { kind: 'item', row })
      itemRow(row, key, `film-project-item-${row.item}`, row.depth, props.preview.marks.get(key)?.mark, props.preview.marks.get(key)?.cells ?? '', true)
    }
  }
  // The search bins (upstream `search_bin_rows`: a chevron, the search icon, and "<name> (<n>)"; a
  // click folds or opens it, a right-click offers Delete Search Bin), and while open their matches
  // one level in. One only a preview has is outlined, open, its rows outlined too.
  for (const each of searchBins) {
    const key = `q${each.bin}`
    const open = each.mark === 'added' || state.expanded.has(each.bin)
    entries.set(key, { kind: 'searchBin', bin: each.bin })
    treeRows.push({
      key,
      text: `${each.name} (${each.items.length})`,
      depth: 0,
      expanded: open,
      start: lead(),
      label: (
        <span className="film-project-name">
          <Search size={13} aria-hidden="true" style={{ flex: 'none' }} />
          <span className="film-project-text">{`${each.name} (${each.items.length})`}</span>
        </span>
      ),
      draggable: false,
      className: 'film-project-row film-project-bin-row',
      uiId: 'control:project.searchBin',
      testId: `film-project-search-bin-${each.bin}`,
      data: { preview: each.mark },
    })
    if (!open) continue
    for (const row of searchBinMatches(each, byItem)) {
      const match = `q${each.bin}-i${row.item}`
      entries.set(match, { kind: 'match', row })
      itemRow(row, match, `film-project-search-bin-${each.bin}-item-${row.item}`, 1, each.mark, '', false)
    }
  }
  // The ghost search bin a preview adds comes into view, as it is the preview (after the root's rows).
  const addedSearchBin = searchBins.find((each) => each.mark === 'added')?.bin ?? null
  useEffect(() => {
    if (addedSearchBin != null) tree.current?.scrollTo(`q${addedSearchBin}`)
  }, [addedSearchBin])

  // The press the tree's selection comes from: its modifiers and click count (upstream's rows read
  // them), and whether it opened a menu (a right-click selects nothing, as upstream's rows).
  const press = useRef<ReactMouseEvent | null>(null)
  const menuPress = useRef(false)
  const select = (key: string | null) => {
    const event = press.current
    if (menuPress.current || key == null || !event) return
    const entry = entries.get(key)
    if (!entry) return
    if (entry.kind === 'bin') actions.clickBin(event, entry.row.bin as number, true)
    else if (entry.kind === 'searchBin') actions.toggleBin(entry.bin)
    else actions.clickItem(event, entry.row.item as number)
  }
  const payloadOf = (event: ReactDragEvent) => {
    const payload = filmDrag(event.dataTransfer)
    return payload && payload.sourceIn === undefined ? payload : null
  }
  return (
    <div className="film-project-list" data-testid="film-project-list">
      <ColumnHeader
        className="film-project-list-header"
        columns={headerColumns}
        sort={{ key: sort.column, descending: sort.descending }}
        lead={LEAD}
        height={headerHeight}
        headerRef={header}
        onSort={(key) => actions.sort(key)}
        onResize={resize}
        onColumnShown={showColumn}
        menuItems={<MenuItem label={phrase('Metadata Display…')} uiId="control:project.list.header.metadataDisplay" testId="film-project-header-metadataDisplay" onSelect={() => void invoke('projectPanel.metadataDisplay', {})} />}
        testId="film-project-header"
      />
      <div
        className="film-project-list-body"
        onScroll={(event) => {
          if (header.current) header.current.scrollLeft = event.currentTarget.scrollLeft
        }}
      >
        <div
          style={{ width: layout.total, minWidth: '100%' }}
          onPointerDownCapture={() => (menuPress.current = false)}
          onClickCapture={(event) => (press.current = event)}
          onContextMenuCapture={() => (menuPress.current = true)}
        >
          <TreeView
            className="film-project-tree"
            label={phrase('Project')}
            keys={false}
            selection="multiple"
            shiftSelect="toggle"
            indent={INDENT}
            rowHeight={layout.rowHeight}
            rows={treeRows}
            selected={chosen}
            onSelect={(_keys, { key }) => select(key)}
            onToggle={(key) => {
              const entry = entries.get(key)
              if (entry?.kind === 'bin') actions.toggleBin(entry.row.bin as number)
              else if (entry?.kind === 'searchBin') actions.toggleBin(entry.bin)
            }}
            onActivate={(key, event) => {
              const entry = entries.get(key)
              if (entry?.kind === 'bin') actions.openBin(event as ReactMouseEvent, entry.row.bin as number)
              else if (entry?.kind === 'item' || entry?.kind === 'match') actions.openItem(entry.row)
            }}
            onContextMenu={(key, event) => {
              menuPress.current = false
              const entry = entries.get(key)
              if (!entry || !('clientX' in event)) return
              actions.menu(event, entry.kind === 'bin' ? { bin: entry.row.bin as number } : entry.kind === 'searchBin' ? { searchBin: entry.bin } : { row: entry.row })
            }}
            draggable
            onDragStart={(key, event) => {
              const entry = entries.get(key)
              if (entry?.kind === 'item' || entry?.kind === 'match') actions.dragItem(event, entry.row.item as number)
            }}
            onDragEnd={() => endFilmDrag()}
            // A bin takes items and files; files dropped on any other row go into the bin shown, as on the panel.
            resolveDrop={({ key }) => (key != null && entries.get(key)?.kind === 'bin' ? { key, position: 'inside' } : { key: null, position: 'inside' })}
            canDrop={(target, event) => (target.key == null ? hasFiles(event.dataTransfer) : payloadOf(event) != null || hasFiles(event.dataTransfer))}
            onDrop={(target, event) => {
              const entry = target.key != null ? entries.get(target.key) : undefined
              if (entry?.kind === 'bin') actions.binDrop(event, entry.row.bin as number)
              else onFilesHere([...event.dataTransfer.files])
            }}
            testId="film-project-tree"
          />
          <div className="film-project-empty" data-kit-ui-id="control:project.empty" data-testid="film-project-empty" {...props.empty} />
        </div>
      </div>
    </div>
  )
}

type ItemCellsProps = { row: ProjectRow; cells: string; renaming: string | null; nameWidth: number; color: string; labelName: string; layout: ListLayout; revision: number | null; thumbnails: ProjectThumbnails; stamp?: string | null; actions: Actions; phrase: Phrases }

/** An item row's cells in the header's widths: the name (thumbnail, kind icon, name, badges), then each other column's text. */
const ItemCells = memo(function ItemCells({ row, cells, renaming, nameWidth, color, labelName, layout, revision, thumbnails, stamp, actions, phrase }: ItemCellsProps) {
  const { columns, widths, rowHeight, thumbs } = layout
  const changed = cells ? new Set(cells.split('\n')) : null
  return (
    <>
      <span className="film-project-cell film-project-name-cell" style={{ width: nameWidth }} data-preview-cell={changed?.has(NAME_COLUMN) || undefined}>
        {thumbs ? <Thumb row={row} width={((rowHeight - 6) * 16) / 9} height={rowHeight - 6} ticks={posterTicks(row)} thumbnails={thumbnails} revision={revision} stamp={stamp} /> : null}
        <ItemGlyph row={row} />
        <span className="film-project-name" onClick={(event) => actions.nameClick(event, row)}>
          {renaming != null ? (
            <RenameSpot renaming={{ text: renaming }} stem={row.file === true} actions={actions} phrase={phrase} testId={`film-project-rename-${row.item}`} />
          ) : (
            <>
              <span className="film-project-text" style={row.offline ? { color: OFFLINE } : undefined}>
                {row.name}
              </span>
              <Badges row={row} phrase={phrase} />
            </>
          )}
        </span>
      </span>
      {columns.slice(1).map((column, index) => (
        <span key={column.name} className="film-project-cell" style={{ width: widths[index + 1] }} data-preview-cell={changed?.has(column.name) || undefined}>
          {column.name === 'label' ? (
            <>
              <span className="film-project-swatch" style={{ background: color }} />
              <span className="film-project-text">{labelName}</span>
            </>
          ) : (
            <span className="film-project-text">{column.name === 'mediaType' ? phrase(row.cells?.[column.name] ?? '') : (row.cells?.[column.name] ?? '')}</span>
          )}
        </span>
      ))}
    </>
  )
})

/** An item's kind icon (upstream `item_icon`). */
function ItemGlyph({ row }: { row: ProjectRow }) {
  const Glyph = ICONS[row.icon ?? 'film'] ?? Film
  return <Glyph size={14} className="film-project-glyph" aria-hidden="true" />
}

/** The offline and proxy badges (upstream `paint_badges`). */
function Badges({ row, phrase }: { row: ProjectRow; phrase: Phrases }) {
  return (
    <>
      {row.offline ? <span className="film-project-offline-dot" title={phrase(row.offlineText ?? 'Offline')} data-kit-ui-id="control:project.item.offline" /> : null}
      {row.proxy ? (
        <span className="film-project-proxy" data-kit-ui-id="control:project.item.proxy">
          P
        </span>
      ) : null}
    </>
  )
}

/**
 * The Icon view (upstream `icon_view`, `card`, `bin_card`): Tessera's Gallery of cards in wrapping
 * rows (`flow`), bin cards, then item cards with the thumbnail, the In/Out bar, the stream badges,
 * the label chip, the name, and the duration. The selection is the engine's; the cards take no
 * keys (`keys={false}`: the arrows move the engine's selection by `iconColumns`, Space plays) and a
 * press leaves no focus on them (`keepFocus`). Items drag out with the platform's drag and drop (to
 * the Timeline, onto a bin); a bin takes items and files (`cellDrop`). With Hover Scrub on, the
 * pointer across a card shows the frame under it, one frame per animation frame at most; a touch
 * drag does too with Thumbnail controls for all pointing devices on.
 */
function IconView({ rows, size, font, hoverScrub, touchScrub, ui, ...props }: ViewProps & { rows: ProjectRow[]; size: number; font: number; hoverScrub: boolean; touchScrub: boolean; ui: ProjectUi }) {
  const { state, selected, labels, phrase, actions } = props
  const grid = useRef<HTMLDivElement>(null)
  const thumbHeight = (size * 9) / 16
  const cell = { width: size + 20, height: thumbHeight + 34 }
  useLayoutEffect(() => {
    const element = grid.current
    if (!element) return undefined
    const measure = () => {
      const columns = Math.max(1, Math.floor((element.clientWidth - 12) / cell.width))
      if (ui.get().iconColumns !== columns) ui.set({ iconColumns: columns })
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return undefined
    const observer = new ResizeObserver(measure)
    observer.observe(element)
    return () => observer.disconnect()
  }, [cell.width, ui])
  // Hover Scrub turned off: no card's time stays behind for I and O.
  useEffect(() => {
    if (!hoverScrub) ui.hover.current = null
  }, [hoverScrub, ui])
  const byKey = new Map(rows.map((row) => [previewRowKey(row), row] as const))
  const chosen = [...(state.selectedBin != null ? [`b${state.selectedBin}`] : []), ...[...selected].map((item) => `i${item}`)]
  const items = rows.map((row): GalleryItem => {
    const key = previewRowKey(row)
    const mark = props.preview.marks.get(key)?.mark
    if (row.bin != null) {
      const renaming = renamingOf(state, null, row.bin)?.text ?? null
      return {
        key,
        label: row.name,
        className: 'film-project-card',
        style: { width: size },
        uiId: 'control:project.bin',
        testId: `film-project-bin-${row.bin}`,
        data: { preview: mark },
        draggable: false,
        preview: <BinArt height={thumbHeight} />,
        body: <BinLine row={row} font={font} renaming={renaming} actions={actions} phrase={phrase} />,
      }
    }
    const item = row.item as number
    const renaming = renamingOf(state, item, null)?.text ?? null
    return {
      key,
      label: row.name,
      className: 'film-project-card',
      style: { width: size },
      uiId: 'control:project.item',
      testId: `film-project-item-${item}`,
      data: { preview: mark, 'preview-selected': props.preview.selection?.has(item) ?? false },
      draggable: renaming == null,
      preview: <ItemArt row={row} width={size} hoverScrub={hoverScrub} touchScrub={touchScrub} revision={isSequenceKind(row.kind) ? props.revision : null} thumbnails={pictureSource(props.preview, row, props.thumbnails)} stamp={pictureStamp(props.preview, row)} ui={ui} phrase={phrase} />,
      body: <ItemLine row={row} font={font} renaming={renaming} color={labelColor(labels, row.label)} actions={actions} phrase={phrase} />,
    }
  })
  // A bin takes items and files dragged onto it; the outline is Film's (`.film-project-card[data-drop]`).
  const cellDrop = useMemo<GalleryCellDrop>(
    () => ({
      canDrop: (key, event) => key.startsWith('b') && actions.binTakes(event),
      onDrop: (key, event) => actions.binDrop(event, Number(key.slice(1))),
      mark: false,
    }),
    [actions],
  )
  const binOf = (key: string) => (key.startsWith('b') ? Number(key.slice(1)) : null)
  return (
    <div className="film-project-icons" ref={grid} data-testid="film-project-icons" onPointerDownCapture={pressGivesKeysHome}>
      <Gallery
        label={phrase('Icon View')}
        className="film-project-grid"
        cell="card"
        flow
        keepFocus
        keys={false}
        tooltip="none"
        cellSize={{ width: cell.width, height: cell.height }}
        gap={0}
        items={items}
        selected={chosen}
        onPick={(key, event) => {
          const bin = binOf(key)
          const row = byKey.get(key)
          if (bin != null) actions.clickBin(event as ReactMouseEvent, bin, false)
          else if (row?.item != null) actions.clickItem(event as ReactMouseEvent, row.item)
        }}
        onActivate={(key, event) => {
          const bin = binOf(key)
          const row = byKey.get(key)
          if (bin != null) actions.openBin(event, bin)
          else if (row) actions.openItem(row)
        }}
        onContextMenu={(key, event) => {
          const bin = binOf(key)
          const row = byKey.get(key)
          if (bin != null) actions.menu(event as ReactMouseEvent, { bin })
          else if (row) actions.menu(event as ReactMouseEvent, { row })
        }}
        onDragStart={(key, event) => {
          const row = byKey.get(key)
          if (row?.item != null) actions.dragItem(event, row.item)
        }}
        onDragEnd={() => endFilmDrag()}
        cellDrop={cellDrop}
      />
      <div className="film-project-empty" data-kit-ui-id="control:project.empty" data-testid="film-project-empty" {...props.empty} />
    </div>
  )
}

/**
 * A press on a card (left or right) gives the keys to the card's home, the bin window it is in or
 * else the editor, as a press on the cards always did: a field being edited (a rename, the search)
 * lets go and commits, and a button pressed before (a footer button, focused in Chromium) does not
 * keep them. Tessera gap (stage.18): Gallery `keepFocus` leaves the keyboard where it was, field or
 * button, and has no `pressEndsEdit` as Tabs has. A press in the card's rename field is its own.
 *
 * A left press can start the card's drag, so it only lets go of the field or button at once and
 * gives the keys home when the press ends (released, or the drag dropped): Gallery `keepFocus`
 * puts the keys back where they were (the editor too) when the card takes them on the press, and
 * keys moved while the card takes them stop its drag before it starts.
 */
function pressGivesKeysHome(event: ReactPointerEvent<HTMLDivElement>) {
  if (event.button !== 0 && event.button !== 2) return
  const target = event.target instanceof Element ? event.target : null
  const card = target?.closest('.kui-gallery-item')
  if (!target || !card || target.closest('input, textarea, button')) return
  const home = card.closest<HTMLElement>('.kui-floating-panel') ?? card.closest<HTMLElement>('.kui-app')
  const active = document.activeElement
  if (!home || (active instanceof Node && card.contains(active))) return
  if (event.button === 2) {
    if (active !== home) home.focus({ preventScroll: true })
    return
  }
  // The editor itself lets go too: Gallery would give the keys back to it as the card takes them.
  if (active instanceof HTMLElement) active.blur()
  const ended = new AbortController()
  const settle = () => {
    ended.abort()
    const now = document.activeElement
    if (now == null || now === document.body || card.contains(now)) home.focus({ preventScroll: true })
  }
  for (const type of ['pointerup', 'dragend']) window.addEventListener(type, settle, { capture: true, signal: ended.signal })
}

/** A card's picture, drawn again only when its own props change. */
const ItemArt = memo(CardArt)

const BinArt = memo(function BinArt({ height }: { height: number }) {
  return (
    <span className="film-project-bin-art" style={{ height }}>
      <Folder size={height * 0.6} color={BIN_COLOR} aria-hidden="true" />
    </span>
  )
})

type BinLineProps = { row: ProjectRow; font: number; renaming: string | null; actions: Actions; phrase: Phrases }

const BinLine = memo(function BinLine({ row, font, renaming, actions, phrase }: BinLineProps) {
  return (
    <span className="film-project-card-line" style={{ fontSize: font - 0.5 }}>
      {renaming != null ? (
        <RenameSpot renaming={{ text: renaming }} actions={actions} phrase={phrase} testId={`film-project-rename-bin-${row.bin}`} />
      ) : (
        <>
          <span className="film-project-text">{row.name}</span>
          <span className="film-project-card-duration" style={{ fontSize: font - 1.5 }}>
            {(row.items ?? 0) === 1 ? phrase('1 item') : phrase('{n} items').replace('{n}', String(row.items ?? 0))}
          </span>
        </>
      )}
    </span>
  )
})

type ItemLineProps = { row: ProjectRow; font: number; renaming: string | null; color: string; actions: Actions; phrase: Phrases }

const ItemLine = memo(function ItemLine({ row, font, renaming, color, actions, phrase }: ItemLineProps) {
  return (
    <span className="film-project-card-line" style={{ fontSize: font - 0.5 }} onClick={(event) => actions.nameClick(event, row)}>
      {renaming != null ? (
        <RenameSpot renaming={{ text: renaming }} stem={row.file === true} actions={actions} phrase={phrase} testId={`film-project-rename-${row.item}`} />
      ) : (
        <>
          <span className="film-project-card-chip" style={{ background: color }} data-kit-ui-id="control:project.item.label" />
          <span className="film-project-text" style={row.offline ? { color: OFFLINE } : undefined}>
            {row.name}
          </span>
          <span className="film-project-card-duration" style={{ fontSize: font - 1 }}>
            {shortDuration(row.duration ?? 0)}
          </span>
        </>
      )}
    </span>
  )
})
