import { readFileSync } from 'node:fs'
import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib'
import { test, expect, ticks } from './fixtures.mjs'

// A project changed outside Kition keeps its KDM state (Kit UI protocol UI-R1, section 7: the
// editor opens with the stored snapshot and records the file's difference as one `import`
// change), and the person's view is their view state (section 7n),
// never the file's. Through the development host with a stored KDM state, checkpoints and view state.

const PATH = 'films/Sample.kfilm'
// The kit's schema, as Kition sends it with `ai/changes` (the engine does not describe its own).
const SCHEMA = JSON.parse(readFileSync(new URL('../../../crates/kdm/kdm-model/model/schema.json', import.meta.url), 'utf8'))
const version = page => page.evaluate(path => window.devHost.files.get(path).version, PATH)
const bytes = page => page.evaluate(path => Array.from(new Uint8Array(window.devHost.files.get(path).bytes)), PATH)
const text = list => Buffer.from(list).toString('utf8')

// A .kfilm is a ZIP container: its entries from the central directory (name, method, flags, CRC
// and sizes, and where its local header starts).
function zipEntries(zip) {
  let end = zip.length - 22
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end -= 1
  const entries = []
  for (let at = zip.readUInt32LE(end + 16), left = zip.readUInt16LE(end + 10); left > 0; left -= 1) {
    const nameLength = zip.readUInt16LE(at + 28)
    const length = 46 + nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32)
    entries.push({ central: zip.subarray(at, at + length), name: zip.toString('utf8', at + 46, at + 46 + nameLength), flags: zip.readUInt16LE(at + 8), method: zip.readUInt16LE(at + 10), size: zip.readUInt32LE(at + 20), offset: zip.readUInt32LE(at + 42) })
    at += length
  }
  return entries
}
const entryData = (zip, entry) => {
  const start = entry.offset + 30 + zip.readUInt16LE(entry.offset + 26) + zip.readUInt16LE(entry.offset + 28)
  return zip.subarray(start, start + entry.size)
}
/** The text of `content.json`, the project's content in a saved .kfilm. */
function contentText(list) {
  const zip = Buffer.from(list)
  const entry = zipEntries(zip).find(each => each.name === 'content.json')
  const data = entryData(zip, entry)
  return (entry.method === 8 ? inflateRawSync(data) : data).toString('utf8')
}
/** The .kfilm `list` with `content.json` holding `content` (deflated); every other entry as it was. */
function withContent(list, content) {
  const zip = Buffer.from(list)
  const parts = []
  const central = []
  let offset = 0
  for (const entry of zipEntries(zip)) {
    // Entries written with a data descriptor would need it copied too; the container writes none.
    if (entry.flags & 8) throw new Error(`${entry.name} has a data descriptor`)
    let local = zip.subarray(entry.offset, entry.offset + 30 + zip.readUInt16LE(entry.offset + 26) + zip.readUInt16LE(entry.offset + 28) + entry.size)
    let record = Buffer.from(entry.central)
    if (entry.name === 'content.json') {
      const raw = Buffer.from(content, 'utf8')
      const data = deflateRawSync(raw)
      const name = Buffer.from(entry.name, 'utf8')
      const header = Buffer.alloc(30)
      zip.copy(header, 0, entry.offset, entry.offset + 30)
      header.writeUInt16LE(8, 8)
      header.writeUInt32LE(crc32(raw), 14)
      header.writeUInt32LE(data.length, 18)
      header.writeUInt32LE(raw.length, 22)
      header.writeUInt16LE(name.length, 26)
      header.writeUInt16LE(0, 28)
      local = Buffer.concat([header, name, data])
      record = Buffer.concat([entry.central.subarray(0, 46), name])
      record.writeUInt16LE(8, 10)
      record.writeUInt32LE(crc32(raw), 16)
      record.writeUInt32LE(data.length, 20)
      record.writeUInt32LE(raw.length, 24)
      record.writeUInt16LE(name.length, 28)
      record.writeUInt16LE(0, 30)
      record.writeUInt16LE(0, 32)
    }
    record.writeUInt32LE(offset, 42)
    parts.push(local)
    central.push(record)
    offset += local.length
  }
  const directory = Buffer.concat(central)
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(central.length, 8)
  end.writeUInt16LE(central.length, 10)
  end.writeUInt32LE(directory.length, 12)
  end.writeUInt32LE(offset, 16)
  return Array.from(Buffer.concat([...parts, directory, end]))
}

async function save(film, page) {
  const before = await version(page)
  await film.focus()
  await page.keyboard.press('ControlOrMeta+s')
  await expect.poll(() => version(page), { timeout: 30_000 }).toBeGreaterThan(before)
}

