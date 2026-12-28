// Film's lease comparison and the title merge (`leases.ts`, `textField.ts`).
import test from 'node:test'
import assert from 'node:assert/strict'
import { kitLeases } from '@kition/base/editor'
import { KitRpcError, LEASE_HELD_REASON } from '@kition/base/protocol'
import { agentScope, collides, filmScope, installFilmLeases, parseScope } from './leases.ts'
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

/** A host that coordinates leases: `grants` answers each request, `leases` is its list as last sent. */
function leaseHost(grants) {
  const listeners = []
  const host = {
    readOnly: false,
    init: { capabilities: ['lease'], document: { path: 'a.kfilm', readOnly: false } },
    asked: [],
    peer: {
      on: (method, listener) => listeners.push(listener),
      request: async (method, params) => {
        if (method === 'host/leases') return { leases: [] }
        if (method === 'host/leaseRelease') return {}
        host.asked.push(params.scope)
        const answer = grants(params.scope)
        if (answer === 'held') throw new KitRpcError(-32000, 'held', { reason: LEASE_HELD_REASON, lease: { scope: params.scope, holder: { self: false, principalId: 'ana', name: 'Ana' }, expiresAt: Date.now() + 20000 } })
        return { lease: { scope: params.scope, holder: { self: true, principalId: 'me', name: 'Me' }, expiresAt: Date.now() + 20000 } }
      },
    },
    /** The host's list changes (a lease expired, someone else took one). */
    leasesAre: (leases) => listeners.forEach((listener) => listener({ leases })),
  }
  return host
}

test('a drag that holds a clip asks again before a later step writes when its lease expired, and writes nothing when that is refused (L2)', async () => {
  let taken = false
  const host = leaseHost(() => (taken ? 'held' : 'granted'))
  installFilmLeases(host, () => parents)
  const store = kitLeases(host)
  const key = object('track:10', 'clip:1')
  assert.equal((await store.acquire(key)).granted, true, 'the first step takes the clip')
  host.leasesAre([{ scope: key, holder: { self: true, principalId: 'me', name: 'Me' }, expiresAt: Date.now() + 20000 }])
  assert.equal((await store.acquire(key)).granted, true, 'a step while the lease is still listed reuses it')
  assert.equal(host.asked.length, 1, 'without asking the host again')
  // The connection was down for longer than the lease lives: the host's list no longer has it, and
  // someone else took the clip meanwhile (the host refuses it; its list has not reached this page).
  host.leasesAre([])
  taken = true
  const later = await store.acquire(key)
  assert.equal(later.granted, false, 'the later step is refused')
  assert.equal(later.reason, 'held')
  assert.equal(host.asked.length, 2, 'the host was asked again')
})

test('an edit whose scopes the engine cannot name is not coordinated: the agent takes the whole document (L4)', async () => {
  const broken = { invoke: async () => { throw new Error('the trial run failed') } }
  await assert.rejects(filmScope(broken, 'clip.rename', {}))
  assert.equal(await agentScope(broken, 'clip.rename', {}), '*')
  const named = { invoke: async () => JSON.stringify([object('track:10', 'clip:1')]) }
  assert.equal(await filmScope(named, 'clip.rename', {}), object('track:10', 'clip:1'))
  assert.equal(await filmScope({ invoke: async () => '[]' }, 'graphics.setText', {}), null, 'typing needs no lease')
})
