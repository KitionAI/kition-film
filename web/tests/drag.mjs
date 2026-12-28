// Drags on the Timeline show what their release does: node tests/drag.mjs [chromium|webkit].
// - an edge dragged past the end of its media stays there while it is held, and the release changes
//   nothing (before, the clip grew under the pointer and jumped back);
// - an edge with media to spare follows the pointer and stops where the media stops, drawn and
//   released alike, its linked sound with it, one undo step;
// - Escape drops a drag: nothing is sent, the release does nothing, and what the drag had already
//   done (the playhead's place, an audio level) is put back;
// - a clip dropped above the top video track goes on a new track, its sound on a new audio track,
//   shown while it is held; one undo takes the move and the tracks back.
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
  // To the media's own end, exactly: the media is two seconds long, two milliseconds short of the
  // 48 frames the clip had.
  const mediaEnd = 2 * ((await sequence()).ticksPerSecond ?? 254_016_000_000)
  assert.ok(await until(async () => (await video()).duration === mediaEnd), `and the release puts it at the media's end: ${(await video()).duration} for ${mediaEnd} (${await message()})`)
  assert.equal(await undoSteps(), steps + 1, 'one undo step')
  await undo()
  assert.ok(await until(async () => full - (await video()).duration > frameTicks), 'one undo takes it back')

  // A drag held near the Timeline's right edge scrolls it, a step on every frame it is held: the drag
  // above left it scrolled by as many steps as this machine drew, the start of the clips and the
  // playhead out of view. The whole sequence is put in view again, so each press below is on the tracks.
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('\\')
  let seen = ''
  assert.ok(
    await until(async () => {
      const clip = await box('film-clip-10')
      const settled = seen === JSON.stringify(clip)
      seen = JSON.stringify(clip)
      return settled && near(clip.x, (await box('film-track-Video 1')).x)
    }),
    'the whole sequence is in view again',
  )

  // ---- Escape drops a move: the clip is drawn back in its place at once, and the release sends nothing.
  const shape = async () => JSON.stringify([(await sequence()).video, (await sequence()).audio])
  const middle = async () => {
    const clip = await box('film-clip-10')
    return { x: clip.x + clip.width * 0.5, y: clip.y + clip.height * 0.7 }
  }
  let before = await shape()
  steps = await undoSteps()
  let at = await middle()
  const place = await box('film-clip-10')
  await drag(at, { x: at.x + 120, y: at.y }, async () => {
    assert.ok((await box('film-clip-10')).x > place.x + 60, 'the clip follows the pointer')
    await page.keyboard.press('Escape')
    assert.ok(await until(async () => near((await box('film-clip-10')).x, place.x)), 'Escape puts it back while the button is still down')
    await page.mouse.move(at.x + 160, at.y)
    assert.ok(near((await box('film-clip-10')).x, place.x), 'and the drag is over: it follows no more')
  })
  await page.waitForTimeout(300)
  assert.equal(await shape(), before, 'the release moves nothing')
  assert.equal(await undoSteps(), steps, 'no undo step')

  // ---- Escape puts the playhead back where the drag of its line took it.
  await kit.locator('.kui-app').focus()
  await page.keyboard.press('Home')
  assert.ok(await until(async () => (await sequence()).playhead === 0), 'the playhead is at the start')
  const line = await box('film-playhead-line')
  const lane = await box('film-track-Video 2')
  at = { x: line.x + line.width / 2, y: lane.y + lane.height / 2 }
  await drag(at, { x: at.x + 150, y: at.y }, async () => {
    assert.ok(await until(async () => (await box('film-playhead-line')).x > line.x + 60), 'the playhead follows the pointer')
    await page.keyboard.press('Escape')
  })
  await page.waitForTimeout(400)
  assert.equal((await sequence()).playhead, 0, 'Escape puts the playhead back')

  // ---- Escape takes back the level a Volume line drag had set.
  await kit.getByTestId('film-timeline-settings').click()
  await kit.getByTestId('film-timeline-expand-all').click()
  await page.keyboard.press('Escape')
  assert.ok(await until(async () => (await box('film-track-Audio 1')).height >= 60), 'the audio tracks are expanded')
  const level = async () => (await sound()).effects.find((effect) => effect.effect === 'volume').params.level.value
  const quiet = await level()
  steps = await undoSteps()
  const band = await kit.getByTestId(`film-clip-volume-${soundId}`).boundingBox()
  const [, lineY] = (await kit.getByTestId(`film-clip-volume-${soundId}`).locator('.film-clip-volume-line').getAttribute('points')).split(' ')[0].split(',').map(Number)
  at = { x: band.x + band.width * 0.4, y: band.y + lineY }
  await drag(at, { x: at.x, y: at.y + 10 }, async () => {
    assert.ok(await until(async () => (await level()) < quiet - 1), `the level follows the drag: ${await level()}`)
    await page.keyboard.press('Escape')
  })
  assert.ok(await until(async () => (await level()) === quiet), `Escape puts the level back: ${await level()} for ${quiet} (${await message()})`)
  assert.equal(await undoSteps(), steps, 'and leaves no undo step')

  // ---- Dropped above the top video track: a new track for the clip and one for its sound, one undo step.
  const tracks = async () => [(await sequence()).video.length, (await sequence()).audio.length]
  const [videos, audios] = await tracks()
  before = await shape()
  steps = await undoSteps()
  at = await middle()
  const top = await box('film-timeline-video')
  const topLane = await box(`film-track-Video ${videos}`)
  const above = Math.min(topLane.y, top.y) - 12
  let shown = 0
  await drag(at, { x: at.x + 40, y: above }, async () => {
    shown = (await kit.getByTestId('film-timeline-new-track-10').count()) + (await kit.getByTestId(`film-timeline-new-track-${soundId}`).count())
  })
  assert.equal(shown, 2, 'the new tracks are shown while the clip is held there')
  assert.ok(await until(async () => (await tracks())[0] === videos + 1), `the drop adds a video track (${await message()})`)
  assert.deepEqual(await tracks(), [videos + 1, audios + 1], 'and one for the sound')
  assert.equal((await sequence()).video[videos].items[0]?.clip, 10, 'the clip is on the new top track')
  assert.equal((await sequence()).audio[audios].items[0]?.clip, soundId, 'its sound on the new bottom one')
  assert.equal(await undoSteps(), steps + 1, 'one undo step')
  await undo()
  assert.ok(await until(async () => (await shape()) === before), 'one undo takes the move and the tracks back')

  assert.deepEqual(errors, [], 'no page errors')
  console.log(`drag ${which}: ok`)
} finally {
  await browser.close()
  await server.close()
}
