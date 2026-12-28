import test from 'node:test'
import assert from 'node:assert/strict'
import { createMediaQueue } from './mediaQueue.ts'
import { createThumbnails, thumbnailKey } from './thumbnails.ts'

const spec = { item: 4, frame: 0, seconds: 0, width: 128, revision: 'first' }
async function request(pictures, at) {
  let ready = 0
  pictures.request(at, () => ready++)
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(ready, 1)
}

test('an unavailable surface leaves the last revision visible until a later request succeeds', async () => {
  const queue = createMediaQueue({ idle: () => true })
  const released = []
  const frames = ['blue', 'busy', 'green']
  const pictures = createThumbnails({
    queue,
    invoke: async () => frames.shift(),
    decode: frame => frame === 'busy' ? undefined : frame,
    release: frame => released.push(frame),
  })
  const next = { ...spec, revision: 'second' }
  await request(pictures, spec)
  await request(pictures, next)
  assert.deepEqual(pictures.show(next), { image: 'blue', fresh: false })
  assert.equal(pictures.get(thumbnailKey(next)), undefined)
  assert.deepEqual(released, [])
  await request(pictures, next)
  assert.deepEqual(pictures.show(next), { image: 'green', fresh: true })
  assert.deepEqual(released, ['blue'])
  pictures.clear()
  assert.deepEqual(released, ['blue', 'green'])
})

test('a missing surface is retryable and a missing picture is cached', async () => {
  const queue = createMediaQueue({ idle: () => true })
  let calls = 0
  const pictures = createThumbnails({
    queue,
    invoke: async () => {
      if (++calls === 1) return 'frame'
      throw new Error('no picture')
    },
    decode: () => undefined,
  })
  await request(pictures, spec)
  assert.equal(pictures.show(spec), undefined)
  await request(pictures, spec)
  assert.deepEqual(pictures.show(spec), { image: null, fresh: true })
  pictures.request(spec, () => assert.fail('the missing picture is already cached'))
  assert.equal(calls, 2)
  assert.equal(queue.busy(), false)
})
