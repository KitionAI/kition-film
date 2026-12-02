// Film's lease comparison and the title merge (`leases.ts`, `textField.ts`).
import test from 'node:test'
import assert from 'node:assert/strict'
import { collides, parseScope } from './leases.ts'
import { merge3, scalarOffset, utf16Offset } from './textField.ts'

const object = (page, id) => JSON.stringify({ type: 'object', page, id })
const container = (page) => JSON.stringify({ type: 'page', page })
const parents = { 'clip:1': ['track:10'], 'clip:2': ['track:10'], 'clip:3': ['track:11'], 'track:10': ['sequence:5'], 'track:11': ['sequence:5'] }

test('a clip collides with itself under either container, never with another clip', () => {
  assert.equal(collides(object('track:10', 'clip:1'), object('sequence:5', 'clip:1'), parents), true)
  assert.equal(collides(object('track:10', 'clip:1'), object('track:10', 'clip:2'), parents), false)
})

test('a container collides with everything inside it, in either order', () => {
  assert.equal(collides(container('track:10'), object('track:10', 'clip:2'), parents), true)
  assert.equal(collides(object('sequence:5', 'clip:2'), container('track:10'), parents), true)
  assert.equal(collides(container('sequence:5'), object('track:11', 'clip:3'), parents), true)
  assert.equal(collides(container('track:10'), object('track:11', 'clip:3'), parents), false)
  assert.equal(collides(container('track:10'), container('sequence:5'), parents), true)
  assert.equal(collides(container('track:10'), container('track:11'), parents), false)
})

test('a track property lease does not hold its clips, its container lease does', () => {
  assert.equal(collides(object('sequence:5', 'track:10'), object('track:10', 'clip:1'), parents), false)
  assert.equal(collides(container('track:10'), object('sequence:5', 'track:10'), parents), true)
})

test("another kit's opaque scopes collide only when equal or the whole document", () => {
  assert.equal(parseScope('cell:A1'), null)
  assert.equal(collides('cell:A1', object('track:10', 'clip:1'), parents), false)
  assert.equal(collides('*', object('track:10', 'clip:1'), parents), true)
})

test('two people typing in one title keep both changes', () => {
  assert.equal(merge3('Title', 'Titles', 'The Title'), 'The Titles')
  assert.equal(merge3('Title', 'A Title', 'Title!'), 'A Title!')
  assert.equal(merge3('Title', 'Title', 'Tidal'), 'Tidal')
  assert.equal(merge3('Title', 'Tide', 'Title'), 'Tide')
  // Both changed the same characters: both insertions stay.
  assert.equal(merge3('abc', 'aXc', 'aYc'), 'aYXc')
})

test('presence offsets count Unicode scalar values', () => {
  const text = 'a😀b'
  assert.equal(scalarOffset(text, 3), 2)
  assert.equal(utf16Offset(text, 2), 3)
})
