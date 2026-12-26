// The pictures on video clips and the sound of a scrub: node tests/thumbnails.mjs [chromium|webkit].
// - Timeline Display Settings: Video Head and Tail Thumbnails draws a second picture at the clip's
//   end, Continuous Video Thumbnails a strip along it, each picture a later frame; the head alone again;
// - while a play runs no picture is asked of the engine, though the strip has some to load, and the
//   playhead moves on; after the stop the strip fills;
// - a scrub of the ruler sounds short grains, one after another; with Shift+S (audio during
//   scrubbing off) it is silent, and with Shift+S again it sounds.
// The page's messages to the engine and the sounds it starts are counted from outside the editor.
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
await page.addInitScript(() => {
  window.localStorage.setItem('kit.film.autosave', 'off')
  window.asked = []
  const post = Worker.prototype.postMessage
  Worker.prototype.postMessage = function (...args) {
    try {
      const text = JSON.stringify(args[0])
      for (const name of ['itemFrame', 'itemPeaks']) if (text.includes(`"${name}"`)) window.asked.push(name)
    } catch {
      // Not plain data: not one of these reads.
    }
    return post.apply(this, args)
  }
  // The length of every sound started, in seconds.
  window.sounds = []
  const start = AudioBufferSourceNode.prototype.start
  AudioBufferSourceNode.prototype.start = function (...args) {
    window.sounds.push(this.buffer?.duration ?? 0)
    return start.apply(this, args)
  }
})
const until = async (check, tries = 100) => {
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
  const clip = kit.getByTestId('film-clip-10')
  await clip.waitFor({ timeout: 60_000 })
  const frame = page.frames().find((candidate) => candidate.url().includes('index.html'))
  const sequence = async () => (await page.evaluate(() => (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })())).details.sequence
  const choose = async (testId) => {
    await kit.getByTestId('film-timeline-settings').click()
    await kit.getByTestId(testId).click()
    await page.keyboard.press('Escape')
  }
  /** The clip's pictures after its head's: the frame of each, and how many are drawn. */
  const tiles = () => clip.getByTestId('film-clip-tile').evaluateAll((all) => ({ frames: all.map((each) => Number(each.dataset.frame)), lefts: all.map((each) => each.offsetLeft), drawn: all.filter((each) => each.dataset.drawn).length }))
  const full = async () => {
    const now = await tiles()
    return now.frames.length > 0 && now.drawn === now.frames.length
  }

  // ---- Which pictures a clip shows.
  assert.ok(await until(async () => (await clip.getByTestId('film-clip-thumbnail').count()) === 1), 'the clip shows its first frame')
  assert.equal((await tiles()).frames.length, 0, 'and no other')
  await choose('film-timeline-thumbnails-head-and-tail')
  assert.ok(await until(full), 'head and tail: the last frame is drawn too')
  const tail = await tiles()
  assert.equal(tail.frames.length, 1)
  const box = await clip.boundingBox()
  assert.ok(tail.lefts[0] > box.width / 2, `at the clip's end: ${tail.lefts[0]} of ${box.width}`)

  // ---- A strip asks for nothing while a play runs.
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Home')
  assert.ok(await until(async () => (await sequence()).playhead === 0), 'the playhead is at the start')
  // The sample is two seconds long: looped, so the play outlasts what is measured.
  await kit.getByTestId('film-program-settings').click()
  await kit.getByTestId('film-program-settings-loop').click()
  await page.keyboard.press('Escape')
  const time = async () => (await kit.getByTestId('film-timecode').innerText()).trim()
  const rest = await time()
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Space')
  assert.ok(await until(async () => (await time()) !== rest, 50), 'the play runs')
  await choose('film-timeline-thumbnails-continuous')
  assert.ok(await until(async () => (await tiles()).frames.length > 2), 'the strip is laid out')
  await page.waitForTimeout(100)
  await frame.evaluate(() => (window.asked.length = 0))
  const from = await time()
  await page.waitForTimeout(500)
  const playing = { asked: await frame.evaluate(() => [...window.asked]), at: await time() }
  assert.notEqual(playing.at, from, 'the play goes on')
  assert.deepEqual(playing.asked, [], 'no picture and no waveform is read while it does')
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Space')
  assert.ok(await until(full), `after the stop the strip fills: ${JSON.stringify(await tiles())}`)
  const strip = await tiles()
  assert.ok(strip.frames.every((each, index) => index === 0 || each > strip.frames[index - 1]), `each picture is a later frame: ${strip.frames}`)
  assert.ok(strip.lefts.every((each, index) => index === 0 || each > strip.lefts[index - 1]), 'to the right of the one before')
  await choose('film-timeline-thumbnails-head')
  assert.ok(await until(async () => (await tiles()).frames.length === 0), 'the head alone again')

  // ---- A scrub is heard.
  const ruler = await kit.getByTestId('film-ruler').boundingBox()
  const y = ruler.y + ruler.height * 0.75
  const span = await clip.boundingBox()
  /** The sounds a drag along the ruler starts. */
  const scrub = async () => {
    await frame.evaluate(() => (window.sounds.length = 0))
    await page.mouse.move(span.x + span.width * 0.1, y)
    await page.mouse.down()
    for (let i = 1; i <= 25; i += 1) {
      await page.mouse.move(span.x + span.width * (0.1 + (0.7 * i) / 25), y)
      await page.waitForTimeout(40)
    }
    await page.waitForTimeout(300)
    await page.mouse.up()
    await page.waitForTimeout(500)
    return frame.evaluate(() => [...window.sounds])
  }
  const heard = await scrub()
  assert.ok(heard.length >= 3, `the scrub sounds as it moves: ${heard.length} grains`)
  assert.ok(heard.every((seconds) => Math.abs(seconds - 0.08) < 0.001), `each a short one: ${heard}`)
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Shift+S')
  await page.waitForTimeout(300)
  assert.deepEqual(await scrub(), [], 'silent with audio during scrubbing off')
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Shift+S')
  await page.waitForTimeout(300)
  assert.ok((await scrub()).length >= 3, 'and heard again with it on')

  assert.deepEqual(errors, [], 'no page errors')
  console.log(`thumbnails ${which}: ok`)
} finally {
  await browser.close()
  await server.close()
}
