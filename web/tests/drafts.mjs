// An agent's draft and a restored version in the editor (Kit UI protocol sections 7d and 7m),
// through the development host with `?kdm-state=1&checkpoints=1`: node tests/drafts.mjs [chromium|webkit]
// - the person adds a marker (Markers ▸ Add Marker); an agent's draft adds a marker of its own; the
//   draft's comparison lists it and the document does not show it; the person adds another marker
//   meanwhile; the draft is accepted: the Markers panel lists all three;
// - one Undo (the editor's Undo button) takes back the draft's marker only, Redo brings it back;
// - a checkpoint of the saved film, a marker added after it, the checkpoint restored through the
//   host: the markers are the checkpoint's; one Undo brings the later marker back.
import assert from 'node:assert/strict'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } })
// The editor's autosave off: this test saves with the top bar's Save and reads the saved version.
await page.addInitScript(() => window.localStorage.setItem('kit.film.autosave', 'off'))
const kit = page.frameLocator('#kit')
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
const until = async (check, message) => {
  for (let n = 0; n < 300; n += 1) {
    if (await check().catch(() => false)) return
    await page.waitForTimeout(100)
  }
  assert.fail(message)
}
const path = 'films/Sample.kfilm'
const T = 254_016_000_000 // ticks per second
const editor = () => page.frames().find((candidate) => candidate.url().includes('index.html'))
/** The open sequence's markers as the editor's inspect answer lists them: `name@start`, by time. */
const markers = async () => {
  const details = (await page.evaluate(async () => (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })())).details
  return (details.sequence?.markers ?? []).map((marker) => `${marker.name}@${marker.start}`).sort()
}
const named = async (name) => (await markers()).some((each) => each.startsWith(`${name}@`))
/** The agent runs `steps` in its draft. */
const inDraft = (steps) => page.evaluate(async (list) => window.devHost.connection().ai.run(list, false, { draft: true, times: 'seconds' }), steps)
/** The person adds a marker at `seconds` with Markers ▸ Add Marker (the playhead put there first). */
const addMarker = async (seconds) => {
  const before = (await markers()).length
  await editor().evaluate(async (time) => window.filmPreview.run('playhead.set', { time }), Math.round(seconds * T))
  await kit.getByTestId('film-menu-Markers').click()
  await kit.getByTestId('film-cmd-marker.add').click()
  await until(async () => (await markers()).length === before + 1, `the person's marker at ${seconds} s shows`)
}
/** The Markers panel's rows, as the editor draws them. */
const rows = () => kit.locator('[data-testid^="film-markers-row-"]').allTextContents()
const press = async (testId) => {
  await until(() => kit.getByTestId(testId).isEnabled(), `${testId} is enabled`)
  await kit.getByTestId(testId).click()
}
// The person's Undo and Redo are Edit ▸ Undo and Redo (the top bar no longer holds them).
const history = async (command) => {
  await until(async () => {
    await kit.getByTestId('film-menu-Edit').click()
    if (await kit.getByTestId(`film-cmd-${command}`).isEnabled({ timeout: 2000 })) return true
    await page.keyboard.press('Escape')
    return false
  }, `${command} is enabled`)
  await kit.getByTestId(`film-cmd-${command}`).click()
}
const version = () => page.evaluate((name) => window.devHost.files.get(name)?.version ?? 0, path)
let failures = 0
let step = 'opening'

try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&kdm-state=1&checkpoints=1`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90_000 })
  await kit.getByTestId('film-clip-10').waitFor({ timeout: 60_000 })
  const start = await markers()

  step = '(a) the draft accepted'
  // (a) The person adds a marker; the agent's draft adds one of its own and is compared.
  await addMarker(0.5)
  const first = await markers()
  // The agent's marker.add names its sequence and start (playhead.set is the editor's command).
  const sequence = await page.evaluate(async () => {
    const read = (await (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })()).details
    return `sequence:${read.project.activeSequence}`
  })
  await inDraft([{ command: 'marker.add', params: { sequence, start: 0, name: 'From the draft' } }])
  const comparison = await page.evaluate(async () => window.devHost.connection().draft.compare())
  assert.ok(comparison.summary.created.length >= 1, `the comparison lists the draft's marker: ${JSON.stringify(comparison.summary)}`)
  assert.deepEqual(await markers(), first, 'comparing changes nothing in the document')
  // The person adds another marker meanwhile, then accepts the draft (the host passes the agent's origin).
  await addMarker(1.5)
  const mine = await markers()
  const merged = await page.evaluate(() => window.devHost.connection().draft.merge({ kind: 'agent', principal: 'agent:test' }))
  assert.equal(merged.merged, true, 'the draft merged')
  await until(() => named('From the draft'), 'the merged marker shows')
  const all = await markers()
  assert.equal(all.length, mine.length + 1, 'one marker from the draft')
  for (const each of mine) assert.ok(all.includes(each), `the person's marker ${each} stays`)
  await kit.getByTestId('film-menu-Window').click()
  await kit.locator('[data-testid="film-cmd-window.panel.Markers"], [data-testid="film-control-window.panel.Markers"]').first().click()
  await until(async () => (await rows()).some((row) => row.includes('From the draft')) && (await rows()).length === all.length, `the Markers panel lists every marker (${JSON.stringify(await rows())})`)
  console.log(`PASS ${which}: a draft accepted over the person's edits keeps both`)

  step = '(b) Undo and Redo'
  // (b) One Undo takes back the draft's marker only; Redo brings it back.
  await history('edit.undo')
  await until(async () => !(await named('From the draft')), 'Undo takes the draft back')
  assert.deepEqual(await markers(), mine, 'the person\'s markers stay')
  await history('edit.redo')
  await until(() => named('From the draft'), 'Redo brings the draft back')
  assert.deepEqual(await markers(), all)
  console.log(`PASS ${which}: one Undo takes back the draft only, Redo brings it back`)

  step = '(d) the checkpoint restored'
  // (d) A checkpoint of the saved film; a marker after it; the checkpoint restored; Undo.
  const saved = await version()
  await kit.getByTestId('film-save').click()
  await until(async () => (await version()) > saved, 'saved')
  await until(() => page.evaluate((name) => window.devHost.history.kdmState(name) !== null, path), 'the KDM state is stored with the save')
  const checkpoint = await page.evaluate(() => window.devHost.recordCheckpoint({ origin: 'save' }))
  assert.ok(checkpoint?.id, 'a checkpoint is recorded')
  await addMarker(2)
  const later = await markers()
  await page.evaluate((id) => window.devHost.restoreCheckpoint(id), checkpoint.id)
  await until(async () => JSON.stringify(await markers()) === JSON.stringify(all), 'the restore gives back the checkpoint\'s markers')
  await history('edit.undo')
  await until(async () => JSON.stringify(await markers()) === JSON.stringify(later), 'Undo takes the restore back')
  assert.notDeepEqual(later, start)
  console.log(`PASS ${which}: a restored version is one step of the person's Undo`)
  assert.deepEqual(errors, [], 'no page errors')
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} at ${step}: ${error instanceof Error ? error.message.split('\n').slice(0, 4).join(' | ') : String(error)}`)
} finally {
  if (errors.length) console.log(`page errors:\n${errors.slice(0, 8).join('\n')}`)
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)
