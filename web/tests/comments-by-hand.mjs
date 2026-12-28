// Comments by hand (comments-by-hand-1216, rules H1-H10): a person points at clips on the Timeline,
// or at a moment of the sequence, and comments on exactly that, with the real mouse and keyboard,
// through the development host. Commands only read the state back for a check (`comment.list`,
// the editor's inspected state).
//
//   node tests/comments-by-hand.mjs <chromium|webkit> [--record <dir>]
//
// Without --record it is a test: every check must pass (exit status 1 otherwise). With --record it
// goes on after a failed check, takes a PNG of the 1440x900 page at each step's moment into <dir>
// and writes <dir>/result.json. A check that needs what the installed @kition/base lacks is skipped
// and says so. Needs the engine built into public/ (pnpm run engine). Run it with no HTTP proxy set.
//
// Film has no running text: "select" is a clip on the Timeline (with its linked audio, several
// clips), and "nothing selected" is the moment at the playhead.
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

// Playwright's WebKit names a Mac on every system; without this the editor takes Cmd for its keys
// on Linux while ControlOrMeta presses Control (kit CI sets it as well).
process.env.PLAYWRIGHT_NO_UA_PLATFORM = '1'

const which = process.argv[2] ?? 'chromium'
const at = process.argv.indexOf('--record')
const record = at > 0 ? resolve(process.argv[at + 1] ?? 'test-results/comments-by-hand') : null
if (record) mkdirSync(record, { recursive: true })
const commit = (() => {
  if (process.env.KIT_COMMIT) return process.env.KIT_COMMIT
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], { cwd: fileURLToPath(new URL('..', import.meta.url)), encoding: 'utf8' }).trim()
  } catch {
    return 'unknown'
  }
})()
/** New Comment's key: the frame's Cmd/Ctrl+Alt+M, as in every kit (Clear Selected Marker is Alt+M). */
const NEW_COMMENT_KEY = 'ControlOrMeta+Alt+KeyM'
/** Whether the installed @kition/base is the one that gives the keyboard back to the document after a comment is sent or cancelled (H10). */
const sdkKeyboardHome = (() => {
  try {
    const types = readFileSync(fileURLToPath(new URL('../node_modules/@kition/base/dist/types/kit-editor/src/useComments.d.ts', import.meta.url)), 'utf8')
    return /\bthreadAt\??:/.test(types)
  } catch {
    return false
  }
})()

