// A read-only document's editor (a viewer's, Kit UI protocol UI-K7): what it refuses before anything
// of it shows (`viewerRefuses`), and what a press on the Timeline sends (`viewerCommands`).
import test from 'node:test'
import assert from 'node:assert/strict'
import { viewerCommands, viewerRefuses } from './viewer.ts'
import { VIEWING_TOOLS } from '../tools/catalog.ts'

/** kit-editor's `editsDocument` as the viewer's checks use it: here, a command's flag. */
const edits = (command) => command.mutates === true
const flagged = (id) => ({ id, mutates: true })

test('a viewer chooses only the Selection, Hand and Zoom tools', () => {
  assert.deepEqual([...VIEWING_TOOLS].sort(), ['Hand', 'Selection', 'Zoom'])
  for (const id of ['tool.selection', 'tool.hand', 'tool.zoom']) assert.equal(viewerRefuses(id, {}, 'timeline', undefined, edits), false, id)
  for (const id of ['tool.razor', 'tool.ripple', 'tool.slip', 'tool.pen', 'tool.type', 'tool.trackSelectForward', 'tool.nonsense']) assert.equal(viewerRefuses(id, {}, 'timeline', undefined, edits), true, id)
})

test("a viewer opens no inline rename, title editing, import or proxy picker; Export and Save a Copy stay", () => {
  assert.equal(viewerRefuses('clip.rename', {}, 'project', flagged('clip.rename'), edits), true)
  assert.equal(viewerRefuses('graphics.beginTextEditing', {}, 'program', flagged('graphics.beginTextEditing'), edits), true)
  assert.equal(viewerRefuses('file.import', {}, 'project', flagged('file.import'), edits), true)
  assert.equal(viewerRefuses('media.attachProxies', {}, 'project', flagged('media.attachProxies'), edits), true)
  assert.equal(viewerRefuses('file.export', {}, 'program', flagged('file.export'), edits), false)
  assert.equal(viewerRefuses('file.saveCopy', {}, 'program', flagged('file.saveCopy'), edits), false)
})

test("a viewer opens no editing command's dialog, and keeps the editor's own views", () => {
  assert.equal(viewerRefuses('marker.edit', {}, 'markers', flagged('marker.edit'), edits), true)
  assert.equal(viewerRefuses('help.about', {}, 'program', { id: 'help.about', mutates: false }, edits), false)
  for (const id of ['view.zoomIn', 'window.workspace.editing', 'playback.toggle', 'projectPanel.viewList']) assert.equal(viewerRefuses(id, {}, 'timeline', flagged(id), edits), false, id)
})

test('an engine command is left to the engine: one that leaves the document as it was still runs', () => {
  assert.equal(viewerRefuses('timeline.select', { clips: [1] }, 'timeline', flagged('timeline.select'), edits), false)
  assert.equal(viewerRefuses('edit.copy', {}, 'timeline', flagged('edit.copy'), edits), false)
})

test("a viewer's press on the Timeline sends its selection only", () => {
  const sent = viewerCommands([
    { id: 'timeline.select', params: { clips: [3] } },
    { id: 'timeline.razor', params: { clip: 3 } },
    { id: 'timeline.move', params: { clips: [3], delta: 10 } },
    { id: 'timeline.trim', params: { clip: 3 } },
  ])
  assert.deepEqual(sent.map((command) => command.id), ['timeline.select'])
})
