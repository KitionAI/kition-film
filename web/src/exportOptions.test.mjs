import assert from 'node:assert/strict'
import test from 'node:test'
import { filmExportOptions, sequenceSizePresets } from './exportOptions.ts'

test('the standard frame heights keep the selected sequence shape with an even width', () => {
  const dimensions = (width, height, preset) => {
    const found = sequenceSizePresets({ width, height }).find((size) => size.height === preset)
    return { width: found.width, height: found.height }
  }
  assert.deepEqual(dimensions(1280, 720, 1080), { width: 1920, height: 1080 })
  assert.deepEqual(dimensions(1000, 1000, 360), { width: 360, height: 360 })
  assert.deepEqual(dimensions(1440, 1080, 540), { width: 720, height: 540 })
  assert.deepEqual(dimensions(0, 0, 720), { width: 1280, height: 720 })
  assert.deepEqual(dimensions(1280, 720, 540), { width: 960, height: 540 })
  assert.deepEqual(dimensions(1080, 1920, 1080), { width: 608, height: 1080 })
})

test('the size field follows the sequence scope for picture exports', () => {
  const options = filmExportOptions({
    sequenceSize: (scope) => scope === '7' ? { width: 1000, height: 1000 } : { width: 1280, height: 720 },
    phrase: (label) => label,
    presets: () => [],
    active: () => ({ id: 6, inOut: false }),
  })
  const fields = (format, scope) => options.fields({ format }, scope, [{ name: 'size', kind: 'size', label: 'Size' }])
  const size = fields('png', '7').find((field) => field.name === 'size')
  assert.deepEqual(size.presets.map(({ width, height }) => [width, height]), [[2160, 2160], [1080, 1080], [720, 720], [540, 540], [360, 360]])
  assert.equal(fields('mp4', '6')[0].presets.at(-1).width, 640)
  assert.deepEqual(fields('wav', '7'), [])
})
