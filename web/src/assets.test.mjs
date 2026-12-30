// The project's assets in the host's store (assets.ts), without a browser.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { FilmAssets, refusesAsset } from './assets.ts'

const refOf = (bytes) => `kition-asset:${createHash('sha256').update(bytes).digest('hex')}`

function host(keeps = true) {
  const objects = new Map()
  return {
    objects,
    keeps: () => keeps,
    put: async (bytes) => {
      const ref = refOf(bytes)
      objects.set(ref, bytes.slice())
      return ref
    },
    get: async (ref) => (objects.has(ref) ? { bytes: objects.get(ref).buffer, mime: 'text/plain' } : null),
  }
}

const CUBE = new TextEncoder().encode('LUT_3D_SIZE 2\n0 0 0\n1 1 1\n')

test('importing a LUT is refused where the host keeps no assets, and nothing else is', () => {
  assert.equal(refusesAsset('lut.import', host(false)), true)
  assert.equal(refusesAsset('lut.import', host(true)), false)
  assert.equal(refusesAsset('timeline.place', host(false)), false)
})

test("the project's assets go to the host once, and the engine is handed the ones it lacks", async () => {
  const store = host()
  const theirs = new TextEncoder().encode('TITLE "theirs"\nLUT_3D_SIZE 2\n')
  await store.put(theirs)
  const given = []
  let puts = 0
  const put = store.put
  store.put = (bytes) => {
    puts++
    return put(bytes)
  }
  const engine = {
    assets: async () => [{ asset: refOf(CUBE), mime: 'text/plain' }],
    bytes: async (ref) => (ref === refOf(CUBE) ? CUBE : new Uint8Array()),
    wanted: async () => (given.length ? [] : [refOf(theirs)]),
    give: async (ref, bytes) => {
      given.push([ref, bytes])
      return true
    },
  }
  const assets = new FilmAssets(store, engine)
  assert.equal(await assets.sync(), true)
  assert.deepEqual(given.map(([ref]) => ref), [refOf(theirs)])
  assert.ok(store.objects.has(refOf(CUBE)))
  assert.equal(await assets.sync(), false)
  assert.equal(puts, 1, 'kept once')
})

test('a host that keeps no assets is asked nothing', async () => {
  let asked = false
  const engine = { assets: async () => ((asked = true), []), bytes: async () => new Uint8Array(), wanted: async () => [], give: async () => false }
  assert.equal(await new FilmAssets(host(false), engine).sync(), false)
  assert.equal(asked, false)
})
