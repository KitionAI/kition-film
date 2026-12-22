// The sound of a scrub (`scrubSound.ts`) on a fake AudioContext and a fake engine: one grain mixed
// at a time, only the newest place waiting, faded at its ends, and silence when it should be silent.
import test from 'node:test'
import assert from 'node:assert/strict'
import { GRAIN_SECONDS, createScrubSound, fadeGrain } from './scrubSound.ts'

const RATE = 48_000
const FRAMES = Math.round(GRAIN_SECONDS * RATE)

function harness({ enabled = true, playing = false } = {}) {
  const state = { enabled, playing }
  const asked = []
  const waiting = []
  const started = []
  const context = {
    state: 'running',
    currentTime: 1,
    destination: {},
    made: 0,
    stopped: 0,
    closed: 0,
    createGain: () => ({ gain: { value: 1, setTargetAtTime() {} }, connect() {}, disconnect() {} }),
    createBuffer: (channels, frames, rate) => {
      const data = Array.from({ length: channels }, () => new Float32Array(frames))
      return { length: frames, rate, getChannelData: (index) => data[index] }
    },
    createBufferSource: () => {
      const node = { buffer: null, onended: null, connect() {}, disconnect() {}, start: () => started.push(node.buffer), stop: () => (context.stopped += 1) }
      return node
    },
    addEventListener() {},
    resume: async () => undefined,
    suspend: async () => undefined,
    close: async () => void (context.closed += 1),
  }
  const sound = createScrubSound({
    invoke: async (name, ...args) => {
      if (name === 'audioRate') return RATE
      asked.push([name, ...args])
      return new Promise((resolve) => waiting.push(() => resolve(new Float32Array(FRAMES * 2).fill(1))))
    },
    enabled: async () => state.enabled,
    playing: () => state.playing,
    context: () => ((context.made += 1), context),
  })
  const settle = async () => {
    for (let i = 0; i < 20; i += 1) await Promise.resolve()
  }
  const answer = async () => {
    waiting.shift()?.()
    await settle()
  }
  return { sound, state, asked, started, context, settle, answer }
}

test('a press sounds nothing; a move sounds one grain of the sequence there', async () => {
  const { sound, asked, started, settle, answer } = harness()
  sound.begin()
  await settle()
  assert.deepEqual(asked, [])
  sound.move(2)
  await settle()
  assert.deepEqual(asked, [['audio', 2, FRAMES]])
  await answer()
  assert.equal(started.length, 1)
  assert.equal(started[0].length, FRAMES)
  // The same place again (the pointer moved within a frame) is no new grain.
  sound.move(2)
  await settle()
  assert.equal(asked.length, 1)
  sound.dispose()
})

test('one grain is mixed at a time, and the places the pointer has left are never mixed', async () => {
  const { sound, asked, started, context, settle, answer } = harness()
  sound.begin()
  for (const seconds of [1, 2, 3, 4]) {
    sound.move(seconds)
    await settle()
  }
  assert.deepEqual(asked.map(([, at]) => at), [1], 'the first is in the engine, the rest wait')
  await answer()
  assert.deepEqual(asked.map(([, at]) => at), [1, 4], 'then the newest only')
  await answer()
  assert.equal(started.length, 2)
  assert.equal(context.stopped, 1, 'the next grain takes over from the one sounding')
  sound.dispose()
})

test('a grain fades in and out at its ends', () => {
  const samples = fadeGrain(new Float32Array(FRAMES * 2).fill(1), RATE)
  assert.equal(samples[0], 0)
  assert.equal(samples.at(-1), 0)
  assert.equal(samples[FRAMES], 1, 'whole in its middle')
  for (let i = 2; i < 300; i += 2) assert.ok(samples[i] >= samples[i - 2], 'rising')
})

test('silent with the preference off, and Shift+S in the middle of a scrub is heeded', async () => {
  const { sound, state, asked, settle, answer } = harness({ enabled: false })
  sound.begin()
  sound.move(1)
  await settle()
  assert.deepEqual(asked, [])
  state.enabled = true
  sound.move(2)
  await settle()
  assert.deepEqual(asked, [['audio', 2, FRAMES]])
  await answer()
  sound.dispose()
})

test('silent while a clock plays: no output is made, and a grain that arrives late is dropped', async () => {
  const quiet = harness({ playing: true })
  quiet.sound.begin()
  quiet.sound.move(1)
  await quiet.settle()
  assert.equal(quiet.context.made, 0)
  assert.deepEqual(quiet.asked, [])
  const late = harness()
  late.sound.begin()
  late.sound.move(1)
  await late.settle()
  late.state.playing = true
  await late.answer()
  assert.equal(late.started.length, 0)
  late.sound.dispose()
})

test('a dropped scrub is silent at once; a released one still sounds the grain on its way', async () => {
  const dropped = harness()
  dropped.sound.begin()
  dropped.sound.move(1)
  await dropped.settle()
  dropped.sound.move(2)
  dropped.sound.stop()
  await dropped.answer()
  assert.equal(dropped.started.length, 0)
  assert.equal(dropped.asked.length, 1, 'and nothing more is asked')
  dropped.sound.dispose()
  assert.equal(dropped.context.closed, 1)
  const released = harness()
  released.sound.begin()
  released.sound.move(1)
  await released.settle()
  released.sound.end()
  await released.answer()
  assert.equal(released.started.length, 1)
  released.sound.dispose()
})

test("the Source monitor's scrub sounds its own item", async () => {
  const { sound, asked, settle, answer } = harness()
  sound.begin()
  sound.move(1.5, { kind: 'source', item: 7 })
  await settle()
  assert.deepEqual(asked, [['itemAudio', 7, 1.5, FRAMES]])
  await answer()
  sound.dispose()
})

test('a Source grain plays at its own 48 kHz, and the sequence at the rate it has now', async () => {
  let rate = 44_100
  const asked = []
  const started = []
  const param = { value: 1, setTargetAtTime() {} }
  const sound = createScrubSound({
    invoke: async (name, ...args) => {
      if (name === 'audioRate') return rate
      asked.push([name, ...args])
      return new Float32Array(args.at(-1) * 2).fill(1)
    },
    enabled: async () => true,
    playing: () => false,
    context: () => ({
      state: 'running', currentTime: 1, destination: {},
      createGain: () => ({ gain: param, connect() {}, disconnect() {} }),
      createBuffer: (channels, frames, hz) => ({ length: frames, rate: hz, getChannelData: () => new Float32Array(frames) }),
      createBufferSource: () => ({ buffer: null, connect() {}, disconnect() {}, start() { started.push(this.buffer.rate) }, stop() {} }),
      addEventListener() {}, resume: async () => undefined, suspend: async () => undefined, close: async () => undefined,
    }),
  })
  const move = async (...args) => {
    sound.move(...args)
    for (let i = 0; i < 20; i += 1) await Promise.resolve()
  }
  sound.begin()
  await move(1)
  await move(1, { kind: 'source', item: 7 })
  rate = 96_000
  await move(2)
  assert.deepEqual(started, [44_100, 48_000, 96_000])
  assert.deepEqual(asked.map((each) => each.at(-1)), [44_100, 48_000, 96_000].map((hz) => Math.round(GRAIN_SECONDS * hz)))
  sound.dispose()
})
