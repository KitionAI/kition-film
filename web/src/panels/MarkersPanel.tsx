import { useCallback, useMemo, useRef } from 'react'
import { formatTimecode, useKitEditor, useReadOnly, type Phrases } from '@kition/sdk/editor'
import { ListBox, SwatchButton, type ListRow } from '@kition/tessera/ui'
import type { FilmMarker } from '../film'
import { markerColor } from '../timeline/Ruler'
import { Placeholder } from './Placeholder'
import { useDrawsPreview, usePreviewFilm, usePreviewState } from '../dialogs/usePreview'
import { previewMarkers, type PreviewMark } from '../dialogs/previewViews'
import type { PreviewCovers } from '../dialogs/preview'
import { MARKER_COLORS, markerColorLabel } from '../dialogs/menu'

/** Upstream's `MARKER_FILTER`: each chip stands for the labels that share its marker colour. */
const MARKER_FILTER = MARKER_COLORS

type Invoke = (id: string, params?: Record<string, unknown>) => Promise<unknown>

/** The Markers list selects no row: a click goes to the marker. */
const NONE: readonly string[] = []

export type MarkersPanelProps = {
  /** The active sequence's markers, or null without a sequence. */
  markers: readonly FilmMarker[] | null
  /** The active sequence, whose markers a dialog's preview shows here. */
  sequence: number | null
  fps: number
  dropFrame: boolean
  ticksPerSecond: number
  /** The label names the filter hides (`state.inspect` `hidden_marker_colors`). */
  hidden: readonly string[]
  invoke: Invoke
  phrase: Phrases
}

/** One marker's row text: its name, and its start (with its duration, and "Chapter" for a chapter marker). */
function markerText(marker: FilmMarker, fps: number, dropFrame: boolean, phrase: Phrases) {
  const name = marker.name || phrase('Marker')
  let tc = formatTimecode(marker.start, fps, dropFrame)
  if (marker.duration > 0) tc = `${tc}  (${formatTimecode(marker.duration, fps, dropFrame)})`
  if (marker.kind === 'chapter') tc = phrase('{tc}  Chapter').replace('{tc}', tc)
  return { name, tc }
}

/**
 * Markers (upstream `misc.rs` `markers`): the colour filter row (a chip shows or hides that colour,
 * `marker.filterColors`), then the active sequence's markers the filter shows; a click moves the
 * playhead to a marker's start, and a double-click opens the marker dialog on it (Kition's own;
 * upstream's panel opens none). The list selects nothing and leaves every key to the editor.
 */
export function MarkersPanel({ markers: documentMarkers, sequence, fps, dropFrame, ticksPerSecond, hidden, invoke, phrase }: MarkersPanelProps) {
  const { t } = useKitEditor()
  const hiddenColors = useMemo(() => new Set(hidden.map(markerColor)), [hidden])
  const onGo = useCallback((marker: FilmMarker) => void invoke('playhead.set', { time: Math.round(marker.start * ticksPerSecond) }), [invoke, ticksPerSecond])
  // A viewer's double-click (UI-K7) opens no Marker dialog: a click still goes to the marker.
  const readOnly = useReadOnly()
  const onEdit = useCallback((marker: FilmMarker) => void (readOnly || invoke('marker.edit', { marker: marker.id })), [invoke, readOnly])
  // A dialog's markers preview: the preview's markers of this sequence, added and
  // changed ones outlined, removed ones faded where they were.
  // It draws the sequence's own markers; the strip lists those of clips and items.
  const coversMarkers = useCallback<PreviewCovers>((_, entry) => entry.ownerKind === 'sequence' && entry.owner === sequence, [sequence])
  const panelRoot = useRef<HTMLDivElement>(null)
  useDrawsPreview('markers', documentMarkers != null, coversMarkers, sequence, panelRoot)
  const previewState = usePreviewState()
  const loaded = usePreviewFilm(documentMarkers != null && previewState.open && previewState.kinds.includes('markers'))
  const preview = useMemo(() => (loaded && documentMarkers && loaded.film.activeSequence === sequence ? previewMarkers(documentMarkers, loaded.film.markers, loaded.diff, sequence) : null), [loaded, documentMarkers, sequence])
  const markers = preview?.markers ?? documentMarkers
  const shown = useMemo(() => (markers ?? []).filter((marker) => !hiddenColors.has(markerColor(marker.color))), [markers, hiddenColors])
  const byId = useMemo(() => new Map(shown.map((marker) => [String(marker.id), marker])), [shown])
  const rows = useMemo<ListRow[]>(
    () =>
      shown.map((marker) => {
        const { name, tc } = markerText(marker, fps, dropFrame, phrase)
        return {
          key: String(marker.id),
          className: 'film-markers-row',
          labelClassName: 'film-markers-text',
          lead: <span className="film-markers-bar" style={{ background: markerColor(marker.color) }} aria-hidden="true" />,
          label: (
            <>
              <span className="film-markers-name">{name}</span>
              <span className="film-markers-time">{tc}</span>
            </>
          ),
          data: { preview: preview?.marks.get(marker.id) },
          uiId: 'control:markers.row',
          testId: `film-markers-row-${marker.id}`,
        }
      }),
    [shown, fps, dropFrame, phrase, preview],
  )
  if (!markers) return <Placeholder text={phrase('(no sequence)')} panel="markers" />
  return (
    <div ref={panelRoot} className="film-markers" data-testid="film-markers">
      <div className="film-markers-filter">
        {MARKER_FILTER.map((label) => {
          const on = !hiddenColors.has(markerColor(label))
          return (
            <SwatchButton
              key={label}
              className="film-markers-chip"
              color={markerColor(label)}
              size="4xs"
              pressed={on}
              data-on={on ? 'true' : 'false'}
              aria-label={t(on ? 'markers.filterShown' : 'markers.filterHidden', { color: phrase(markerColorLabel(label)) })}
              title={phrase('Show or hide {color} markers').replace('{color}', phrase(markerColorLabel(label)))}
              data-kit-ui-id="control:markers.filter"
              data-testid={`film-markers-filter-${markerColorLabel(label)}`}
              onClick={() => void invoke('marker.filterColors', { color: label, visible: !on })}
            />
          )
        })}
        {preview ? (
          <span className="film-preview-badge film-markers-preview-badge" data-testid="film-markers-preview-badge">
            {phrase('Preview')}
          </span>
        ) : null}
      </div>
      <ListBox
        className="film-markers-list"
        label={phrase('Markers')}
        keys={false}
        selected={NONE}
        onSelect={(_, { key }) => {
          const marker = key != null ? byId.get(key) : undefined
          if (marker) onGo(marker)
        }}
        onActivate={(key) => {
          const marker = byId.get(key)
          if (marker) onEdit(marker)
        }}
        rowHeight={38}
        rows={rows}
        empty={markers.length === 0 ? phrase('No markers. Press M to add one.') : phrase('All markers are hidden by the colour filter.')}
      />
    </div>
  )
}
