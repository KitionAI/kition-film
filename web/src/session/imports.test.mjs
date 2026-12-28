import test from 'node:test'
import assert from 'node:assert/strict'
import { DROP_LIMIT, dropRefusal, failureReason, fileName, importMessage, importReport, writeCarriedSounds } from './imports.ts'
import { createStrings } from '@kition/base/editor'
import { CATALOGS } from '../strings.ts'

const t = (key, values = {}) => `${key}${Object.keys(values).length ? JSON.stringify(values) : ''}`

test('several files imported in one go are one message', () => {
  const report = importReport(['../clips/a.mp4', '../clips/b.wav', 'c.png'], { items: [4, 5, 6], errors: [] }, null)
  assert.deepEqual(report, { imported: 3, items: [4, 5, 6], failures: [] })
  assert.deepEqual(importMessage(report, t), { text: 'import.done{"count":3}', error: false })
})

test('the files that did not come in are named, each with its reason', () => {
  const report = importReport(['../clips/a.mp4', '../clips/broken.mp4', 'x.xyz'], { items: [4], errors: ['../clips/broken.mp4: media: truncated box', 'x.xyz: unsupported file type'] }, null)
  assert.deepEqual(report.failures, [
    { name: 'broken.mp4', reason: 'damaged' },
    { name: 'x.xyz', reason: 'format' },
  ])
  const message = importMessage(report, t)
  assert.equal(message.error, true)
  assert.match(message.text, /^import\.some\{"count":1,"failures":"import\.failure.*broken\.mp4.*import\.reason\.damaged.*x\.xyz.*import\.reason\.format/)
})

test('a refusal (no file came in) names every file from its joined errors', () => {
  const report = importReport(['../clips/broken.mp4', '../clips/gone.mp4'], null, '../clips/broken.mp4: bad header; ../clips/gone.mp4: media offline: ../clips/gone.mp4')
  assert.deepEqual(report, { imported: 0, items: [], failures: [{ name: 'broken.mp4', reason: 'damaged' }, { name: 'gone.mp4', reason: 'missing' }] })
  assert.match(importMessage(report, t).text, /^import\.none/)
  // A refusal that names no file is every file's.
  assert.deepEqual(importReport(['a.mp4'], null, 'command `file.import` is not available right now').failures, [{ name: 'a.mp4', reason: 'damaged' }])
})

test('reasons and names', () => {
  assert.equal(failureReason('media offline: x'), 'missing')
  assert.equal(failureReason('unsupported codec'), 'format')
  assert.equal(failureReason('moov box truncated'), 'damaged')
  assert.equal(failureReason('the 2 sound file(s) it carries were not written beside the project'), 'sounds')
  assert.equal(failureReason('the sound file(s) it carries are not those written beside the project: it changed while it was imported'), 'changed')
  assert.equal(fileName('../clips/a b.mp4'), 'a b.mp4')
  assert.equal(fileName('c:\\\\media\\\\x.wav'), 'x.wav')
})

test('a dropped file too large to pass on whole is refused before it is read', () => {
  const types = ['mp4', 'wav', 'srt']
  assert.equal(DROP_LIMIT, 1_073_741_824)
  assert.equal(dropRefusal({ name: 'Interview.MP4', size: DROP_LIMIT }, types), null)
  assert.equal(dropRefusal({ name: 'Interview.MP4', size: DROP_LIMIT + 1 }, types), 'large')
  assert.equal(dropRefusal({ name: 'notes', size: 1 }, types), 'format')
  assert.equal(dropRefusal({ name: 'notes.xyz', size: DROP_LIMIT + 1 }, types), 'format')
  // The person is told what to do instead.
  for (const language of ['en-US', 'zh-CN']) {
    const strings = createStrings(CATALOGS, language)
    assert.match(importMessage({ imported: 0, items: [], failures: [{ name: 'Interview.MP4', reason: 'large' }] }, strings).text, /Interview\.MP4.*(File > Import|文件 > 导入)/)
  }
})

test('documents count, and what an import left out of them is said', () => {
  // Captions alone: no media item, one document, and two cues the track could not hold.
  const report = importReport(['talk.vtt'], { items: [], documents: [{ format: 'WebVTT', warnings: ['dropped overlapping cue "B: Yes"', 'dropped overlapping cue "B: No"', 'dropped overlapping cue "B: Well"'] }], errors: [] }, null)
  assert.equal(report.imported, 1)
  assert.deepEqual(importMessage(report, t), {
    text: `import.lost${JSON.stringify({ said: 'import.done{"count":1}', losses: 'dropped overlapping cue "B: Yes"import.separatordropped overlapping cue "B: No"import.separatorimport.moreLosses{"count":1}' })}`,
    error: true,
  })
  // A document that kept everything is a plain import, beside the media that came with it.
  const whole = importReport(['a.mp4', 'talk.srt'], { items: [4], documents: [{ format: 'SubRip', warnings: [] }], errors: [] }, null)
  assert.deepEqual(importMessage(whole, t), { text: 'import.done{"count":2}', error: false })
})

test('the sounds a document carries are written before it is imported', async () => {
  const calls = []
  const parts = (write) => ({
    carried: async (path) => (path === 'cut.aaf' ? [{ id: 'out-1', suggestedName: 'cut a.wav' }, { id: 'out-2', suggestedName: 'cut b.wav' }] : []),
    take: async (id) => new TextEncoder().encode(id),
    write,
    written: async (path, files) => calls.push([path, files]),
  })
  // The host may give a file another name: the engine hears the name it has.
  const done = await writeCarriedSounds(['clip.mp4', 'cut.aaf', 'plain.omf'], parts(async (name, bytes) => `../${name} ${new TextDecoder().decode(bytes)}`))
  assert.deepEqual(done, { paths: ['clip.mp4', 'cut.aaf', 'plain.omf'], failures: [] })
  assert.deepEqual(calls, [['cut.aaf', ['../cut a.wav out-1', '../cut b.wav out-2']]])
  // One it does not write keeps the document out, whatever the others did.
  calls.length = 0
  const refused = await writeCarriedSounds(['clip.mp4', 'cut.aaf'], parts(async (name) => (name.endsWith('b.wav') ? Promise.reject(new Error('full')) : name)))
  assert.deepEqual(refused, { paths: ['clip.mp4'], failures: [{ name: 'cut.aaf', reason: 'sounds' }] })
  assert.deepEqual(calls, [])
})
