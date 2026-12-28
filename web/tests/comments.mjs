// Comments on a project, through the development host: node tests/comments.mjs [chromium|webkit].
// The person selects a clip and starts a thread from the frame's comments panel: the thread is on
// the clip, and its pin sits on the Timeline's ruler at the clip's start; a reply; resolve dims the
// pin; a thread at the playhead with nothing selected; pressing a pin selects the thread's clip;
// the thread deleted takes its pin away. Comments are not markers: the sequence's markers stay.
// Needs the engine built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } })
page.setDefaultTimeout(10000)
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
// The agent's steps: it speaks seconds (`times: 'seconds'`), as Kition's tools speak for it.
const ai = (steps) => page.evaluate(async (steps) => window.devHost.connection().ai.run(steps, false, { times: 'seconds' }), steps)
const inspect = async () => {
  const answer = await page.evaluate(async () => (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })())
  return answer.details ?? answer
}
const threads = async () => (await ai([{ command: 'comment.list', params: {} }])).completed[0].result.threads
const selected = async () => (await inspect()).sequence.selection ?? []
const panel = () => kit.locator('[data-testid$="-comments-panel"]').first()
const testId = (suffix) => kit.locator(`[data-testid$="-comments-panel-${suffix}"]`).first()
async function openPanel() {
  if ((await panel().count()) === 0) await kit.locator('[data-testid$="-comments"]').first().click()
  return until(async () => (await panel().count()) === 1)
}
async function newThread(text) {
  const start = (await testId('new').count()) ? testId('new') : testId('empty-new')
  await start.click()
  const input = testId('composer-input')
  if (!(await until(async () => (await input.count()) === 1))) return false
  await input.fill(text)
  await testId('composer-send').click()
  return true
}

try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90_000 })
  await kit.getByTestId('film-clip-10').waitFor({ timeout: 60_000 })
  const markersBefore = JSON.stringify((await inspect()).sequence.markers ?? [])

  // On the selected clip.
  await kit.getByTestId('film-clip-10').click()
  step('the clip is selected', await until(async () => (await selected()).includes(10)))
  step('the comments panel opens', await openPanel())
  step('a new thread asks for its text', await newThread('Hold this shot longer?'))
  step('the engine holds the thread', await until(async () => (await threads()).length === 1))
  let [thread] = await threads()
  step('on the clip', thread.clip === 'clip:10' && thread.anchor.ids?.length === 1 && thread.anchor.ids[0] === 'clip:10' && !thread.orphaned, JSON.stringify(thread))
  step('with its text', thread.comments[0]?.body === 'Hold this shot longer?', JSON.stringify(thread.comments))
  const pin = () => kit.getByTestId(`film-comment-pin-${thread.id}`)
  step('its pin is on the ruler', await until(async () => (await pin().count()) === 1))

  // A reply.
  await kit.locator('[data-testid$="-comments-panel-thread-body"]').first().click()
  const reply = kit.locator('[data-testid$="-comments-panel-thread-reply-input"]').first()
  if (await until(async () => (await reply.count()) === 1)) {
    await reply.fill('Two more seconds.')
    await kit.locator('[data-testid$="-comments-panel-thread-reply-send"]').first().click()
  }
  step('the reply is in the thread', await until(async () => (await threads())[0]?.comments[1]?.body === 'Two more seconds.'))

  // Resolve dims the pin.
  await ai([{ command: 'comment.resolve', params: { id: thread.id } }])
  step('resolved, the pin is dimmed', await until(async () => (await pin().getAttribute('data-resolved')) != null))
  await ai([{ command: 'comment.resolve', params: { id: thread.id, resolved: false } }])

  // At the playhead, nothing selected: the person moves the playhead on the ruler and deselects.
  const ruler = await kit.getByTestId('film-ruler').boundingBox()
  await page.mouse.click(ruler.x + Math.min(160, ruler.width / 2), ruler.y + ruler.height / 2)
  await kit.getByTestId('film-menu-Edit').click()
  await kit.locator('[role="menu"] [data-kit-ui-id$="edit.deselectAll"]').first().click()
  step('nothing is selected', await until(async () => (await selected()).length === 0), JSON.stringify(await selected()))
  step('a second thread at the playhead', await newThread('A beat here'))
  step('the engine holds both', await until(async () => (await threads()).length === 2))
  const atTime = (await threads()).find((each) => each.id !== thread.id)
  step('at a time of the sequence', atTime && atTime.clip === undefined && typeof atTime.time === 'number' && atTime.anchor.time === atTime.time, JSON.stringify(atTime))
  step('its pin is on the ruler', await until(async () => (await kit.getByTestId(`film-comment-pin-${atTime.id}`).count()) === 1))

  // Pressing the clip's pin selects the clip.
  await pin().click()
  step('pressing a pin goes to its clip', await until(async () => (await selected()).includes(10)))
  step('comments are no markers', JSON.stringify((await inspect()).sequence.markers ?? []) === markersBefore)

  // Deleted by the person: the pin goes.
  await page.frames().find((frame) => frame.url().includes('index.html')).evaluate((id) => window.filmPreview.run('comment.delete', { id }), thread.id)
  step('a thread deleted takes its pin away', await until(async () => (await pin().count()) === 0))
  ;[thread] = await threads()
  step('the other stays', thread?.id === atTime.id)

  // Two threads from an agent, at the same moment without a label.
  const moment = { page: atTime.anchor.page, time: 1.5 }
  const bodies = ['Check this cut', 'Start the music here']
  for (const body of bodies) await ai([{ command: 'comment.add', params: { anchor: moment, body } }])
  const pair = (await threads()).filter((each) => bodies.includes(each.comments[0]?.body))
  step('both threads have the same unnamed moment', pair.length === 2 && pair.every((each) => !each.anchor.label && each.time === moment.time))
  await openPanel()
  for (const each of pair) {
    const label = panel().locator(`[data-thread="${each.id}"] .kui-comment-anchor-label`)
    step('the panel shows the timecode', await until(async () => (await label.textContent()).replaceAll(';', ':').includes('00:00:01')))
  }
  // The whole sequence in view: the panel beside the Timeline left less room for it.
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('\\')
  const shared = kit.locator(pair.map((each) => `[data-testid="film-comment-pin-${each.id}"]`).join(','))
  step('one ruler pin for both threads', await until(async () => (await shared.count()) === 1))
  await shared.click()
  const beside = kit.getByTestId(`${await shared.getAttribute('data-testid')}-popover`)
  step('the pin shows both threads', await until(async () => {
    const text = await beside.textContent()
    return bodies.every((body) => text.includes(body))
  }))
  step('no page errors', errors.length === 0, errors.join(' | '))
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)
