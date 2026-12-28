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

test('Choose asks for a folder only when a numbered picture export writes more than one frame', () => {
  const options = filmExportOptions({
    sequenceSize: () => ({ width: 1280, height: 720 }),
    phrase: (label) => label,
    presets: () => [],
    active: () => ({ id: 6, inOut: true }),
    timing: () => ({ fps: 24, duration: 10, in: 2, out: 2 + 1 / 24 }),
  })
  const folder = (value, scope = '6') => options.multipleFiles(value, scope)
  // In to Out is one frame here, so a numbered export writes one file; the entire sequence writes 240.
  assert.equal(folder({ format: 'png' }), false)
  assert.equal(folder({ format: 'png', timeSpan: 'inOut' }), false)
  assert.equal(folder({ format: 'tif', timeSpan: 'entire' }), true)
  assert.equal(folder({ format: 'bmp', timeSpan: 'custom', startFrame: 24, endFrame: 30 }), true)
  assert.equal(folder({ format: 'png', timeSpan: 'custom', startFrame: 24, endFrame: 25 }), false)
  // A higher output rate puts more frames in the same span.
  assert.equal(folder({ format: 'png', timeSpan: 'inOut', fps: 60 }), true)
  // What the editor cannot count (the work area, another sequence) asks for a folder.
  assert.equal(folder({ format: 'png', timeSpan: 'workArea' }), true)
  assert.equal(folder({ format: 'png', timeSpan: 'inOut' }, '7'), true)
  // Movies, GIF, sound and timelines are one file: the file picker stays.
  for (const format of ['mp4', 'mov', 'mxf', 'gif', 'wav', 'edl']) assert.equal(folder({ format, timeSpan: 'entire' }), false, format)
})

test('bitrates are shown and typed in kbit/s and sent in bits per second', () => {
  const options = filmExportOptions({
    sequenceSize: () => ({ width: 1280, height: 720 }),
    phrase: (label) => label,
    presets: () => [],
    active: () => ({ id: 6, inOut: false }),
  }, [{ id: '6', label: 'Sequence', params: () => ({}) }])
  const made = [{ name: 'codec', kind: 'choice', label: 'Codec', options: [] }, { name: 'bitrate', kind: 'number', label: 'Bitrate', default: 8_000_000 }, { name: 'maxBitrate', kind: 'number', label: 'Maximum bitrate' }]
  const fields = options.fields({ format: 'mp4', bitrateShown: 5000 }, '6', made)
  const bitrate = fields.find((field) => field.name === 'bitrateShown')
  assert.equal(bitrate.unit, 'kbit/s')
  assert.equal(bitrate.default, 8000)
  assert.deepEqual(options.scopes[0].params(), { bitrate: 5_000_000 })
  options.fields({ format: 'mp4' }, '6', made)
  assert.deepEqual(options.scopes[0].params(), { bitrate: 8_000_000 })
  options.fields({ format: 'mp4', bitrateMode: 'quality', bitrateShown: 5000 }, '6', made)
  assert.deepEqual(options.scopes[0].params(), {})
})

test('the codecs are those Film can write: no H.265, and a remembered one is the default again', () => {
  const options = filmExportOptions({
    sequenceSize: () => ({ width: 1280, height: 720 }),
    phrase: (label) => label,
    presets: () => [],
    active: () => ({ id: 6, inOut: false }),
  })
  const made = [{ name: 'codec', kind: 'choice', label: 'Codec', options: [] }, { name: 'quality', kind: 'number', label: 'Quality' }]
  const codecs = (format) => options.fields({ format }, '6', made).find((field) => field.name === 'codec').options.map((row) => row.value)
  assert.deepEqual(codecs('mp4'), ['', 'h264'])
  assert.deepEqual(codecs('mov'), ['', 'prores', 'dnxhr', 'apv', 'mjpeg', 'h264'])
  // The quality field is H.264's: it is there although the dialog still remembers the other codec.
  assert.ok(options.fields({ format: 'mp4', codec: 'hevc' }, '6', made).some((field) => field.name === 'quality'))
})
