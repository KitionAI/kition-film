// A new thread's anchor and the ruler's pins (comments.ts), without a browser.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { anchorFor, createPinStore, momentAnchors, pinsOf } from './comments.ts'

const source = (over = {}) => ({
  sequence: 7,
  sequenceName: 'Sequence 01',
  selection: [],
  clipName: (clip) => (clip === 12 ? 'Interview' : null),
  playheadSeconds: 3.5004,
  timeLabel: (name, seconds) => `${name} at ${seconds}`,
  clipLabel: (name) => `Clip: ${name}`,
  clipsLabel: (names) => `${names.length} clips: ${names.join(', ')}`,
  ...over,
})

test('a new thread goes on the selected clips, else at the playhead, and nowhere without a sequence', () => {
  // Every selected clip: what is selected is what is commented on.
  assert.deepEqual(anchorFor(source({ selection: [12, 13] })), { ids: ['clip:12', 'clip:13'], page: 'sequence:7', label: '2 clips: Interview, 13' })
  assert.deepEqual(anchorFor(source({ selection: [12] })), { ids: ['clip:12'], page: 'sequence:7', label: 'Clip: Interview' })
  // An audio clip selected with its linked video goes with the video.
  assert.deepEqual(anchorFor(source({ selection: [12, 20], follows: (clip) => (clip === 20 ? 12 : null) })), { ids: ['clip:12'], page: 'sequence:7', label: 'Clip: Interview' })
  assert.deepEqual(anchorFor(source({ selection: [20], follows: (clip) => (clip === 20 ? 12 : null) })).ids, ['clip:20'])
  assert.deepEqual(anchorFor(source()), { page: 'sequence:7', time: 3.5 * 254_016_000_000, label: 'Sequence 01 at 3.5' })
  assert.equal(anchorFor(source({ sequence: null })), null)
})

test('the pins are the open sequence\'s threads, orphans left out', () => {
  const threads = [
    { id: 'a', resolved: false, anchor: { label: 'Clip: A' }, sequence: 7, clip: 12, time: 4 * 254_016_000_000, comments: [{ body: 'x' }] },
    { id: 'b', resolved: true, anchor: {}, sequence: 7, time: 1.25 * 254_016_000_000, comments: [{ body: 'A beat here' }] },
    { id: 'c', resolved: false, anchor: {}, sequence: 8, time: 2 * 254_016_000_000, comments: [{ body: 'other' }] },
    { id: 'd', resolved: false, anchor: {}, orphaned: true, comments: [{ body: 'gone' }] },
  ]
  assert.deepEqual(pinsOf(threads, 7), [
    { id: 'a', seconds: 4, clip: 12, resolved: false, label: 'Clip: A' },
    { id: 'b', seconds: 1.25, clip: null, resolved: true, label: 'A beat here' },
  ])
  assert.deepEqual(pinsOf(threads, null), [])
})

test('unnamed moments get display labels without moving the thread or changing its saved anchor', () => {
  const start = Object.freeze({ page: 'one', time: 0 })
  const threads = [
    { id: 'first', sequence: 7, anchor: start },
    { id: 'later', sequence: 8, anchor: { page: 'two', time: 127_008_000_000 } },
    { id: 'named', sequence: 7, anchor: { ...start, label: 'Intro' } },
    { id: 'clip', sequence: 7, anchor: { page: 'one', ids: ['a'] }, time: 0 },
    { id: 'gone', orphaned: true, anchor: start },
  ]
  assert.deepEqual(momentAnchors(threads, (sequence, seconds) => `${sequence} at ${seconds}`), {
    first: { page: 'one', time: 0, label: '7 at 0' },
    later: { page: 'two', time: 127_008_000_000, label: '8 at 0.5' },
  })
})

test('the pin store tells its listeners only when the pins change, and passes a press on', () => {
  const store = createPinStore()
  let told = 0
  store.subscribe(() => told++)
  const pin = { id: 'a', seconds: 1, clip: null, resolved: false, label: 'x' }
  store.set([pin])
  store.set([{ ...pin }])
  assert.equal(told, 1)
  let pressed = null
  store.onPress((p) => (pressed = p.id))
  store.press(pin)
  assert.equal(pressed, 'a')
})
