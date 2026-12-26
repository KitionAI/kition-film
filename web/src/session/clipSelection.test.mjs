// A click on a clip shows before the engine answers, and what the engine says wins.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createClipSelection, selectionAfter, withSelection } from './clipSelection.ts'

const CLIPS = [{ id: 1, link: 7 }, { id: 2, link: null }, { id: 11, link: 7 }]

test('the guess is the engine’s own rule: links, toggle, add, one side of a link', () => {
  const after = (selection, params, linked = true) => selectionAfter(CLIPS, linked, selection, params)
  assert.deepEqual(after([2], { clips: [1] }), [1, 11])
  assert.deepEqual(after([2], { clips: [1] }, false), [1])
  assert.deepEqual(after([2], { clips: [1], linked: false }), [1])
  assert.deepEqual(after([2], { clips: [1], add: true }), [2, 1, 11])
  assert.deepEqual(after([2, 1, 11], { clips: [1], toggle: true }), [2])
  assert.deepEqual(after([2], { clips: [1], toggle: true }), [2, 1, 11])
  assert.deepEqual(after([2], { clips: [] }), [])
})

test('a select shows at once and stays until the editor has read it', () => {
  const store = createClipSelection()
  let told = 0
  store.subscribe(() => (told += 1))
  store.read([])
  const answered = store.sent([1, 11])
  assert.deepEqual(store.get(), [1, 11])
  assert.equal(told, 1)
  answered([1, 11])
  assert.deepEqual(store.get(), [1, 11], 'the engine has it, the editor has not read it yet')
  store.read([1, 11])
  assert.equal(store.get(), null)
})

test('the editor may read the selection before the answer comes', () => {
  const store = createClipSelection()
  store.read([])
  const answered = store.sent([1, 11])
  store.read([1, 11])
  answered([1, 11])
  assert.equal(store.get(), null)
})

test('a refused select is taken back, and what was built on it', () => {
  const store = createClipSelection()
  store.read([2])
  const first = store.sent([1])
  store.sent([1, 2])
  first(null)
  assert.equal(store.get(), null, 'the engine’s selection shows again')
})

test('quick clicks show the last one, whatever order the document is read in', () => {
  const store = createClipSelection()
  store.read([])
  const first = store.sent([1])
  const second = store.sent([2])
  first([1])
  store.read([1])
  assert.deepEqual(store.get(), [2], 'the first click’s answer does not bring its clip back')
  second([2])
  store.read([2])
  assert.equal(store.get(), null)
})

test('the engine’s answer replaces a guess that was wrong; another document drops it', () => {
  const store = createClipSelection()
  store.read([])
  store.sent([1])([1, 11])
  assert.deepEqual(store.get(), [1, 11])
  store.reset()
  assert.equal(store.get(), null)
})

test('only the clips whose selection changes are new objects', () => {
  const clip = (id, selected) => ({ id, selected })
  const film = { selection: [1], tracks: [{ id: 1, clips: [clip(1, true), clip(2, false)] }, { id: 2, clips: [clip(3, false)] }] }
  const next = withSelection(film, [2])
  assert.deepEqual(next.tracks[0].clips, [clip(1, false), clip(2, true)])
  assert.equal(next.tracks[1], film.tracks[1])
  assert.deepEqual(next.selection, [2])
  assert.equal(withSelection(film, [1]), film)
  assert.equal(withSelection(film, null), film)
})
