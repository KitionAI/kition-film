// The person's view state kept with the host (`viewState.ts`): the shared page, written at once when
// another sequence is shown and a pause after zoom and scroll, once per change, and when the page goes away.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createFilmViewState } from './viewState.ts'

function host() {
  const written = []
  return {
    written,
    files: { viewState: { read: async () => ({ state: null }), write: async (path, value) => void written.push({ path, state: value.state }) } },
    init: { document: { path: 'films/Sample.kfilm' } },
  }
}
const settle = () => new Promise((resolve) => setTimeout(resolve, 0))
const raw = (active, zoom = 1) => ({ active_sequence: active, open_sequences: [active], sequences_as_clips: false, timeline_views: { [active]: { zoom } } })

test('the sequence shown is the page, written at once; zoom and scroll wait for the view to rest', async () => {
  const h = host()
  const keeper = createFilmViewState(h, 30)
  keeper.take(raw(7))
  await settle()
  assert.equal(h.written.length, 1, 'the first sequence shown is written at once')
  assert.deepEqual(h.written[0].state.page, 'sequence:7')
  assert.equal(h.written[0].state.v, 1)
  assert.equal(h.written[0].state.view.active_sequence, 7)
  keeper.take(raw(7, 2))
  keeper.take(raw(7, 3))
  await settle()
  assert.equal(h.written.length, 1, 'zooming is not written while it goes on')
  await new Promise((resolve) => setTimeout(resolve, 60))
  assert.equal(h.written.length, 2, 'it is written once the view rests')
  assert.deepEqual(h.written[1].state.view.sequences, { 7: { zoom: 3 } })
  keeper.take(raw(9))
  await settle()
  assert.equal(h.written.length, 3, 'another sequence shown is written at once')
  assert.equal(h.written[2].state.page, 'sequence:9')
})

test('a view waiting for its pause is written when the page goes away, and the same view only once', async () => {
  const h = host()
  const keeper = createFilmViewState(h, 10_000)
  keeper.take(raw(4))
  keeper.take(raw(4, 5))
  keeper.flush()
  keeper.flush()
  await settle()
  assert.equal(h.written.length, 2)
  assert.deepEqual(keeper.option(), { state: h.written[1].state }, 'a save keeps the same view')
})
