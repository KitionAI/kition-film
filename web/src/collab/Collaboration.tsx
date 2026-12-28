import { useCallback, useRef, useSyncExternalStore } from 'react'
import { CollaborationOverlay, useKitEditor, usePresence, type CollaborationLocate, type KitPresenceRange, type PresenceRect } from '@kition/base/editor'
import { parseScope } from './leases'
import { scalarOffset, textField, titleField, titleObject, utf16Offset } from './textField'

/** The field's selection as presence: the title's clip, the layer, offsets in Unicode scalar values. */
function fieldRange(): KitPresenceRange | null {
  const field = textField.get()
  if (!field || !field.element.isConnected) return null
  const { element } = field
  const start = scalarOffset(element.value, element.selectionStart)
  const end = scalarOffset(element.value, element.selectionEnd)
  const backward = element.selectionDirection === 'backward'
  const at = (offset: number) => ({ object: titleObject(field.clip), field: titleField(field.layer), offset })
  return { anchor: at(backward ? end : start), focus: at(backward ? start : end) }
}

const STYLE_COPIED = [
  'fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'letterSpacing', 'lineHeight', 'textAlign', 'textIndent', 'tabSize', 'writingMode',
  'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'borderTopWidth', 'borderRightWidth', 'borderBottomWidth', 'borderLeftWidth', 'boxSizing',
] as const

/**
 * Where characters `from` to `to` (UTF-16) of a text field are on the page: a hidden copy of the
 * field with its text, at the field's place and scroll, measured with a DOM range. A collapsed
 * range is the caret.
 */
function fieldRects(element: HTMLTextAreaElement, from: number, to: number): DOMRect[] {
  const style = getComputedStyle(element)
  const box = element.getBoundingClientRect()
  const mirror = document.createElement('div')
  for (const name of STYLE_COPIED) mirror.style[name] = style[name]
  Object.assign(mirror.style, {
    position: 'fixed', left: `${box.left - element.scrollLeft}px`, top: `${box.top - element.scrollTop}px`, width: `${box.width}px`,
    margin: '0', visibility: 'hidden', whiteSpace: 'pre-wrap', overflowWrap: 'break-word', borderStyle: 'solid', borderColor: 'transparent', pointerEvents: 'none',
  })
  // The zero-width space gives a caret after a final line break somewhere to be.
  const text = document.createTextNode(element.value + '\u200b')
  mirror.append(text)
  element.ownerDocument.body.append(mirror)
  try {
    const range = document.createRange()
    if (from === to) {
      range.setStart(text, from)
      range.setEnd(text, from + 1)
      const first = range.getClientRects()[0]
      return first ? [new DOMRect(first.left, first.top, 0, first.height)] : []
    }
    range.setStart(text, from)
    range.setEnd(text, to)
    return [...range.getClientRects()].filter((rect) => rect.width > 0 && rect.height > 0)
  } finally {
    mirror.remove()
  }
}

type Props = { selection: readonly number[]; sequence: number | null; revision: number | null }

/**
 * The other people in the project, in their colours (SDK `CollaborationOverlay`): their selected
 * clips and the objects they hold in the Timeline, and their caret and selected text in a title
 * this editor has open; and this person's selection and text range shared with them. Drawn over
 * the workspace only: exports, thumbnails, the monitors' pictures and prints never show it.
 */
export function FilmCollaboration({ selection, sequence, revision }: Props) {
  const { host } = useKitEditor()
  const anchor = useRef<HTMLSpanElement>(null)
  const range = useSyncExternalStore(textField.subscribe, () => JSON.stringify(fieldRange()))
  const textRange = JSON.parse(range) as KitPresenceRange | null
  usePresence(host, { selection: selection.map(titleObject), caret: textRange?.focus ?? null, textRange, viewport: { sequence } })
  const locate = useCallback<CollaborationLocate>(
    (target) => {
      const surface = anchor.current?.parentElement
      if (!surface) return null
      const base = surface.getBoundingClientRect()
      const local = (rect: DOMRect): PresenceRect => ({ x: rect.left - base.left, y: rect.top - base.top, width: rect.width, height: rect.height })
      if (typeof target === 'string') {
        const scope = parseScope(target)
        const id = scope ? (scope.type === 'object' ? scope.id : scope.page) : target
        const [kind, raw] = id.split(':')
        let element: Element | null = null
        if (kind === 'clip') element = surface.querySelector(`[data-testid="film-clip-${raw}"]`)
        else if (kind === 'track') element = surface.querySelector(`[data-track-id="${raw}"]`)
        else if (kind === 'sequence' && Number(raw) === sequence) element = surface.querySelector('[data-testid="film-timeline"]')
        if (!element) return null
        const rect = element.getBoundingClientRect()
        // Only the part the Timeline shows: a clip scrolled out of view has no mark.
        const view = element.closest('.film-tl')?.getBoundingClientRect() ?? rect
        const left = Math.max(rect.left, view.left)
        const top = Math.max(rect.top, view.top)
        const right = Math.min(rect.right, view.right)
        const bottom = Math.min(rect.bottom, view.bottom)
        if (right - left < 1 || bottom - top < 1) return null
        return local(new DOMRect(left, top, right - left, bottom - top))
      }
      const field = textField.get()
      if (!field || !field.element.isConnected) return null
      const from = 'anchor' in target ? target.anchor : target
      const to = 'focus' in target ? target.focus : target
      if (from.object !== titleObject(field.clip) || to.object !== from.object || from.field !== titleField(field.layer) || to.field !== from.field) return null
      const text = field.element.value
      const [start, end] = [utf16Offset(text, Math.min(from.offset, to.offset)), utf16Offset(text, Math.max(from.offset, to.offset))]
      const rects = fieldRects(field.element, start, 'anchor' in target ? end : start)
      return rects.length ? rects.map(local) : null
    },
    // A new revision moves clips: the marks are placed again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sequence, revision, range],
  )
  return (
    <>
      <span ref={anchor} hidden />
      <CollaborationOverlay locate={locate} />
    </>
  )
}
