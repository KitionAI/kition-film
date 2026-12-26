// Guide presets in the engine's preferences (`prefs.guides.presets`, as upstream's); they reach
// other pages and the next session as every preference does (`session/prefsSync.test.mjs`).
import test from 'node:test'
import assert from 'node:assert/strict'
import { createGuidePresets } from './guidePresets.ts'
import { saveGuidePreset } from './guideModel.ts'

/**
 * A page's engine: its preferences and their revision, read as `prefsValue` answers them and set
 * as `loadPrefs(json, expected)` sets them, only while the revision is still `expected`.
 * `hooks.beforeWrite` lets another page's preferences land between a read and its write.
 */
function engine(initial = [], hooks = {}) {
  const state = { values: { guides: { presets: initial }, trim: { offset: 5 } }, version: 0, writes: 0 }
  return {
    state,
    hooks,
    read: async () => ({ version: state.version, values: structuredClone(state.values) }),
    write: async (values, expected) => {
      await hooks.beforeWrite?.()
      if (expected !== state.version) return { loaded: false, version: state.version, values: structuredClone(state.values) }
      state.writes += 1
      state.values = structuredClone(values)
      state.version += 1
      return { loaded: true, version: state.version, values: structuredClone(state.values) }
    },
    changed: () => (state.changed = (state.changed ?? 0) + 1),
  }
}

const thirds = [{ vertical: true, position: 640 }, { vertical: true, position: 1280 }]
const names = (list) => list.map((preset) => preset.name)

test("changes run one at a time on the engine's presets as they are, so neither of two quick saves is lost", async () => {
  const page = engine([{ name: 'Old', guides: [] }])
  const presets = createGuidePresets(page)
  await Promise.all([presets.change((list) => saveGuidePreset(list, 'One', thirds)), presets.change((list) => saveGuidePreset(list, 'Two', thirds))])
  assert.deepEqual(names(page.state.values.guides.presets), ['Old', 'One', 'Two'])
  assert.deepEqual(names(presets.list()), ['Old', 'One', 'Two'])
  assert.equal(page.state.changed, 2, 'the preferences sync hears of each change')
})

test("another page's preset loaded between a change's read and its write is kept: the write waits for the revision it read", async () => {
  const page = engine([{ name: 'Old', guides: [] }])
  let once = true
  page.hooks.beforeWrite = async () => {
    if (!once) return
    once = false
    // The preferences sync loads another page's new preset (and its other preferences).
    page.state.values.guides.presets = [...page.state.values.guides.presets, { name: 'Theirs', guides: [] }]
    page.state.values.trim.offset = 9
    page.state.version += 1
  }
  const presets = createGuidePresets(page)
  await presets.change((list) => saveGuidePreset(list, 'Mine', thirds))
  assert.deepEqual(names(page.state.values.guides.presets), ['Old', 'Theirs', 'Mine'])
  assert.equal(page.state.values.trim.offset, 9, 'and the other preferences it brought')
})

test('a refresh shows what another set in the engine (another page’s preferences, an agent’s prefs.set), and tells the dialogs once', async () => {
  const page = engine()
  const presets = createGuidePresets(page)
  let told = 0
  presets.subscribe(() => (told += 1))
  page.state.values.guides.presets = [{ name: 'Agent', guides: [] }]
  await presets.refresh()
  await presets.refresh()
  assert.deepEqual([presets.list(), told], [[{ name: 'Agent', guides: [] }], 1])
})

test('a change that leaves the list as it is writes nothing; a failed write changes nothing and reaches its caller', async () => {
  const page = engine([{ name: 'Kept', guides: [] }])
  const presets = createGuidePresets(page)
  await presets.change((list) => list)
  assert.equal(page.state.writes, 0)
  const failing = createGuidePresets({ ...page, write: async () => Promise.reject(new Error('preferences: refused')) })
  await failing.refresh()
  await assert.rejects(failing.change((list) => saveGuidePreset(list, 'Lost', thirds)), /refused/)
  assert.deepEqual(failing.list(), [{ name: 'Kept', guides: [] }])
})
