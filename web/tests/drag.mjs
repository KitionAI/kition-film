// Drags on the Timeline show what their release does: node tests/drag.mjs [chromium|webkit].
// - an edge dragged past the end of its media stays there while it is held, and the release changes
//   nothing (before, the clip grew under the pointer and jumped back);
// - an edge with media to spare follows the pointer and stops where the media stops, drawn and
//   released alike, its linked sound with it, one undo step.
// Each step asserts the engine's state and what is on screen.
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
const mod = process.platform === 'darwin' ? 'Meta' : 'Control'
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
  const message = async () => ((await kit.getByTestId('film-message').textContent({ timeout: 300 }).catch(() => '')) ?? '').trim()
  const undo = async () => {
    await kit.locator('.kui-app').focus()
    await page.keyboard.press(`${mod}+z`)
  }
  const box = (testId) => kit.getByTestId(testId).boundingBox()
  /** A pointer drag in steps; `hold` runs before the release. */
  const drag = async (from, to, hold = async () => undefined, steps = 12) => {
    await page.mouse.move(from.x, from.y)
    await page.mouse.down()
    for (let i = 1; i <= steps; i += 1) {
      await page.mouse.move(from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps)
      await page.waitForTimeout(30)
    }
    await page.waitForTimeout(200)
    await hold()
    await page.mouse.up()
  }
  const video = async () => (await sequence()).video[0].items[0]
  const sound = async () => (await sequence()).audio[0].items[0]
  const soundId = (await sound()).clip
  const near = (a, b) => Math.abs(a - b) <= 1.5
  /** The Out edge of V1's clip, just inside it, away from the fade handles at its top. */
  const outEdge = async () => {
    const clip = await box('film-clip-10')
    return { x: clip.x + clip.width - 2, y: clip.y + clip.height * 0.6 }
  }

  // The Timeline has fitted the sequence: its zoom moves no more.
  let width = 0
  assert.ok(await until(async () => width === (width = (await box('film-clip-10')).width)), 'the zoom has settled')

  // ---- The clip uses its media to the last frame (and runs two milliseconds past it, 48 frames at
  // 23.976 a second of a two second file): its Out has nowhere to go.
  const whole = await box('film-clip-10')
  const full = (await video()).duration
  let steps = await undoSteps()
  let held = null
  let edge = await outEdge()
  await drag(edge, { x: edge.x + 90, y: edge.y }, async () => {
    held = await box('film-clip-10')
  })
  assert.ok(near(held.width, whole.width), `held past the end of its media the clip is drawn as long as it is: ${held.width} for ${whole.width}`)
  await page.waitForTimeout(300)
  assert.equal((await video()).duration, full, 'the release leaves it as long')
  assert.equal(await undoSteps(), steps, 'and is no edit')

  // ---- Trimmed in first, it has media to spare: dragged far past it, it stops at the media's end.
  edge = await outEdge()
  await drag(edge, { x: edge.x - 80, y: edge.y }, async () => {
    held = await box('film-clip-10')
  })
  assert.ok(await until(async () => (await video()).duration < full), `the Out trims in (${await message()})`)
  const trimmed = await box('film-clip-10')
  assert.ok(near(held.width, trimmed.width), `what was drawn is what the release left: ${held.width}, ${trimmed.width}`)
  steps = await undoSteps()
  let heldSound = null
  edge = await outEdge()
  await drag(edge, { x: edge.x + 200, y: edge.y }, async () => {
    held = await box('film-clip-10')
    heldSound = await box(`film-clip-${soundId}`)
  })
  assert.ok(near(held.width, whole.width), `it stops at the end of its media while the pointer goes on: ${held.width} for ${whole.width}`)
  assert.ok(near(heldSound.width, whole.width), `its linked sound with it: ${heldSound.width}`)
  const frameTicks = full / 48
  assert.ok(await until(async () => full - (await video()).duration < frameTicks / 4), `and the release puts it there: ${(await video()).duration} for ${full} (${await message()})`)
  assert.equal(await undoSteps(), steps + 1, 'one undo step')
  await undo()
  assert.ok(await until(async () => full - (await video()).duration > frameTicks), 'one undo takes it back')

  assert.deepEqual(errors, [], 'no page errors')
  console.log(`drag ${which}: ok`)
} finally {
  await browser.close()
  await server.close()
}