test('UI-R1 a .kfilm changed outside merges into the stored KDM state as one import; its lineage and checkpoints stay', async ({ film, page }) => {
  test.setTimeout(120_000)
  await film.open('&kdm-state=1&checkpoints=1')
  // The person's edit, saved: the host keeps the KDM state, and a checkpoint of that version.
  const { item } = await film.command('item.newColorMatte', { color: { rgb: '#00FF00' }, duration: ticks(2) })
  expect(typeof item).toBe('number')
  await save(film, page)
  expect(await page.evaluate(path => window.devHost.history.kdmState(path) != null, PATH), 'the save stored the KDM state').toBe(true)
  const checkpoint = await page.evaluate(() => window.devHost.recordCheckpoint({ origin: 'save' }))
  expect(checkpoint, 'a checkpoint of the saved version').toBeTruthy()
  const since = await page.evaluate(() => window.devHost.connection().ai.version())
  const docId = () => page.evaluate(() => window.devHost.connection().kdmState.info())
  const changesSince = () => page.evaluate(([since, schema]) => window.devHost.connection().ai.changes(since, schema), [since, SCHEMA])
  const id = await docId()
  expect(typeof id === 'string' && id.length > 0, `the document has a KDM state id: ${id}`).toBe(true)
  const root = JSON.stringify((await film.details()).project.root)

  // Another program renames the sequence in the file (its content.json); the document reopens with the stored KDM state.
  const file = await bytes(page)
  const saved = contentText(file)
  expect(saved).toContain('"name":"Sequence 01"')
  const changed = withContent(file, saved.replace('"name":"Sequence 01"', '"name":"Changed outside"'))
  await page.evaluate(list => window.devHost.reopenChanged(new Uint8Array(list).buffer), changed)
  await expect.poll(async () => JSON.stringify((await film.details()) ?? null).includes('Changed outside'), { timeout: 45_000 }).toBe(true)
  await film.kit.getByTestId('film-program-zoom').waitFor()
  const after = JSON.stringify((await film.details()).project.root)
  expect(after, 'the outside change shows').toContain('Changed outside')
  expect(after.replaceAll('Changed outside', 'Sequence 01'), 'and the rest is the project the person saved, their matte too').toEqual(root)

  // The KDM state's lineage continued: it keeps its id, its history holds the version before the
  // change, and the outside rename is recorded on it.
  expect(await docId(), 'the document keeps its KDM state id').toBe(id)
  const answer = await changesSince()
  expect(answer.changes, `the KDM state still holds the earlier version: ${JSON.stringify(answer).slice(0, 400)}`).not.toBeNull()
  expect(JSON.stringify(answer.changes)).toContain('Changed outside')
  expect(await page.evaluate(path => window.devHost.history.kdmState(path) != null, PATH), 'the KDM state is still kept').toBe(true)
  await save(film, page)
  const kept = await page.evaluate(path => window.devHost.history.checkpoints(path), PATH)
  expect(kept.some(entry => entry.id === checkpoint.id), `the earlier checkpoint stays: ${JSON.stringify(kept)}`).toBe(true)

  // The control: the same file opened alone (its KDM state dropped) is the same document, named by
  // the docId the file holds, without the stored KDM state's earlier history.
  const current = await bytes(page)
  await page.evaluate(([path, list]) => window.devHost.open(path, new Uint8Array(list).buffer), [PATH, current])
  await expect.poll(() => film.frame()?.evaluate(() => typeof window.filmPreview?.run === 'function').catch(() => false), { timeout: 45_000 }).toBe(true)
  await expect.poll(async () => JSON.stringify((await film.details()) ?? null).includes('Changed outside'), { timeout: 45_000 }).toBe(true)
  const alone = await changesSince()
  expect(alone.changes, 'a file opened alone does not hold the earlier version').toBeNull()
  expect(await docId(), 'a file opened alone keeps the docId the file names').toBe(id)
})

test('7n the open sequence is the person\'s view state, kept by the host and put back on reopening, never in the file', async ({ film, page }) => {
  test.setTimeout(120_000)
  await film.open('&kdm-state=1')
  const first = (await film.command('state.inspect')).activeSequence
  const { sequence } = await film.command('sequence.new', { name: 'Second' })
  expect(sequence).not.toBe(first)
  // The editor keeps the view with the host as it changes, and again with each save.
  const viewState = () => page.evaluate(path => window.devHost.history.viewState(path), PATH)
  await expect.poll(async () => (await viewState()).state?.view?.activeSequence ?? null, { timeout: 15_000 }).toBe(sequence)
  await save(film, page)
  const kept = await viewState()
  expect(kept.state?.v, `the view state kept: ${JSON.stringify(kept)}`).toBe(1)
  expect(kept.state.view.activeSequence).toBe(sequence)
  expect(kept.state.view.openSequences).toEqual([first, sequence])
  const file = text(await bytes(page))
  for (const field of ['openSequences', 'activeSequence', '"view"']) expect(file, `the file holds no view (${field})`).not.toContain(field)

  // Reopened as its last save left it: the second sequence is open again, from the view state.
  await page.evaluate(() => window.devHost.reload())
  await expect.poll(() => film.frame()?.evaluate(() => typeof window.filmPreview?.run === 'function').catch(() => false), { timeout: 45_000 }).toBe(true)
  await expect.poll(async () => (await film.command('state.inspect').catch(() => null))?.activeSequence ?? null, { timeout: 45_000 }).toBe(sequence)
  expect((await film.command('state.inspect')).openSequences).toEqual([first, sequence])
})
