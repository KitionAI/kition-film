// A click and a marquee on the Timeline are shown before the engine has answered:
// node tests/select.mjs [chromium|webkit].
// The page's messages to the engine's worker are held back, so nothing the engine says can be what
// draws the selection: a click draws the clip and its linked sound selected, a click on empty track
// space draws nothing selected, a marquee draws what it caught. Then the messages go: the engine's
// selection is the one that was drawn, and there is no undo step.
import assert from 'node:assert/strict'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } })
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
// Every worker's incoming messages can be held, in order, and let go.
await page.addInitScript(() => {
  const post = Worker.prototype.postMessage
  let held = null
  Worker.prototype.postMessage = function (...args) {
    if (held) held.push(() => post.apply(this, args))
    else post.apply(this, args)
  }
  window.holdEngine = () => {
    held ??= []
  }
  window.releaseEngine = () => {
    const waiting = held ?? []
    held = null
    for (const send of waiting) send()
    return waiting.length
  }
})
const until = async (check, tries = 60) => {
  for (let attempt = 0; attempt < tries; attempt += 1) {
    if (await check()) return true
    await page.waitForTimeout(100)
  }
  return false
}
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90_000 })
  const kit = page.frameLocator('#kit')
  await kit.getByTestId('film-clip-10').waitFor({ timeout: 60_000 })
  const frame = page.frames().find((candidate) => candidate.url().includes('index.html'))
  const sequence = async () => (await page.evaluate(() => (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })())).details.sequence
  const undoSteps = async () => (await frame.evaluate(() => window.filmPreview.history()))?.undo?.length ?? 0
  const box = (testId) => kit.getByTestId(testId).boundingBox()
  const soundId = (await sequence()).audio[0].items[0].clip
  const both = [10, soundId].sort((a, b) => a - b)
  /** The ids of the clips drawn selected. */
  const drawn = async () => (await kit.locator('.film-clip[data-selected]').evaluateAll((clips) => clips.map((clip) => Number(clip.dataset.testid.replace('film-clip-', ''))))).sort((a, b) => a - b)
  const engine = async () => [...((await sequence()).selection ?? [])].sort((a, b) => a - b)
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
  /** Runs `act` with the engine out of reach: `want` is drawn all the same, and is the engine's once it answers. */
  const shownFirst = async (what, act, want) => {
    const before = await engine()
    assert.ok(!same(before, want), `${what}: something else is selected before`)
    await frame.evaluate(() => window.holdEngine())
    try {
      await act()
      assert.ok(await until(async () => same(await drawn(), want), 20), `${what} is drawn before the engine hears of it: ${JSON.stringify(await drawn())}`)
      assert.deepEqual(await engine(), before, `${what}: the engine has not answered yet`)
    } finally {
      assert.ok((await frame.evaluate(() => window.releaseEngine())) > 0, `${what}: the engine was asked`)
    }
    assert.ok(await until(async () => same(await engine(), want)), `${what} is the engine's selection: ${JSON.stringify(await engine())}`)
    await page.waitForTimeout(200)
    assert.deepEqual(await drawn(), want, `${what} stays drawn`)
  }

  const clip = await box('film-clip-10')
  const middle = { x: clip.x + clip.width * 0.5, y: clip.y + clip.height * 0.7 }
  const lane = await box('film-track-Video 2')
  const empty = { x: clip.x + clip.width * 0.7, y: lane.y + lane.height / 2 }
  const steps = await undoSteps()
  // From nothing selected.
  await page.mouse.click(empty.x, empty.y)
  assert.ok(await until(async () => (await engine()).length === 0 && (await drawn()).length === 0), 'nothing is selected')

  await shownFirst('a click', () => page.mouse.click(middle.x, middle.y), both)
  await shownFirst('a click on empty track space', () => page.mouse.click(empty.x, empty.y), [])
  await shownFirst('a marquee', async () => {
    await page.mouse.move(empty.x, empty.y)
    await page.mouse.down()
    for (let i = 1; i <= 8; i += 1) await page.mouse.move(empty.x + (i * 60) / 8, empty.y + ((middle.y - empty.y) * i) / 8)
    await page.mouse.up()
  }, both)
  assert.equal(await undoSteps(), steps, 'a selection is no undo step')

  assert.deepEqual(errors, [], 'no page errors')
  console.log(`select ${which}: ok`)
} finally {
  await browser.close()
  await server.close()
}
