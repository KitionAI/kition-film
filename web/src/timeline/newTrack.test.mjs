// A clip dragged past the last track: the drop adds a track for it, and the drag shows where.
import test from 'node:test'
import assert from 'node:assert/strict'
import { NEW_TRACK, moveDrag, newTrackPlaces, onNewTrack, preview, release } from './gestures.ts'

const TPS = 254_016_000_000
const at = (seconds) => Math.round(seconds * TPS)
const NONE = { shift: false, alt: false, command: false }
const clip = (id, from, to, link = null) => ({ id, item: 1, start: at(from), duration: at(to) - at(from), link })
const scene = {
  tracks: [
    { id: 1, kind: 'video', index: 0, clips: [clip(1, 1, 3, 7)], transitions: [] },
    { id: 2, kind: 'video', index: 1, clips: [clip(5, 6, 7)], transitions: [] },
    { id: 3, kind: 'audio', index: 0, clips: [clip(11, 1, 3, 7)], transitions: [] },
  ],
  selection: [], playhead: at(20), markers: [], in: null, out: null, frame: TPS / 24, tps: TPS, snapping: false, linkedSelection: true, rollRipple: false,
}
/** V2 at 100–160, V1 at 160–220, A1 at 230–290; the tracks' area is 40–400. */
const layout = (patch = {}) => ({
  pps: 100, scroll: 0, width: 2000, ruler: null, area: { top: 40, bottom: 400 },
  rows: [{ track: 2, kind: 'video', index: 1, top: 100, height: 60 }, { track: 1, kind: 'video', index: 0, top: 160, height: 60 }, { track: 3, kind: 'audio', index: 0, top: 230, height: 60 }],
  ...patch,
})
const move = (clips, startTrack) => ({ kind: 'move', clips, grabTick: at(2), startTrack, offset: 0, trackDelta: 0, copy: false, copying: false })

test('above the top video track or below the bottom audio track is a new one, past a few points', () => {
  const l = layout()
  assert.equal(onNewTrack(scene, l, 'video', 80), true)
  assert.equal(onNewTrack(scene, l, 'video', 96), false, 'an unsteady hand stays on the track')
  assert.equal(onNewTrack(scene, l, 'video', 350), false, 'a video clip over the audio tracks adds none')
  assert.equal(onNewTrack(scene, l, 'audio', 350), true)
  assert.equal(onNewTrack(scene, l, 'audio', 80), false)
  // The top track scrolled out of view: the pointer cannot be past it.
  assert.equal(onNewTrack(scene, layout({ rows: l.rows.slice(1) }), 'video', 80), false)
})

test('the drop sends every clip to a new track, each kept on its time', () => {
  const l = layout()
  const { drag } = moveDrag(scene, l, move([1, 11], 1), 250, 80, NONE)
  assert.equal(drag.newTrack, true)
  assert.deepEqual(release(scene, l, drag, 250, 80, NONE), {
    id: 'timeline.move',
    params: { moves: [{ clip: 1, track: 'new', time: at(1.5) }, { clip: 11, track: 'new', time: at(1.5) }], insert: false, linked: false },
  })
  assert.equal(preview(scene, drag).get(1).track, NEW_TRACK, 'its own lane draws it no more')
  // Straight up, with no time change, is a move too; back over a track it is an ordinary one.
  assert.ok(release(scene, l, moveDrag(scene, l, move([1], 1), 200, 80, NONE).drag, 200, 80, NONE))
  const back = moveDrag(scene, l, drag, 250, 120, NONE).drag
  assert.equal('newTrack' in back, false)
  assert.equal(release(scene, l, back, 250, 120, NONE).params.moves[0].track, 2)
})

test('the drag shows a box where each clip would land', () => {
  const l = layout()
  const up = moveDrag(scene, l, move([1, 11], 1), 250, 80, NONE).drag
  assert.deepEqual(newTrackPlaces(scene, l, up), [
    { clip: 1, x: 150, width: 200, top: 40, height: 60 },
    { clip: 11, x: 150, width: 200, top: 290, height: 60 },
  ])
  // Clips of two video tracks get two, the first in the free space, the second squeezed at its end.
  const two = newTrackPlaces(scene, l, moveDrag(scene, l, move([1, 5], 1), 250, 80, NONE).drag)
  assert.deepEqual(two.map((place) => [place.clip, place.top, place.height]), [[1, 40, 60], [5, 40, 12]])
  // No room above the top track: a strip over its edge.
  const full = layout({ area: { top: 100, bottom: 400 } })
  assert.deepEqual(newTrackPlaces(scene, full, moveDrag(scene, full, move([1], 1), 250, 80, NONE).drag)[0], { clip: 1, x: 150, width: 200, top: 100, height: 12 })
  assert.deepEqual(newTrackPlaces(scene, l, moveDrag(scene, l, move([1], 1), 250, 120, NONE).drag), [])
})

test('a linked clip whose last track is scrolled out of view still shows where it lands', () => {
  // Three audio tracks taller than their half: only the first is in view, the bottom one is below it.
  const tall = { ...scene, tracks: [...scene.tracks, { id: 4, kind: 'audio', index: 1, clips: [], transitions: [] }, { id: 6, kind: 'audio', index: 2, clips: [], transitions: [] }] }
  const l = layout()
  const up = moveDrag(tall, l, move([1, 11], 1), 250, 80, NONE).drag
  assert.deepEqual(newTrackPlaces(tall, l, up), [
    { clip: 1, x: 150, width: 200, top: 40, height: 60 },
    { clip: 11, x: 150, width: 200, top: 388, height: 12 },
  ])
  // The top video track half out of view: its strip is at the area's top, not above it.
  const cut = layout({ area: { top: 130, bottom: 400 } })
  assert.deepEqual(newTrackPlaces(scene, cut, moveDrag(scene, cut, move([1], 1), 250, 80, NONE).drag), [{ clip: 1, x: 150, width: 200, top: 130, height: 12 }])
})

test('a linked clip on a locked track stays where it is, drawn and dropped alike', () => {
  const l = layout()
  const locked = { ...scene, tracks: scene.tracks.map((track) => (track.id === 3 ? { ...track, locked: true } : track)) }
  for (const y of [80, 120]) {
    const { drag } = moveDrag(locked, l, move([1, 11], 1), 250, y, NONE)
    assert.deepEqual(release(locked, l, drag, 250, y, NONE).params.moves.map((each) => each.clip), [1])
    assert.deepEqual([...preview(locked, drag).keys()], [1])
    assert.deepEqual(newTrackPlaces(locked, l, drag).map((place) => place.clip), y === 80 ? [1] : [])
  }
  // Clips of locked tracks alone move nowhere; a copy leaves them, so it may take them.
  const alone = moveDrag(locked, l, move([11], 3), 250, 250, NONE).drag
  assert.equal(release(locked, l, alone, 250, 250, NONE), null)
  const ALT = { ...NONE, alt: true }
  const copied = moveDrag(locked, l, move([1, 11], 1), 250, 80, ALT).drag
  assert.deepEqual(release(locked, l, copied, 250, 80, ALT).params.moves.map((each) => each.clip), [1, 11])
  assert.deepEqual([...preview(locked, copied).keys()], [1, 11])
})