const TICKS = 254_016_000_000
const server = await createServer({ configFile: fileURLToPath(new URL('../vite.config.ts', import.meta.url)), server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
page.setDefaultTimeout(15000)
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
const kit = page.frameLocator('#kit')

/** A failed check: the step ends with this note (in a test, the run fails). */
class Check extends Error {
  constructor(note, status = 'fail') {
    super(note)
    this.status = status
  }
}
const check = (ok, note, status = 'fail') => {
  if (!ok) throw new Check(note, status)
}
const steps = []
let current = null
/** A picture of the page now, named `<step>-<what>.png`; `main` makes it the step's picture. */
async function snap(what, main = false) {
  if (!record || !current) return
  // What the step opened has finished appearing (a popover fades in).
  await page.waitForTimeout(400)
  const name = `${current.id}-${what}.png`
  await page.screenshot({ path: join(record, name) }).catch(() => undefined)
  if (main) current.shot = name
}
/** Runs one step; a failed check ends it (and, without --record, the run at the end). */
async function step(id, rule, title, run) {
  let status = 'pass'
  let note
  current = { id, shot: null }
  try {
    await run()
  } catch (error) {
    status = error instanceof Check ? error.status : 'fail'
    note = error instanceof Check ? error.message : `error: ${String(error?.message ?? error).split('\n')[0]}`
  }
  let shot = current.shot
  if (record && !shot) {
    await page.waitForTimeout(400)
    shot = `${id}.png`
    await page.screenshot({ path: join(record, shot) }).catch(() => undefined)
  }
  steps.push({ id, rule, title, status, ...(note ? { note } : {}), ...(record ? { shot } : {}) })
  console.log(`${status.toUpperCase()} ${which} ${id}${note ? ` - ${note}` : ''}`)
  current = null
}

const until = async (test, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await test().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
/** The editor's state as it inspects it (ticks, the engine's ids). */
const details = async () => {
  const answer = await page.evaluate(async () => {
    for (let i = 0; i < 200; i += 1) {
      const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.()
      if (read) return read
      await new Promise((done) => setTimeout(done, 50))
    }
    return null
  })
  return answer?.details ?? answer
}
const read = async (command, params = {}) => (await page.evaluate(async (s) => window.devHost.connection().ai.run([s], false), { command, params })).completed[0]?.result
const threads = async () => {
  const listed = (await read('comment.list'))?.threads
  if (!Array.isArray(listed)) throw new Error('comment.list answered no threads')
  return listed
}
const threadOf = async (id) => (await threads()).find((t) => t.id === id)
const selection = async () => ((await details()).sequence?.selection ?? []).filter((each) => typeof each === 'number')
const playhead = async () => (await details()).sequence?.playhead ?? 0
/** A clip of the open sequence as inspected: its track, start and end (ticks). */
const clipInfo = async (id) => {
  const sequence = (await details()).sequence
  for (const track of [...(sequence.video ?? []), ...(sequence.audio ?? [])]) {
    const item = track.items.find((each) => each.clip === id)
    if (item) return { track: track.id, trackName: track.name, start: item.start, end: item.end }
  }
  return null
}
/** The clips a thread is on (`clips`, else its one `clip`), by the editor's own numbers: `comment.list` names each to an agent as `clip:<n>`. */
const clipsOf = (thread) => (thread?.clips ?? (thread?.clip != null ? [thread.clip] : [])).map((clip) => {
  const number = /^clip:(\d+)$/.exec(clip)?.[1]
  if (!number) throw new Error(`comment.list names a clip ${JSON.stringify(clip)}`)
  return Number(number)
}).sort((a, b) => a - b)
const sameSet = (a, b) => JSON.stringify([...a].sort((x, y) => x - y)) === JSON.stringify([...b].sort((x, y) => x - y))
const near = (a, b, by) => Math.abs(a - b) <= by
const visible = async (locator) => (await locator.count()) > 0 && (await locator.first().isVisible())
/** A locator's screen box, or null at once when it is not there (no waiting). */
const boxOf = async (locator) => ((await visible(locator)) ? locator.first().boundingBox() : null)
const overlap = (a, b) => a && b && a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height

const app = kit.locator('.kui-app').first()
const panel = kit.getByTestId('film-comments-panel')
const composer = kit.getByTestId('film-comments-panel-composer-input')
const newThread = kit.getByTestId('film-comments-panel-new-thread')
const ruler = kit.getByTestId('film-ruler')
const clipBox = (id) => kit.getByTestId(`film-clip-${id}`)
/** A thread's pin on the ruler, the thread beside it, its marks on clips and its pin on the Program monitor. */
const pin = (thread) => kit.getByTestId(`film-comment-pin-${thread}`)
const besideOf = (thread) => kit.locator(`[data-testid="film-comment-pin-${thread}-popover"], [data-testid^="film-clip-comment-${thread}-"][data-testid$="-popover"], [data-testid="film-program-comment-${thread}-popover"]`)
const clipMarks = (thread) => kit.locator(`[data-testid^="film-clip-comment-${thread}-"]:not([data-testid$="-popover"])`)
const programPin = (thread) => kit.getByTestId(`film-program-comment-${thread}`)
const threadRow = (thread) => kit.locator(`[data-testid="film-comments-panel-thread"][data-thread="${thread}"]`)

/** The comments panel shown (true) or hidden (false), by its top bar button. */
async function showPanel(shown) {
  if ((await visible(panel)) === shown) return
  const button = kit.getByTestId('film-comments')
  if (!(await visible(button))) return
  await button.click()
  await until(async () => (await visible(panel)) === shown, 30)
  // The Timeline is laid out again at its new width.
  await page.waitForTimeout(400)
}
async function openDocument(role) {
  const query = new URLSearchParams({ locale: 'en-US', ...(role ? { role } : {}) })
  if (page.url().startsWith(origin)) {
    await page.evaluate(async (search) => {
      history.replaceState(null, '', `${location.pathname}?${search}`)
      await window.devHost.reload()
    }, query.toString())
  } else {
    await page.goto(`${origin}/dev.html?${query}`)
  }
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await clipBox(10).waitFor({ timeout: 60000 })
  await page.waitForTimeout(800)
}
/** Presses the middle of a clip on the Timeline. */
async function pressClip(id, { shift = false } = {}) {
  const box = await clipBox(id).boundingBox()
  if (shift) await page.keyboard.down('Shift')
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2 + 6)
  if (shift) await page.keyboard.up('Shift')
  return box
}
/** The screen x of `seconds` on the ruler (its left edge is the sequence's time 0 while unscrolled). */
async function rulerX(seconds) {
  const box = await ruler.boundingBox()
  const clip = await clipBox(10).boundingBox()
  const info = await clipInfo(10)
  // The pixels per second the Timeline draws: from clip 10's box and its length.
  const pps = clip.width / ((info.end - info.start) / TICKS)
  const zero = clip.x - (info.start / TICKS) * pps
  return { x: zero + seconds * pps, y: box.y + box.height / 2, pps, zero }
}
/** Nothing selected, by the keyboard (Edit ▸ Deselect All, Cmd/Ctrl+Shift+A). */
async function deselect() {
  const box = await ruler.boundingBox()
  await page.mouse.move(box.x + 20, box.y + box.height + 120)
  await app.focus().catch(() => undefined)
  await page.keyboard.press('ControlOrMeta+Shift+KeyA')
  await until(async () => (await selection()).length === 0, 20)
}
/** Opens a right-click menu at a screen point; answers its New Comment row (or null). */
async function contextRow(x, y) {
  await page.mouse.click(x, y, { button: 'right' })
  const menu = kit.locator('[role="menu"]').first()
  await menu.waitFor({ timeout: 3000 }).catch(() => undefined)
  if (!(await visible(menu))) return null
  const row = menu.getByRole('menuitem', { name: 'New Comment' })
  return (await visible(row)) ? row.first() : null
}
const closeMenu = async () => {
  if (await visible(kit.locator('[role="menu"]'))) await page.keyboard.press('Escape')
  await until(async () => !(await visible(kit.locator('[role="menu"]'))), 10)
}
/** Starts a thread from the panel's New. */
async function panelNew() {
  await showPanel(true)
  const start = (await kit.getByTestId('film-comments-panel-new').count()) ? kit.getByTestId('film-comments-panel-new') : kit.getByTestId('film-comments-panel-empty-new')
  if (await visible(start)) await start.click()
  return until(async () => visible(composer), 30)
}
/** The place the open field names (its label), once it shows. */
async function fieldLabel() {
  const label = newThread.locator('.kui-comment-anchor-label')
  await until(async () => visible(label), 30)
  return (await visible(label)) ? (await label.first().textContent()) ?? '' : null
}
/** Types a comment in the open field and sends it with Mod+Enter, once the field says where it goes. */
async function send(text) {
  await fieldLabel()
  const focused = await composer.evaluate((node) => node === node.ownerDocument.activeElement).catch(() => false)
  if (!focused) await composer.click()
  await page.keyboard.type(text)
  await page.keyboard.press('ControlOrMeta+Enter')
}
/** Leaves an open comment field with Escape. */
async function cancelField() {
  if (await visible(composer)) {
    await composer.click()
    await page.keyboard.press('Escape')
  }
  await until(async () => !(await visible(composer)), 20)
}
/** Drags with the mouse from one screen point to another. */
async function drag(from, to, steps = 12) {
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  for (let i = 1; i <= steps; i += 1) {
    await page.mouse.move(from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps)
    await page.waitForTimeout(30)
  }
  await page.waitForTimeout(120)
  await page.mouse.up()
  await page.waitForTimeout(200)
}

let chosen = []
/** The two video clips of V1 after the cut (the sample's clip and its second half). */
let A = 10
let B = null
let posted = null
try {
  await openDocument(null)
  // The sample has one clip (with its linked audio): a person cuts it at 1 s (the playhead put there
  // on the ruler, Sequence ▸ Add Edit, Cmd/Ctrl+K), so there are two clips to point at.
  {
    const spot = await rulerX(1.0)
    await page.mouse.click(spot.x, spot.y + 8)
    await app.focus().catch(() => undefined)
    await page.keyboard.press('ControlOrMeta+KeyK')
    await until(async () => ((await details()).sequence.video[0]?.items.length ?? 0) === 2, 50)
    B = (await details()).sequence.video[0]?.items.find((item) => item.clip !== A)?.clip ?? null
    await deselect()
    if (B == null) console.log(`  NOTE ${which} setup - the cut did not make a second clip`)
  }

  await step('1-select', ['H1'], 'Press the first clip on V1, then Shift-press the second (their linked audio comes with them)', async () => {
    check(B != null, 'there is no second clip to select')
    await pressClip(A)
    check(await until(async () => (await selection()).includes(A)), 'the clip is not selected')
    await pressClip(B, { shift: true })
    check(await until(async () => (await selection()).includes(B) && (await selection()).includes(A)), `Shift-press does not add the second clip: ${JSON.stringify(await selection())}`)
    chosen = await selection()
  })

  await step('2-start', ['H3', 'H4'], 'Right-click a selected clip and choose New Comment', async () => {
    const box = await clipBox(A).boundingBox()
    const row = await contextRow(box.x + box.width / 2, box.y + box.height / 2 + 6)
    await snap('menu')
    if (!row) {
      await closeMenu()
      await panelNew()
      throw new Check("the clip's menu has no New Comment row (the panel's New was used to go on)", 'missing')
    }
    await row.click()
    check(await until(async () => visible(composer), 30), 'no comment field opened')
    const label = await fieldLabel()
    check(label && label.includes('bars.mp4'), `the field does not name the clips (${JSON.stringify(label)})`)
    await snap('field', true)
    const pending = async () => (await clipBox(A).getAttribute('data-comment-pending')) != null
    check(await until(pending, 20), 'the clips are not marked while the comment is written')
    check(sameSet(await selection(), chosen), 'the selection changed')
  })

  await step('3-posted', ['H1', 'H5'], 'Type a sentence and send it, then close the panel', async () => {
    const before = new Set((await threads()).map((t) => t.id))
    if (!(await visible(composer))) await panelNew()
    await send('Hold these two shots longer?')
    check(await until(async () => (await threads()).some((t) => !before.has(t.id))), 'the comment was not posted')
    posted = (await threads()).find((t) => !before.has(t.id))
    await showPanel(false)
    await page.mouse.move(10, 890)
    check(await until(async () => visible(pin(posted.id)), 30), 'no mark on the ruler')
    // The pin at the first clip's start on the ruler.
    const info = await clipInfo(A)
    const place = await rulerX(info.start / TICKS)
    const box = await boxOf(pin(posted.id))
    check(box && near(box.x + box.width / 2, place.x, 10), `the ruler's mark is not at the clips' start: ${JSON.stringify(box)} for x ${place.x}`)
    await snap('marks', true)
    check(clipsOf(posted).includes(A), `the thread is not on the pressed clip: on ${JSON.stringify(clipsOf(posted))} (anchor ${JSON.stringify(posted.anchor)})`)
    for (const clip of clipsOf(posted)) check(await until(async () => visible(kit.getByTestId(`film-clip-comment-${posted.id}-${clip}`)), 20), `clip ${clip} has no mark on the Timeline`)
    // H1: on both clips the person selected (their linked audio comes with them, the thread goes on the shots).
    check(sameSet(clipsOf(posted), [A, B]), `the thread is on ${JSON.stringify(clipsOf(posted))}, not on both selected clips ${JSON.stringify([A, B])}`)
  })

  await step('4-mark-press', ['H6'], "Press the thread's mark on the ruler", async () => {
    check(posted, 'no thread to press')
    if (!(await visible(pin(posted.id)))) throw new Check('there is no mark to press', 'missing')
    const panelWas = await visible(panel)
    await pin(posted.id).click()
    const popover = besideOf(posted.id)
    const opened = await until(async () => visible(popover), 20)
    if (!opened) {
      const why = (await visible(panel)) && !panelWas ? 'the mark opens the panel, not the thread beside it' : 'pressing the mark shows no thread (it selects the clip and moves the playhead)'
      throw new Check(why)
    }
    await snap('thread', true)
    check((await popover.first().textContent()).includes('Hold these two shots longer?'), 'the thread beside the mark has not its comment')
    // Beside the mark, not over the clips it is about.
    const shown = await boxOf(popover)
    for (const clip of clipsOf(posted)) check(!overlap(shown, await boxOf(clipBox(clip))), `the thread covers clip ${clip}: ${JSON.stringify(shown)}`)
    check((await pin(posted.id).getAttribute('data-selected')) != null, 'the pressed mark is not drawn as selected')
    // The playhead at the thread's place now: the Program monitor shows its pin (H5).
    check(await until(async () => visible(programPin(posted.id)), 20), 'the Program monitor does not show the thread with the playhead at its place')
  })

  await step('5-panel-to-place', ['H7'], 'Move the playhead away and deselect, then select the thread in the panel', async () => {
    check(posted, 'no thread to select')
    await page.keyboard.press('Escape')
    const info = await clipInfo(A)
    const end = await rulerX((await clipInfo(B)).end / TICKS - 0.1)
    await page.mouse.click(end.x, end.y + 8)
    await deselect()
    check(await until(async () => (await playhead()) > info.end), 'the playhead did not move away')
    await snap('away')
    await showPanel(true)
    const row = threadRow(posted.id)
    check(await visible(row), 'the thread is not listed in the panel')
    await row.click()
    check(await until(async () => near(await playhead(), info.start, TICKS / 10)), `the playhead did not come back to the clips (${(await playhead()) / TICKS} s)`)
    const reselected = async () => {
      const now = await selection()
      return clipsOf(posted).every((clip) => now.includes(clip))
    }
    check(await until(reselected), `the commented clips are not selected again: ${JSON.stringify(await selection())}`)
    await snap('back', true)
    check(await until(async () => (await pin(posted.id).getAttribute('data-selected')) != null, 20), 'the mark is not drawn stronger')
  })

  let moment = null
  await step('6-edit-follows', ['H8'], "Trim the first clip's head, move the second to V2, move the first along V1, delete one, then the other, and undo", async () => {
    check(posted, 'no thread to follow')
    await showPanel(false)
    await page.keyboard.press('Escape')
    await deselect()
    const now = async () => threadOf(posted.id)
    const notes = []
    // A moment inside the first clip's head, from the ruler's menu (or the playhead and the panel's New).
    let info = await clipInfo(A)
    let spot = await rulerX(info.start / TICKS + 0.25)
    const before = new Set((await threads()).map((t) => t.id))
    const row = await contextRow(spot.x, spot.y + 8)
    if (row) await row.click()
    else {
      notes.push("the ruler's menu has no New Comment")
      await closeMenu()
      await page.mouse.click(spot.x, spot.y + 8)
      await deselect()
      await panelNew()
    }
    if (await until(async () => visible(composer), 20)) {
      await send('A beat inside the head.')
      await until(async () => (await threads()).some((t) => !before.has(t.id)), 30)
      moment = (await threads()).find((t) => !before.has(t.id) && !clipsOf(t).length) ?? null
    }
    await showPanel(false)
    check(moment, 'no moment thread could be made')
    const momentTime = (await threadOf(moment.id)).time
    // The head trimmed past the moment: the thread is at the clip's new start; the moment stays at its time.
    let box = await clipBox(A).boundingBox()
    const pps = (await rulerX(0)).pps
    await drag({ x: box.x + 2, y: box.y + box.height / 2 + 6 }, { x: box.x + 2 + ((momentTime - info.start) / TICKS + 0.2) * pps, y: box.y + box.height / 2 + 6 })
    check(await until(async () => (await clipInfo(A)).start > momentTime), `the head was not trimmed past the moment (it starts at ${(await clipInfo(A)).start / TICKS} s)`)
    info = await clipInfo(A)
    check(await until(async () => near((await now()).time, info.start, TICKS / 100)), `the thread is not at the trimmed clip's new start: ${(await now()).time / TICKS} s, the clip at ${info.start / TICKS} s`)
    const stayed = await threadOf(moment.id)
    check(stayed && !stayed.orphaned && near(stayed.time, momentTime, TICKS / 100), `the moment did not stay at its time: ${JSON.stringify(stayed)}`)
    await snap('trimmed')
    // The second clip to V2: a thread on it stays on it.
    const onBoth = clipsOf(await now()).includes(B)
    box = await clipBox(B).boundingBox()
    const v2 = await kit.getByTestId('film-track-Video 2').boundingBox()
    await drag({ x: box.x + box.width / 2, y: box.y + box.height / 2 + 6 }, { x: box.x + box.width / 2, y: v2.y + v2.height / 2 })
    check(await until(async () => (await clipInfo(B))?.trackName === 'Video 2'), `the second clip did not move to V2 (${(await clipInfo(B))?.trackName})`)
    if (onBoth) {
      check(await until(async () => clipsOf(await now()).includes(B) && !(await now()).orphaned), 'the thread lost the clip moved to V2')
      check(await until(async () => (await kit.locator(`[data-testid="film-clip-comment-${posted.id}-${B}"]`).count()) === 1, 20), 'the clip on V2 has no mark')
    }
    // The first clip along V1: the thread goes with it.
    box = await clipBox(A).boundingBox()
    await drag({ x: box.x + box.width / 2, y: box.y + box.height / 2 + 6 }, { x: box.x + box.width / 2 + 0.3 * pps, y: box.y + box.height / 2 + 6 })
    check(await until(async () => (await clipInfo(A)).start > info.start), 'the first clip did not move')
    info = await clipInfo(A)
    check(await until(async () => near((await now()).time, Math.min(info.start, (await clipInfo(B)).start), TICKS / 100)), `the thread did not follow the moved clip: ${(await now()).time / TICKS} s, the clip starts at ${info.start / TICKS} s`)
    await snap('moved', true)
    // One clip deleted: a thread on both stays on the other. Both deleted: it stays and has lost its place.
    await pressClip(A)
    await page.keyboard.press('Delete')
    check(await until(async () => (await clipInfo(A)) == null), 'the first clip was not deleted')
    const one = await now()
    if (onBoth) check(!one.orphaned && sameSet(clipsOf(one), [B]) && near(one.time, (await clipInfo(B)).start, TICKS / 100), `with one of its clips deleted the thread is not on the other: ${JSON.stringify(one)}`)
    else notes.push('the thread is on the first clip only (H1 held), so deleting it alone is all its clips')
    await pressClip(B)
    await page.keyboard.press('Delete')
    check(await until(async () => (await clipInfo(B)) == null), 'the second clip was not deleted')
    const gone = await now()
    await showPanel(true)
    await snap('deleted')
    check(gone?.orphaned === true, `with all its clips gone the thread is not marked as having lost its place: ${JSON.stringify(gone)}`)
    check(await until(async () => visible(kit.locator(`[data-testid="film-comments-panel-thread"][data-thread="${posted.id}"][data-orphaned]`)), 20), 'the panel does not show the thread as having lost its place')
    await showPanel(false)
    await app.focus().catch(() => undefined)
    await page.keyboard.press('ControlOrMeta+KeyZ')
    await until(async () => (await clipInfo(B)) != null, 30)
    await page.keyboard.press('ControlOrMeta+KeyZ')
    check(await until(async () => (await clipInfo(A)) != null && (await clipInfo(B)) != null && (await now())?.orphaned !== true), 'undo does not bring the clips and the thread back')
    check(await until(async () => visible(pin(posted.id)), 20), 'the ruler mark is not back after undo')
    if (notes.length) console.log(`  NOTE ${which} 6-edit-follows ${notes.join('; ')}`)
  })

  // Saved now (an edit saves itself; Cmd/Ctrl+S if it waits), for the next people to open.
  await app.focus().catch(() => undefined)
  await page.keyboard.press('ControlOrMeta+KeyS')
  await until(async () => (await page.evaluate(() => document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.()?.dirty)) === false, 60)
  const kept = (await threads()).map(({ id, anchor, resolved, orphaned }) => ({ id, anchor, resolved, orphaned }))

  await step('7-commenter', ['H9'], 'Reopen as a person who may only comment; press a clip, start a comment from its menu, send it', async () => {
    await openDocument('commenter')
    await pressClip(10)
    check(await until(async () => (await selection()).includes(10)), 'a person who may only comment cannot select a clip')
    const box = await clipBox(10).boundingBox()
    const row = await contextRow(box.x + box.width / 2, box.y + box.height / 2 + 6)
    await snap('menu')
    let missing = null
    if (row) await row.click()
    else {
      missing = "the clip's menu has no New Comment for a commenter"
      await closeMenu()
      await panelNew()
    }
    check(await until(async () => visible(composer), 30), missing ?? 'no comment field opened', missing ? 'missing' : 'fail')
    const before = (await threads()).length
    await send('A commenter asks about this shot.')
    const refused = kit.getByText(/may only comment|read-only|cannot change/i)
    const ok = await until(async () => (await threads()).length === before + 1, 40)
    await showPanel(false)
    await snap('posted', true)
    check(ok, (await visible(refused)) ? 'the comment was refused as an edit of a read-only document' : 'the comment was not posted')
    const mine = (await threads()).at(-1)
    check(clipsOf(mine).includes(10), `the commenter's thread is not on the clip: ${JSON.stringify(mine.anchor)}`)
    check(await until(async () => visible(pin(mine.id)), 30), "the commenter's thread has no mark")
    if (missing) throw new Check(missing, 'missing')
  })

  await step('8-reopen', ['H5', 'H8'], 'Reopen the saved project as its editor', async () => {
    await openDocument(null)
    const keptIds = new Set(kept.map((t) => t.id))
    const back = (await threads()).filter((t) => keptIds.has(t.id)).map(({ id, anchor, resolved, orphaned }) => ({ id, anchor, resolved, orphaned }))
    check(JSON.stringify(back) === JSON.stringify(kept), `the threads differ after reopening: ${JSON.stringify(back)} != ${JSON.stringify(kept)}`)
    if (posted) check(await until(async () => visible(pin(posted.id)), 30), 'the mark is not drawn after reopening')
    await snap('marks', true)
  })

  await step('9-entries', ['H3'], "Start New Comment from the panel, the shortcut, the clip's, the tracks', the ruler's and the Program monitor's menus", async () => {
    const entries = []
    await pressClip(10)
    // The panel's New.
    entries.push(['panel New', (await panelNew()) ? null : 'the panel has no New'])
    await cancelField()
    await showPanel(false)
    // The shortcut.
    await app.focus().catch(() => undefined)
    await page.keyboard.press(NEW_COMMENT_KEY)
    entries.push(['the shortcut', (await until(async () => visible(composer), 20)) ? null : `${NEW_COMMENT_KEY} does not start a comment`])
    await cancelField()
    await showPanel(false)
    // The clip's menu.
    let box = await clipBox(10).boundingBox()
    let row = await contextRow(box.x + box.width / 2, box.y + box.height / 2 + 6)
    await snap('menu', true)
    if (row) await row.click()
    entries.push(["the clip's menu", row && (await until(async () => visible(composer), 20)) ? null : "the clip's menu has no New Comment"])
    await closeMenu()
    await cancelField()
    await showPanel(false)
    // Empty track space (V3).
    const v3 = await kit.getByTestId('film-track-Video 3').boundingBox()
    row = await contextRow(box.x + box.width / 3, v3.y + v3.height / 2)
    if (row) await row.click()
    entries.push(["the tracks' menu", row && (await until(async () => visible(composer), 20)) ? null : "the empty tracks' menu has no New Comment"])
    await closeMenu()
    await cancelField()
    await showPanel(false)
    // The ruler.
    const spot = await rulerX(0.5)
    row = await contextRow(spot.x, spot.y + 8)
    if (row) await row.click()
    entries.push(["the ruler's menu", row && (await until(async () => visible(composer), 20)) ? null : "the ruler's menu has no New Comment"])
    await closeMenu()
    await cancelField()
    await showPanel(false)
    // The Program monitor's picture.
    box = await kit.getByTestId('film-program').boundingBox()
    row = await contextRow(box.x + box.width / 2, box.y + box.height / 2)
    if (row) await row.click()
    entries.push(["the Program monitor's menu", row && (await until(async () => visible(composer), 20)) ? null : "the Program monitor has no menu with New Comment"])
    await closeMenu()
    await cancelField()
    await showPanel(false)
    // A selection's button: Film has no running text to select.
    console.log(`  SKIP ${which} 9-entries the selection's button - Film has no text selection to put a button beside`)
    const failed = entries.filter(([, note]) => note)
    for (const [name, note] of entries) console.log(`  ${note ? 'FAIL' : 'PASS'} ${which} 9-entries ${name}${note ? ` - ${note}` : ''}`)
    check(!failed.length, failed.map(([, note]) => note).join('; '))
  })

  await step('10-nothing', ['H2'], "Nothing selected: New Comment at the playhead; then New Comment from the ruler's menu at another time", async () => {
    // 1.2 s (the playhead lands on the frame there, 00:00:01:04).
    const spot = await rulerX(1.2)
    await page.mouse.click(spot.x, spot.y + 8)
    await deselect()
    const time = await playhead()
    const before = new Set((await threads()).map((t) => t.id))
    check(await panelNew(), 'New Comment opens no field')
    const label = await fieldLabel()
    await snap('field', true)
    await send('A beat here.')
    check(await until(async () => (await threads()).some((t) => !before.has(t.id))), 'the comment was not posted')
    const made = (await threads()).find((t) => !before.has(t.id))
    check(!clipsOf(made).length && near(made.time, time, TICKS / 100), `the thread is not at the playhead: ${JSON.stringify(made)} for ${time / TICKS} s`)
    check(label && label.includes('00:00:01:'), `the field does not say the time (${JSON.stringify(label)})`)
    await showPanel(false)
    check(await until(async () => visible(pin(made.id)), 20), 'the moment has no mark on the ruler')
    // From the ruler's menu at another time: that time, not the playhead's.
    const other = await rulerX(1.5)
    const seen = new Set((await threads()).map((t) => t.id))
    const row = await contextRow(other.x, other.y + 8)
    if (!row) {
      await closeMenu()
      throw new Check("the ruler's menu has no New Comment", 'missing')
    }
    await row.click()
    check(await until(async () => visible(composer), 20), 'no comment field opened')
    check(await until(async () => visible(kit.getByTestId('film-comment-pending')), 20), 'the moment is not marked on the ruler while the comment is written')
    await snap('ruler')
    await send('And here.')
    check(await until(async () => (await threads()).some((t) => !seen.has(t.id))), 'the comment was not posted')
    const there = (await threads()).find((t) => !seen.has(t.id))
    check(!clipsOf(there).length && near(there.time / TICKS, 1.5, 0.08), `the thread is not at the time pressed on the ruler: ${there.time / TICKS} s`)
    // H5: a resolved thread's mark shows only while it is selected in the panel.
    await showPanel(true)
    await threadRow(there.id).click()
    const resolve = threadRow(there.id).locator('[data-testid$="-resolve"]').first()
    check(await until(async () => visible(resolve), 20), 'the selected thread has no Resolve button')
    await resolve.click()
    check(await until(async () => (await threadOf(there.id))?.resolved === true), 'the thread was not resolved')
    check(await until(async () => (await pin(there.id).getAttribute('data-resolved').catch(() => null)) != null, 20), "a resolved thread's mark does not show while it is selected")
    await threadRow(made.id).click()
    check(await until(async () => !(await visible(pin(there.id))), 20), "a resolved thread's mark shows while another thread is selected")
    await showPanel(false)
  })

  await step('11-keyboard', ['H10'], 'After sending, and after Escape in the field, the next key goes to the document', async () => {
    await deselect()
    const startComment = async () => {
      await panelNew()
      return until(async () => visible(composer), 20)
    }
    try {
      check(await startComment(), 'no comment field opened')
      await send('Check the keyboard.')
      await page.waitForTimeout(400)
      let was = await playhead()
      await page.keyboard.press('ArrowRight')
      check(await until(async () => (await playhead()) !== was, 15), 'after sending, Right Arrow does not reach the document')
      check(await startComment(), 'no comment field opened the second time')
      await page.keyboard.press('Escape')
      await page.waitForTimeout(300)
      was = await playhead()
      await page.keyboard.press('ArrowLeft')
      check(await until(async () => (await playhead()) !== was, 15), 'after Escape, Left Arrow does not reach the document')
    } catch (error) {
      if (error instanceof Check && !sdkKeyboardHome) throw new Check(`${error.message} (the installed @kition/base does not give the keyboard back; the unreleased one does)`, 'skip')
      throw error
    } finally {
      await showPanel(false)
    }
  })

  await step('12-viewer', ['H9', 'H5', 'H6'], 'Reopen as a person who may only view: see the marks, open a thread, no New', async () => {
    await app.focus().catch(() => undefined)
    await page.keyboard.press('ControlOrMeta+KeyS')
    await page.waitForTimeout(800)
    await openDocument('viewer')
    const shown = kit.locator('[data-testid^="film-comment-pin-"]')
    check(await until(async () => (await shown.count()) > 0, 30), 'a viewer sees no marks')
    const first = (await threads()).find((t) => !t.orphaned && !t.resolved && clipsOf(t).length)
    check(first, 'no thread to open')
    await pin(first.id).click()
    check(await until(async () => visible(besideOf(first.id)) || visible(panel), 20), 'pressing a mark shows no thread')
    await snap('thread', true)
    await page.keyboard.press('Escape')
    await showPanel(true)
    check(!(await visible(kit.getByTestId('film-comments-panel-new'))), 'a viewer has New in the panel')
    await showPanel(false)
    await app.focus().catch(() => undefined)
    await page.keyboard.press(NEW_COMMENT_KEY)
    await page.waitForTimeout(500)
    check(!(await visible(composer)), 'the shortcut starts a comment for a viewer')
  })
} finally {
  await browser.close()
  await server.close()
}
if (record) writeFileSync(join(record, 'result.json'), `${JSON.stringify({ kit: 'film', browser: which, commit, steps, ...(errors.length ? { errors } : {}) }, null, 2)}\n`)
if (errors.length) console.log(`FAIL ${which} page errors - ${errors.join('; ')}`)
const failed = steps.filter((s) => s.status !== 'pass' && s.status !== 'skip')
console.log(`${which}: comments by hand ${failed.length ? `${failed.length} steps not passing` : 'passed'}`)
if (!record && (failed.length || errors.length)) process.exit(1)
