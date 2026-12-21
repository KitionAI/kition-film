// A drag held inside the engine's limits (`dragLimits`): what is drawn is what the release sends.
import test from 'node:test'
import assert from 'node:assert/strict'
import { limitsRequest, moveDrag, preview, readLimits, release, sourceEdits, withSource } from './gestures.ts'

const TPS = 254_016_000_000
const at = (seconds) => Math.round(seconds * TPS)
const NONE = { shift: false, alt: false, command: false }
const clip = (id, from, to, link = null) => ({ id, item: 1, start: at(from), duration: at(to) - at(from), link })
/** V1: A 1–3 s (linked to the sound 11), B 3–5 s touching it, C 5–6 s touching B. A1: 11 at 1–3 s. */
const scene = {
  tracks: [
    { id: 1, kind: 'video', index: 0, clips: [clip(1, 1, 3, 7), clip(2, 3, 5), clip(3, 5, 6)], transitions: [] },
    { id: 3, kind: 'audio', index: 0, clips: [clip(11, 1, 3, 7)], transitions: [] },
  ],
  selection: [], playhead: at(20), markers: [], in: null, out: null, frame: TPS / 24, tps: TPS, snapping: true, linkedSelection: true, rollRipple: false,
}
const layout = { pps: 100, scroll: 0, width: 2000, ruler: null, rows: [{ track: 1, kind: 'video', index: 0, top: 100, height: 60 }, { track: 3, kind: 'audio', index: 0, top: 170, height: 60 }] }
const limits = (rows) => readLimits({ clips: rows.map(([id, min, max]) => ({ clip: id, min: min == null ? null : at(min), max: max == null ? null : at(max) })) })
const trimOut = { kind: 'trim', clip: 1, edge: 'out', mode: 'regular', delta: 0, from: at(3) }

test('a trim stops at the limit, and its release sends what was drawn', () => {
  const held = limits([[1, -1.5, 0.5], [11, -1.5, 0.5]])
  const { drag } = moveDrag(scene, layout, trimOut, 460, 110, NONE, held)
  assert.equal(drag.delta, at(0.5))
  for (const id of [1, 11]) assert.deepEqual(preview(scene, drag, held).get(id), { start: at(1), duration: at(2.5), track: null })
  assert.deepEqual(release(scene, layout, drag, 460, 110, NONE).params.delta, at(0.5))
  assert.equal(moveDrag(scene, layout, trimOut, 110, 110, NONE, held).drag.delta, at(-1.5))
  // Inside the limits, and without them (the answer is not here yet), the edge follows the pointer.
  assert.equal(moveDrag(scene, layout, trimOut, 325, 110, NONE, held).drag.delta, at(0.25))
  assert.equal(moveDrag(scene, layout, trimOut, 450, 110, NONE).drag.delta, at(1.5))
  // A null limit is no limit.
  assert.equal(moveDrag(scene, layout, trimOut, 450, 110, NONE, limits([[1, null, null]])).drag.delta, at(1.5))
})

test('an edge held at a limit shows no snap', () => {
  const at5 = { ...scene, playhead: at(4.5) }
  assert.equal(moveDrag(at5, layout, trimOut, 448, 110, NONE).snapX, 450)
  assert.equal(moveDrag(at5, layout, trimOut, 448, 110, NONE, limits([[1, -1, 0.5]])).snapX, null)
})

test('a stretch limits each linked clip by itself, as its release does', () => {
  const held = limits([[1, -1, 1], [11, -1, 0.25]])
  const { drag } = moveDrag(scene, layout, { ...trimOut, kind: 'stretch' }, 460, 110, NONE, held)
  assert.equal(drag.delta, at(1))
  assert.equal(preview(scene, drag, held).get(1).duration, at(3))
  assert.equal(preview(scene, drag, held).get(11).duration, at(2.25))
  assert.equal(sourceEdits(scene, drag, held).size, 0, 'the same media, at another speed')
})

test('a roll and a slide draw both sides of each cut they move', () => {
  const roll = moveDrag(scene, layout, { kind: 'roll', left: 1, right: 2, delta: 0, from: at(3) }, 460, 110, NONE, limits([[1, -1, 0.5], [2, -1, 0.5]])).drag
  assert.equal(roll.delta, at(0.5))
  const slide = moveDrag(scene, layout, { kind: 'slide', clip: 2, delta: 0, originX: 400 }, 500, 110, NONE, limits([[2, -1, 0.5]])).drag
  assert.equal(slide.delta, at(0.5))
  const shown = preview(scene, slide)
  assert.deepEqual(shown.get(2), { start: at(3.5), duration: at(2), track: null })
  assert.deepEqual(shown.get(1), { start: at(1), duration: at(2.5), track: null })
  assert.deepEqual(shown.get(3), { start: at(5.5), duration: at(0.5), track: null })
})

test('the waveform shows the media the release leaves the clip', () => {
  const heard = { start: 1, duration: 2, sourceIn: 4, sourceOut: 8, speed: 2, reverse: false }
  const edit = (patch) => ({ head: 0, tail: 0, slip: 0, ...patch })
  assert.deepEqual(withSource(heard, edit({ head: at(0.5) }), TPS), { ...heard, start: 1.5, duration: 1.5, sourceIn: 5 })
  assert.deepEqual(withSource(heard, edit({ tail: at(0.5) }), TPS), { ...heard, duration: 1.5, sourceOut: 7 })
  // Reversed, the head shows the end of the media.
  assert.deepEqual(withSource({ ...heard, reverse: true }, edit({ head: at(0.5) }), TPS), { ...heard, reverse: true, start: 1.5, duration: 1.5, sourceOut: 7 })
  assert.deepEqual(withSource(heard, edit({ slip: at(1) }), TPS), { ...heard, sourceIn: 5, sourceOut: 9 })
  // A Slip moves nothing on the timeline; its linked sound slides under it, inside its own media.
  const held = limits([[1, -1, 1], [11, -1, 0.25]])
  const slip = moveDrag(scene, layout, { kind: 'slip', clip: 1, delta: 0, originX: 400 }, 200, 110, NONE, held).drag
  assert.equal(slip.delta, at(1))
  assert.equal(preview(scene, slip, held).size, 0)
  assert.equal(sourceEdits(scene, slip, held).get(11).slip, at(0.25))
})

test('only the drags the engine limits are asked about', () => {
  assert.deepEqual(limitsRequest({ ...trimOut, mode: 'ripple' }), { kind: 'ripple', clip: 1, edge: 'out' })
  assert.deepEqual(limitsRequest({ kind: 'roll', left: 1, right: 2, delta: 0, from: 0 }), { kind: 'roll', left: 1, right: 2 })
  assert.equal(limitsRequest({ kind: 'pan', lastX: 0, lastY: 0 }), null)
  assert.equal(limitsRequest(null), null)
  assert.equal(readLimits(null).size, 0)
})
