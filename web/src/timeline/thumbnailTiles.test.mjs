// The pictures along a video clip (`thumbnailTiles.ts`): where they lie, which frames they show, and
// what a zoom or a drag under way does with them; and the caches and the queue that serve them.
import test from 'node:test'
import assert from 'node:assert/strict'
import { headCut, sourceFrame, thumbnailTiles, tileRequest } from './thumbnailTiles.ts'
import { createLru, createMediaQueue } from './mediaQueue.ts'
import { createThumbnails } from './thumbnails.ts'
import { DEFAULT_VIEW, storedView, validStoredView } from './layout.ts'

/** A 10 s clip 1000 points wide at 100 points a second, its pictures 80 wide. */
const strip = (more = {}) => thumbnailTiles({ mode: 'continuous', width: 1000, duration: 10, tile: 80, from: 0, to: 1000, pps: 100, settled: 100, ...more })
const near = (a, b) => Math.abs(a - b) < 1e-9

test('a strip fills the clip after its head, each picture the moment it starts at', () => {
  const tiles = strip()
  assert.equal(tiles.length, 12)
  assert.deepEqual(tiles[0], { key: '1', x: 80, width: 80, offset: 0.8 })
  assert.ok(tiles.every((tile) => near(tile.offset, tile.x / 100)))
  assert.ok(tiles.at(-1).x < 1000 && tiles.at(-1).x + 80 >= 1000, 'to its end')
})

test('only the pictures in view are drawn, and scrolling leaves the others as they are', () => {
  const some = strip({ from: 250, to: 500 })
  assert.deepEqual(some.map((tile) => tile.x), [240, 320, 400, 480])
  const all = strip()
  for (const tile of some) assert.deepEqual(tile, all.find((each) => each.key === tile.key))
})

test('head and tail: the last picture ends where the clip does; a clip with no room for two has its head only', () => {
  assert.deepEqual(strip({ mode: 'headAndTail' }), [{ key: 'tail', x: 920, width: 80, offset: 10 }])
  assert.deepEqual(strip({ mode: 'headAndTail', width: 150 }), [])
  assert.deepEqual(strip({ mode: 'head' }), [])
  assert.deepEqual(strip({ width: 60, to: 60 }), [], 'nor has a strip more in a clip narrower than one')
})

test('a zoom under way stretches the pictures there are; it asks for no others', () => {
  const zoomed = strip({ width: 1500, to: 1500, pps: 150 })
  const before = strip()
  assert.deepEqual(zoomed.map((tile) => [tile.key, tile.offset]), before.map((tile) => [tile.key, tile.offset]))
  assert.ok(near(zoomed[0].x, 120) && near(zoomed[0].width, 120))
})

test('a drag that cuts the head leaves the pictures with their media', () => {
  // One second cut: the clip is drawn from there, and each picture stays where it was on the Timeline.
  const cut = strip({ width: 900, to: 900, cut: 1 })
  const whole = strip()
  for (const tile of cut) assert.ok(near(tile.x + 100, whole.find((each) => each.key === tile.key).x))
  // Drawn out by half a second instead: the pictures before the head come in.
  assert.deepEqual(strip({ width: 1050, to: 1050, cut: -0.5 })[0], { key: '-1', x: -30, width: 80, offset: -0.8 })
})

test('nothing is laid out before the first picture says how wide one is', () => {
  assert.deepEqual(strip({ tile: 0 }), [])
  assert.deepEqual(strip({ tile: Number.NaN }), [])
})

const clip = { sourceIn: 2, sourceOut: 12, speed: 1, reverse: false }

