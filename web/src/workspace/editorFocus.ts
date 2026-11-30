// Where keyboard focus goes when the element holding it goes away or lets it go (lesson 2): to the
// editor, and only when focus went nowhere (`document.activeElement` is the body) while the
// editor's page has focus, so it is never pulled from another field or from the host. Imports
// carry `.ts` so `node --test` loads this module as it is.

type Focusable = { focus: (options?: { preventScroll?: boolean }) => void }
type Closest = { closest: (selector: string) => Focusable | null }

/** What these read of the page's document. */
export type FocusDocument = {
  hasFocus: () => boolean
  readonly activeElement: unknown
  readonly body: unknown
  querySelector: (selector: string) => Focusable | null
}

/** Whether focus went nowhere on a page that has it. */
const wentNowhere = (doc: FocusDocument) => doc.hasFocus() && (doc.activeElement == null || doc.activeElement === doc.body)

/**
 * Once the element that had focus is gone (a floating window closed by its X, by its bin going, by
 * a command, or hidden), on the next frame: the editor (`.kui-app`) takes focus, so its keys work
 * again without a click.
 */
export function giveKeysBack(doc: FocusDocument, schedule: (task: () => void) => void = (task) => void requestAnimationFrame(task)) {
  schedule(() => {
    if (wentNowhere(doc)) doc.querySelector('.kui-app')?.focus({ preventScroll: true })
  })
}

/**
 * A field let go of focus (Escape blurs a search field): the floating window holding it takes
 * focus, else the editor, so the keys stay where the person was.
 */
export function focusAfterBlur(field: Closest & { blur: () => void }, doc: FocusDocument) {
  const home = field.closest('.kui-floating-panel') ?? field.closest('.kui-app')
  field.blur()
  if (home && wentNowhere(doc)) home.focus({ preventScroll: true })
}

/**
 * A press on a panel's tab (the Project panel's bins, the Timeline's sequences) while a field is
 * being edited ends the edit, as a click elsewhere does: Tessera's `Tabs pressEndsEdit` blurs the
 * field (it commits on its blur), then the editor takes the keys.
 */
export const tabPressEndsEdit = () => giveKeysBack(document)

/** What `tabClosePress` reads of a mouse press. */
export type TabPress = { button: number; target: unknown }

type Field = { closest: (selector: string) => unknown; blur: () => void }

/**
 * The same for a press on a tab's × (`.kui-tabs-close`). Tessera gap (stage.18): `pressEndsEdit`
 * ends an edit for a press on a tab but not on its ×, whose press `keepFocus` prevents, so the
 * field would keep the keys after its tab closed.
 */
export function tabClosePress(press: TabPress, doc: FocusDocument, schedule?: (task: () => void) => void) {
  const target = press.target as Partial<Field> | null
  if (press.button !== 0 || typeof target?.closest !== 'function' || !target.closest('.kui-tabs-close')) return
  const active = doc.activeElement as Partial<Field> | null
  if (typeof active?.closest !== 'function' || typeof active.blur !== 'function' || !active.closest('input, textarea, select, [contenteditable="true"]')) return
  active.blur()
  giveKeysBack(doc, schedule)
}
