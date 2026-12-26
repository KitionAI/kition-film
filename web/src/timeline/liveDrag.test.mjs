// The changes a drag sends while it is held (`liveDrag.ts`), and what Escape takes back of them.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createLiveDrag } from './liveDrag.ts'

const settle = async () => {
  for (let i = 0; i < 20; i += 1) await Promise.resolve()
}
const token = () => ({ merge: 'volume-line-1', begun: false })
const level = (value) => ({ id: 'effect.setParam', params: { clip: 1, value } })

function harness({ refuses = () => false } = {}) {
  const sent = []
  const state = { epoch: 0 }
  const waiting = []
  const live = createLiveDrag({
    epoch: () => state.epoch,
    invoke: (id, params) => {
      sent.push([id, params.value])
      return new Promise((resolve, reject) => waiting.push(() => (refuses(params) ? reject(new Error('refused')) : resolve(null))))
    },
  })
  const answer = async () => {
    waiting.shift()?.()
    await settle()
  }
  return { live, sent, state, answer }
}

test('Escape after a refused change undoes nothing: the last step is another edit', async () => {
  const { live, sent, answer } = harness({ refuses: () => true })
  const mine = token()
  live.send(mine, [level(-6)])
  live.takeBack(mine)
  await answer()
  assert.deepEqual(sent, [['effect.setParam', -6]])
})

test('Escape undoes the one step of a change that landed, once it has, and drops the one waiting', async () => {
  const { live, sent, answer } = harness()
  const mine = token()
  live.send(mine, [level(-6)])
  live.send(mine, [level(-9)])
  live.takeBack(mine)
  assert.equal(sent.length, 1)
  await answer()
  assert.deepEqual(sent, [['effect.setParam', -6], ['edit.undo', undefined]])
})

test('nothing is undone in another document', async () => {
  const { live, sent, state, answer } = harness()
  const mine = token()
  live.send(mine, [level(-6)])
  live.takeBack(mine)
  state.epoch += 1
  await answer()
  assert.equal(sent.length, 1)
})

test('one change is on its way at a time and the newest waits', async () => {
  const { live, sent, answer } = harness()
  const mine = token()
  for (const value of [-1, -2, -3]) live.send(mine, [level(value)])
  assert.equal(live.busy(), true)
  await answer()
  await answer()
  assert.deepEqual(sent.map(([, value]) => value), [-1, -3])
  assert.equal(live.busy(), false)
})
