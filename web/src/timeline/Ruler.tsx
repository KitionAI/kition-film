import { memo, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { formatTimecode, useFrameComments, type Phrases } from '@kition/base/editor'
import type { FilmInfo, FilmMarker } from '../film'
import { RULER_H, rulerSteps, xOf } from './layout'
import { MARKER_DRAG_PX, draggedMark, draggedMarker, markerNear } from './menusAt'
import { commentPins, pendingOf } from '../comments'
import { CommentMark, PendingCommentMark } from '../CommentMark'

/** A stretch of the render bar (`sequence.renderBar`), in seconds. */
export type RenderSpan = { start: number; end: number; state: 'yellow' | 'red' | 'green' }

/** Upstream's render bar colours and tooltips (`draw_top`). */
const RENDER: Record<RenderSpan['state'], { color: string; tip: string }> = {
  yellow: { color: '#f0f04f', tip: 'Unrendered: should play back in real time' },
  red: { color: '#e34850', tip: 'Unrendered: render to play back in real time' },
  green: { color: '#2d9d78', tip: 'Rendered preview' },
}

/** `Color::marker_rgb`: a marker's colour by its label's stored word. */
export function markerColor(name: string) {
  switch (name) {
    case 'rose':
    case 'magenta':
      return '#c13c3d'
    case 'purple':
    case 'violet':
    case 'lavender':
      return '#a98caf'
    case 'mango':
    case 'brown':
    case 'tan':
      return '#da7639'
    case 'yellow':
      return '#c9a344'
    case 'blue':
    case 'iris':
    case 'cerulean':
      return '#568bf4'
    case 'teal':
    case 'caribbean':
      return '#72f0d7'
    default:
      return '#758542'
  }
}

/** A counter that moves when the host changes the theme (its tokens live on the root element), so canvases repaint. */
export function useThemeVersion() {
  const [version, setVersion] = useState(0)
  useEffect(() => {
    if (typeof MutationObserver === 'undefined') return undefined
    const observer = new MutationObserver(() => setVersion((value) => value + 1))
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'class', 'data-theme'] })
    return () => observer.disconnect()
  }, [])
  return version
}

/**
 * The device pixel ratio, following changes (the window moved to another display, the page
 * zoomed), so canvases redraw at the new scale.
 */
export function useDevicePixelRatio() {
  const [ratio, setRatio] = useState(() => (typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1))
  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return undefined
    const query = window.matchMedia(`(resolution: ${ratio}dppx)`)
    const changed = () => setRatio(window.devicePixelRatio || 1)
    query.addEventListener('change', changed)
    return () => query.removeEventListener('change', changed)
  }, [ratio])
  return ratio
}

/** `rgb(r, g, b)` (a computed colour) as numbers, or null. */
function rgbOf(color: string) {
  const match = /rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)/.exec(color)
  return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null
}

/**
 * Upstream's In/Out band colour on the ruler (#5c5c5c over its #1d1d1d panel with #b0b0b0 text):
 * opaque, 43% of the way from the surface to the muted text, so it follows the theme.
 */
export function bandColor(muted: string, surface: string) {
  const a = rgbOf(muted)
  const b = rgbOf(surface)
  if (!a || !b) return '#5c5c5c'
  const mix = (index: number) => Math.round(b[index] + (a[index] - b[index]) * 0.43)
  return `rgb(${mix(0)}, ${mix(1)}, ${mix(2)})`
}

type RulerProps = {
  film: FilmInfo
  pps: number
  scroll: number
  width: number
  renderBar: readonly RenderSpan[]
  phrase: Phrases
  /** A press or drag on the ruler: the time under the pointer (`final` on release). */
  onScrub: (seconds: number, phase: 'start' | 'move' | 'end') => void
  /** A dialog's preview: its marks on the markers drawn (added and changed outlined, removed faded). */
  markerMarks?: ReadonlyMap<number, 'added' | 'removed' | 'changed'>
  /** The markers a dialog's preview highlights (Find's marker matches), drawn dashed. */
  markerSelected?: ReadonlySet<number>
  /** The In or Out mark dragged to a new place (seconds; the Out mark's own frame): one engine command on release. */
  onMark?: (which: 'in' | 'out', seconds: number) => void
  /** A marker double-clicked: its dialog. */
  onEditMarker?: (marker: number) => void
  /** A marker dragged along the ruler to a new time (seconds, on a frame): one engine command on release. */
  onMoveMarker?: (marker: number, seconds: number) => void
  /** A right-click on the ruler: the time under the pointer and the marker there, if any. */
  onMenu?: (at: { x: number; y: number }, seconds: number, marker: number | null) => void
}