test('the frames: at the speed the clip plays, backwards from the end when it is reversed', () => {
  assert.equal(sourceFrame(clip, 0, 25), 50)
  assert.equal(sourceFrame(clip, 4, 25), 150)
  assert.equal(sourceFrame(clip, 10, 25, true), 299, 'the last frame, not the one after')
  assert.equal(sourceFrame({ ...clip, speed: 2 }, 3, 25), 200)
  assert.equal(sourceFrame({ ...clip, reverse: true }, 0, 25), 299)
  assert.equal(sourceFrame({ ...clip, reverse: true }, 10, 25, true), 50)
  assert.equal(sourceFrame({ ...clip, sourceIn: 0 }, -1, 25), 0)
})

test('what a drag cut of the head, from the media it leaves', () => {
  assert.equal(headCut(clip, { ...clip, sourceIn: 3 }), 1)
  assert.equal(headCut({ ...clip, speed: 2 }, { ...clip, speed: 2, sourceIn: 3 }), 0.5)
  assert.equal(headCut({ ...clip, reverse: true }, { ...clip, reverse: true, sourceOut: 11 }), 1)
  assert.equal(headCut(clip, { ...clip, sourceOut: 11 }), 0, 'a cut tail moves nothing')
})

test('small pictures are asked for small', () => {
  assert.equal(tileRequest(73, 2), 160)
  assert.equal(tileRequest(30, 1), 40)
  assert.equal(tileRequest(300, 2), 320, 'and never larger than a head')
})

test('a cache that weighs its entries keeps as much as its budget, by their weight as they came', () => {
  const gone = []
  const lru = createLru(100, (key, value) => ((value.size = 0), gone.push(key)), (value) => value.size)
  lru.set('a', { size: 40 })
  lru.set('b', { size: 40 })
  lru.set('c', { size: 30 })
  assert.deepEqual(gone, ['a'])
  lru.set('d', { size: 30 })
  assert.deepEqual(lru.keys(), ['b', 'c', 'd'])
  lru.set('big', { size: 400 })
  assert.deepEqual(lru.keys(), ['big'], 'one over the budget alone is kept: dropping it would ask for it again for ever')
  lru.set('e', { size: 10 })
  assert.deepEqual(lru.keys(), ['e'])
})

test('a strip waits for the heads and the sound, and for playback to stop', async () => {
  const calls = []
  let playing = false
  let finish = null
  const invoke = (name, item) => new Promise((resolve) => (calls.push(item), (finish = () => resolve('picture'))))
  const queue = createMediaQueue({ idle: () => !playing })
  const heads = createThumbnails({ invoke, queue, decode: (value) => value })
  const tiles = createThumbnails({ invoke, queue, later: true, prefix: 'strip', decode: (value) => value })
  const ask = (from, item) => from.request({ item, revision: null, frame: 0, seconds: 0, width: 80 }, () => undefined)
  const settle = async () => {
    for (let i = 0; i < 10; i += 1) await Promise.resolve()
  }
  ask(tiles, 1)
  ask(tiles, 2)
  const cancel = ask(tiles, 3)
  ask(tiles, 4)
  ask(heads, 10)
  await settle()
  finish()
  await settle()
  assert.deepEqual(calls, [1, 10], 'the head asked for later goes before the rest of the strip')
  cancel()
  playing = true
  finish()
  await settle()
  assert.deepEqual(calls, [1, 10], 'nothing is asked while a clock plays')
  assert.equal(queue.pending(), 2)
  playing = false
  queue.pump()
  await settle()
  finish()
  await settle()
  assert.deepEqual(calls, [1, 10, 2, 4], 'then the rest, without the one no longer in view')
})

test('the choice is kept with the view; a view kept before there was one shows the heads', () => {
  const kept = storedView({ ...DEFAULT_VIEW, thumbnailMode: 'continuous' })
  assert.equal(validStoredView(kept).thumbnailMode, 'continuous')
  const { thumbnailMode: _, ...older } = kept
  assert.equal(validStoredView(older).thumbnailMode, 'head')
  assert.equal(validStoredView({ ...kept, thumbnailMode: 'sideways' }).thumbnailMode, 'head')
})