/**
 * The ruler (upstream `draw_top`'s right part): the markers row, timecode labels and ticks at
 * upstream's steps, the In/Out band, the split edit brackets, and the 2 px render bar. A press or
 * drag scrubs the playhead.
 */
export const Ruler = memo(function Ruler({ film, pps, scroll, width, renderBar, phrase, onScrub, markerMarks, markerSelected, onMark, onEditMarker, onMoveMarker, onMenu }: RulerProps) {
  const pins = useSyncExternalStore(commentPins.subscribe, commentPins.get)
  // The moment a comment is being written at (H4): marked on the ruler until it is sent or cancelled.
  const pending = pendingOf(useFrameComments()?.panelProps.newThread).seconds
  const canvas = useRef<HTMLCanvasElement>(null)
  const theme = useThemeVersion()
  const dpr = useDevicePixelRatio()
  const at = { pps, scroll }
  const dragging = useRef(false)
  // The In or Out mark being dragged, drawn where it is until the engine has it.
  const [markDrag, setMarkDrag] = useState<{ which: 'in' | 'out'; time: number; pointer: number } | null>(null)
  const shownIn = markDrag?.which === 'in' ? markDrag.time : film.in
  const shownOut = markDrag?.which === 'out' ? markDrag.time : film.out
  // A press on a marker (it puts the playhead there); moved past MARKER_DRAG_PX it drags the marker,
  // drawn where the drag has it until the engine has it.
  const markerPress = useRef<{ id: number; pointer: number; x0: number; from: number } | null>(null)
  const [markerDrag, setMarkerDrag] = useState<{ id: number; time: number } | null>(null)
  useLayoutEffect(() => {
    const target = canvas.current
    if (!target || width <= 0) return
    const w = Math.round(width * dpr)
    const h = Math.round(RULER_H * dpr)
    if (target.width !== w) target.width = w
    if (target.height !== h) target.height = h
    const context = target.getContext('2d')
    if (!context) return
    context.setTransform(dpr, 0, 0, dpr, 0, 0)
    context.clearRect(0, 0, width, RULER_H)
    const ink = getComputedStyle(target).color
    const labelY = 24
    const tickBase = RULER_H - 3
    const view = { pps, scroll }
    // In/Out band.
    if (shownIn != null || shownOut != null) {
      const a = xOf(view, shownIn ?? 0)
      const b = xOf(view, shownOut != null ? shownOut + film.frame : film.duration)
      context.fillStyle = bandColor(ink, getComputedStyle(target.parentElement ?? target).backgroundColor)
      context.fillRect(a, labelY + 7, b - a, tickBase - labelY - 7)
    }
    // Split edit brackets: V above, A below.
    const split = film.split
    const brackets: Array<[number | null, boolean, string, boolean]> = [
      [split.videoIn, true, 'V', false],
      [split.videoOut, false, 'V', false],
      [split.audioIn, true, 'A', true],
      [split.audioOut, false, 'A', true],
    ]
    // In the ruler's ink (the theme's muted text), as its ticks and timecodes.
    context.strokeStyle = ink
    context.fillStyle = ink
    context.lineWidth = 1.5
    context.font = '8.5px system-ui, sans-serif'
    context.textAlign = 'center'
    context.textBaseline = 'middle'
    for (const [time, isIn, tag, low] of brackets) {
      if (time == null) continue
      const x = xOf(view, isIn ? time : time + film.frame)
      const y0 = low ? tickBase - 7 : labelY + 7
      const dx = isIn ? 4 : -4
      context.beginPath()
      context.moveTo(x + dx, y0)
      context.lineTo(x, y0)
      context.lineTo(x, y0 + 7)
      context.stroke()
      context.fillText(tag, x + 2 * dx, y0 + 3.5)
    }
    // Ticks and labels.
    const fps = film.fps
    const { label, minor } = rulerSteps(fps, pps)
    const firstFrame = Math.max(0, Math.floor(scroll * fps))
    const lastFrame = Math.floor((scroll + width / pps) * fps) + 1
    context.strokeStyle = ink
    context.fillStyle = ink
    context.lineWidth = 1
    context.font = '11px system-ui, sans-serif'
    context.textBaseline = 'middle'
    context.globalAlpha = 0.85
    context.beginPath()
    for (let frame = Math.floor(firstFrame / minor) * minor; frame <= lastFrame; frame += minor) {
      const x = Math.round(xOf(view, frame / fps)) + 0.5
      const major = frame % label === 0
      context.moveTo(x, tickBase - (major ? 10 : 4))
      context.lineTo(x, tickBase)
      if (major) context.fillText(formatTimecode(frame / fps, fps, film.dropFrame), x + 1, labelY)
    }
    context.stroke()
    context.globalAlpha = 1
  }, [film, pps, scroll, width, theme, dpr, shownIn, shownOut])

  const timeOf = (event: ReactPointerEvent<HTMLDivElement> | ReactMouseEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    return Math.max(0, scroll + (event.clientX - box.left) / pps)
  }
  // The handles follow a drag of their mark.
  const inX = shownIn != null ? xOf(at, shownIn) : null
  const outX = shownOut != null ? xOf(at, shownOut + film.frame) : null
  /**
   * The marker a press is on (its head, or its span), or null: by its element, else by place (a
   * double-click's target is the ruler itself, which the press captured).
   */
  const markerOf = (event: { target: EventTarget; clientX: number; clientY: number; currentTarget: Element }) => {
    const id = (event.target as Element).closest?.('[data-marker]')?.getAttribute('data-marker')
    if (id != null) return film.markers.find((marker) => marker.id === Number(id)) ?? null
    const box = event.currentTarget.getBoundingClientRect()
    return markerNear(film.markers, at, event.clientX - box.left, event.clientY - box.top)
  }

  return (
    <div
      className="film-tl-ruler"
      style={{ width, height: RULER_H }}
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.currentTarget.setPointerCapture(event.pointerId)
        // The In or Out mark's handle: a drag moves that mark.
        const handle = (event.target as Element).closest?.('[data-mark]')?.getAttribute('data-mark')
        if (onMark && (handle === 'in' || handle === 'out')) {
          setMarkDrag({ which: handle, time: handle === 'in' ? (film.in ?? 0) : (film.out ?? 0), pointer: event.pointerId })
          return
        }
        dragging.current = true
        // A press on a marker puts the playhead on its start (upstream `marker_at`); dragged, it moves the marker.
        const marker = markerOf(event)
        markerPress.current = marker && onMoveMarker ? { id: marker.id, pointer: event.pointerId, x0: event.clientX, from: marker.start } : null
        onScrub(marker ? marker.start : timeOf(event), 'start')
      }}
      onPointerMove={(event) => {
        if (markDrag?.pointer === event.pointerId) {
          const time = draggedMark(markDrag.which, timeOf(event), film.fps, markDrag.which === 'in' ? film.out : film.in)
          if (time !== markDrag.time) setMarkDrag({ ...markDrag, time })
          return
        }
        const pressed = markerPress.current
        if (pressed?.pointer === event.pointerId) {
          const dx = event.clientX - pressed.x0
          if (!markerDrag && Math.abs(dx) <= MARKER_DRAG_PX) return
          if (!markerDrag && dragging.current) {
            // The press's scrub ends where it put the playhead: on the marker.
            dragging.current = false
            onScrub(pressed.from, 'end')
          }
          const time = draggedMarker(pressed.from, dx, pps, film.fps)
          if (markerDrag?.id !== pressed.id || time !== markerDrag.time) setMarkerDrag({ id: pressed.id, time })
          return
        }
        if (dragging.current) onScrub(timeOf(event), 'move')
      }}
      onPointerUp={(event) => {
        if (markDrag?.pointer === event.pointerId) {
          const { which, time } = markDrag
          setMarkDrag(null)
          if (time !== (which === 'in' ? film.in : film.out)) onMark?.(which, time)
          return
        }
        const pressed = markerPress.current
        markerPress.current = null
        if (pressed?.pointer === event.pointerId && markerDrag) {
          const { id, time } = markerDrag
          setMarkerDrag(null)
          if (time !== pressed.from) onMoveMarker?.(id, time)
          return
        }
        if (!dragging.current) return
        dragging.current = false
        const marker = markerOf(event)
        onScrub(marker ? marker.start : timeOf(event), 'end')
      }}
      onPointerCancel={(event) => {
        if (markDrag?.pointer === event.pointerId) {
          setMarkDrag(null)
          return
        }
        if (markerPress.current?.pointer === event.pointerId) {
          markerPress.current = null
          if (markerDrag) {
            setMarkerDrag(null)
            return
          }
        }
        if (!dragging.current) return
        dragging.current = false
        onScrub(timeOf(event), 'end')
      }}
      onDoubleClick={(event) => {
        const marker = markerOf(event)
        if (marker && onEditMarker) onEditMarker(marker.id)
      }}
      onContextMenu={(event) => {
        if (!onMenu) return
        event.preventDefault()
        onMenu({ x: event.clientX, y: event.clientY }, timeOf(event), markerOf(event)?.id ?? null)
      }}
      data-testid="film-ruler"
      data-kit-ui-id="control:timeline.ruler"
    >
      <canvas ref={canvas} className="film-tl-ruler-canvas" style={{ width, height: RULER_H }} />
      {renderBar.map((span, index) => {
        const left = Math.max(0, xOf(at, span.start))
        const right = Math.min(width, xOf(at, span.end))
        if (right <= left) return null
        return <span key={index} className="film-tl-render" style={{ left, width: right - left, background: RENDER[span.state].color }} title={phrase(RENDER[span.state].tip)} data-state={span.state} data-kit-ui-id="control:timeline.renderBar" />
      })}
      {onMark && inX != null && inX >= -6 && inX <= width + 6 ? <span className="film-tl-mark" data-mark="in" style={{ left: inX - 1 }} title={phrase('In Point')} data-kit-ui-id="control:timeline.ruler.in" data-testid="film-ruler-in" /> : null}
      {onMark && outX != null && outX >= -6 && outX <= width + 6 ? <span className="film-tl-mark" data-mark="out" style={{ left: outX - 6 }} title={phrase('Out Point')} data-kit-ui-id="control:timeline.ruler.out" data-testid="film-ruler-out" /> : null}
      {pins.map((pin) => {
        const x = xOf(at, pin.seconds)
        if (x < -8 || x > width + 8) return null
        // A comment thread's pin (comments.ts): pressing it shows the thread above the ruler and goes
        // to the thread's place; not a marker.
        return <CommentMark key={pin.id} thread={pin.id} testId={`film-comment-pin-${pin.id}`} side="top" className="film-tl-comment" style={{ left: x }} onPress={() => commentPins.press(pin)} />
      })}
      {pending != null && xOf(at, pending) >= -8 && xOf(at, pending) <= width + 8 ? <PendingCommentMark testId="film-comment-pending" style={{ left: xOf(at, pending) }} /> : null}
      {film.markers.map((marker: FilmMarker) => {
        const moving = markerDrag?.id === marker.id
        const x = xOf(at, moving ? markerDrag.time : marker.start)
        if (x < -40 || x > width + 4) return null
        const color = markerColor(marker.color)
        return (
          <span key={marker.id} className="film-tl-marker" data-marker={marker.id} data-dragging={moving || undefined} style={{ left: x - 4 }} title={marker.name || undefined} data-preview={markerMarks?.get(marker.id)} data-preview-selected={markerSelected?.has(marker.id) || undefined} data-kit-ui-id="control:timeline.marker" data-testid={`film-marker-${marker.id}`}>
            {marker.duration > 0 ? <span className="film-tl-marker-span" style={{ width: marker.duration * pps, background: color }} /> : null}
            <span className="film-tl-marker-head" style={{ background: color }} />
          </span>
        )
      })}
    </div>
  )
})
