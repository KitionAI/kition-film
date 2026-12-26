// Checks that film-status.json tracks exactly the items film-upstream.json declares, that every
// entry has a known status, that every "hidden" item explains why, that every follow-up (a gap a
// "done" entry leaves, `followUps: ["…"]`) says what is left, and, once the editor's menus exist (and
// `pnpm --dir web engine` has built the engine), that the menus agree with the status file and the
// engine. Run with `pnpm --dir web test:parity`.
import { existsSync, readFileSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import { kitCommand, removedReason } from './renames.ts'

const manifest = JSON.parse(readFileSync(new URL('./film-upstream.json', import.meta.url), 'utf8'))
const status = JSON.parse(readFileSync(new URL('./film-status.json', import.meta.url), 'utf8'))

/** A module of the editor, or null while the task that writes it has not landed. */
async function optional(relative) {
  const url = new URL(relative, import.meta.url)
  return existsSync(url) ? import(url.href) : null
}
const hidden = await optional('../src/menus/hidden.ts')
const catalog = await optional('../src/menus/catalog.ts')
const kitMenus = await optional('../src/menus/kitMenus.ts')

// The manifest and the status file keep the ids of before the command naming standard (2026-11-25);
// where a test meets the engine or the editor's own commands, the id goes through `kitCommand` (renames.ts).
const menuKey = (row) => `menu:${row.path.join('/')}/${row.command}`
/** `dock.rs` `slug`: `Captions and Graphics` → `captionsandgraphics`. */
const slug = (name) => name.toLowerCase().replaceAll(' ', '')
/** Every status key the manifest implies, in manifest order. */
const expectedKeys = new Set([
  ...manifest.menus.map(menuKey),
  ...manifest.keys.map((key) => `key:${key.command}`),
  ...manifest.tools.map((tool) => `tool:${tool.id}`),
  ...manifest.panels.map((panel) => `panel:${panel.id}`),
  ...manifest.workspaces.map((workspace) => `workspace:${slug(workspace.name)}`),
  ...manifest.elements.map((element) => `element:${element.id}`),
  ...manifest.hints.map((hint) => `hint:${hint.tool}`),
])
const statusKeys = new Set(Object.keys(status))

test('every manifest item has a status entry', () => {
  const missing = [...expectedKeys].filter((k) => !statusKeys.has(k))
  assert.deepEqual(missing, [], `missing status entries (add them to film-status.json): ${missing.slice(0, 20).join(', ')}`)
})

test('no status entry names an item the manifest lacks', () => {
  const extra = [...statusKeys].filter((k) => !expectedKeys.has(k))
  assert.deepEqual(extra, [], `status entries with no manifest item: ${extra.slice(0, 20).join(', ')}`)
})

test('hidden entries have a non-empty reason', () => {
  const badHidden = Object.entries(status)
    .filter(([, v]) => v.status === 'hidden')
    .filter(([, v]) => typeof v.reason !== 'string' || v.reason.trim() === '')
    .map(([k]) => k)
  assert.deepEqual(badHidden, [], `hidden entries missing a reason: ${badHidden.slice(0, 20).join(', ')}`)
})

test('status entries use a known status and only the known fields', () => {
  const fields = ['status', 'reason', 'note', 'followUps']
  const bad = Object.entries(status)
    .filter(([, v]) => !['done', 'hidden', 'todo'].includes(v.status) || Object.keys(v).some((field) => !fields.includes(field)))
    .map(([k]) => k)
  assert.deepEqual(bad, [], `status entries with an invalid status or an unknown field: ${bad.slice(0, 20).join(', ')}`)
})

/**
 * Registrations whose id the manifest could not take from upstream's source (two files the
 * editor does not port): the audio effect editor's ids are built at run time and pushed as values, and the
 * export mode's `Reg::flush` re-registers what its `reg.add` calls (which are read) collected.
 */
const KNOWN_UNRESOLVED = ['panels/audio_fx_editor.rs:218 auto.add(&id, r, &label);', 'panels/export_mode.rs:105 auto.add(&id, r, &l);']

test('no registration loses its id beyond the known ones', () => {
  assert.deepEqual(manifest.unresolved, KNOWN_UNRESOLVED, 'a registration without an id: add it here with why it cannot be read')
})

const followUpsOf = () =>
  Object.entries(status).flatMap(([key, value]) => (value.followUps === undefined ? [] : Array.isArray(value.followUps) ? value.followUps.map((followUp) => [key, value, followUp]) : [[key, value, null]]))

test('follow-ups sit on done entries and say what is left', () => {
  const bad = followUpsOf()
    .filter(([, value, followUp]) => value.status !== 'done' || typeof followUp !== 'string' || followUp.trim() === '')
    .map(([key, , followUp]) => `${key}: ${JSON.stringify(followUp)}`)
  assert.deepEqual(bad, [], 'a follow-up is a non-empty text on a done entry')
})

test('web-hidden menu rows, and only they, are hidden in the status file', { skip: hidden ? false : 'web/src/menus/hidden.ts does not exist' }, () => {
  const wrong = manifest.menus.filter((row) => (status[menuKey(row)]?.status === 'hidden') !== hidden.isHiddenOnWeb({ ...row, command: kitCommand(row.command) })).map((row) => row.command)
  assert.deepEqual(wrong, [], `status disagrees with isHiddenOnWeb: ${wrong.join(', ')}`)
})

const engineDir = new URL('../public/engine/', import.meta.url)
const engine = existsSync(new URL('kition_film_kit_bg.wasm', engineDir))
  ? await (async () => {
      const sdk = await import(new URL('kition_film_kit.js', engineDir).href)
      sdk.initSync({ module: readFileSync(new URL('kition_film_kit_bg.wasm', engineDir)) })
      const doc = sdk.FilmDocument.create('Untitled', 1920, 1080)
      const commands = new Map(JSON.parse(doc.commands()).map((command) => [command.id, command]))
      // The Effects panel draws the engine's effect, folder, and preset names through phrase(), and
      // Effect Controls draws their parameter names and choice options (`effect.list` with `detail`).
      const { effectDefsOf, effectLabels, paramLabels, presetsOf } = await import(new URL('../src/panels/effectsTree.ts', import.meta.url).href)
      const listed = effectLabels(effectDefsOf(JSON.parse(doc.execute('effect.list', '{}'))), presetsOf(JSON.parse(doc.execute('preset.list', '{}'))))
      commands.effectLabels = new Set([...listed, ...paramLabels(JSON.parse(doc.execute('effect.list', JSON.stringify({ detail: true }))))])
      return commands
    })()
  : null

test("engine rows sit under the engine's menu path", { skip: engine ? false : 'the web engine is not built' }, () => {
  // A command the kit removed (`removed.json`) has no engine row to compare.
  const rows = [...manifest.menus.filter((row) => row.origin === 'engine' && !removedReason(row.command)).map((row) => ({ ...row, command: kitCommand(row.command) })), ...(catalog ? catalog.FILM_MENUS.filter((row) => engine.has(row.command)) : [])]
  const differ = rows.filter((row) => engine.get(row.command)?.menu?.join('/') !== row.path.join('/')).map((row) => `${row.command}: ${row.path.join('/')} vs ${engine.get(row.command)?.menu?.join('/')}`)
  assert.deepEqual(differ, [], 'rows whose path differs from the engine')
})

test('every engine command with a menu path is a menu row, or hidden on the web', { skip: !engine ? 'the web engine is not built' : !catalog || !hidden ? 'web/src/menus/catalog.ts and hidden.ts do not exist' : false }, () => {
  const rows = new Set(catalog.FILM_MENUS.map((row) => row.command.replace(/^kit:/, '')))
  const missing = [...engine.values()].filter((command) => command.menu?.length && !rows.has(command.id) && !hidden.hiddenReason(command.id)).map((command) => command.id)
  assert.deepEqual(missing, [], 'engine commands the menus lose')
})

test('done menu rows are engine commands or Kition kit: rows', { skip: !engine ? 'the web engine is not built' : !catalog ? 'web/src/menus/catalog.ts does not exist' : false }, () => {
  const kitRows = new Set(catalog.FILM_MENUS.filter((row) => row.command.startsWith('kit:')).map((row) => row.command.slice(4)))
  const takeovers = kitMenus?.KIT_TAKEOVERS ?? {}
  const wrong = Object.entries(status)
    .filter(([key, value]) => key.startsWith('menu:') && value.status === 'done')
    .map(([key]) => kitCommand(key.split('/').pop()))
    .filter((command) => !engine.has(command) && !kitRows.has(command) && !takeovers[command])
  assert.deepEqual(wrong, [], `done rows that are neither engine commands nor kit: rows: ${wrong.join(', ')}`)
})

test('prints counts per status and kind, and the follow-ups', () => {
  const byStatus = {}
  const byKind = {}
  for (const [key, v] of Object.entries(status)) {
    const kind = key.slice(0, key.indexOf(':'))
    byStatus[v.status] = (byStatus[v.status] ?? 0) + 1
    byKind[kind] ??= {}
    byKind[kind][v.status] = (byKind[kind][v.status] ?? 0) + 1
  }
  const followUps = followUpsOf()
  console.log(`parity manifest: ${expectedKeys.size} items`)
  console.log(`  by status: ${JSON.stringify(byStatus)}`)
  for (const [kind, counts] of Object.entries(byKind)) console.log(`  ${kind}: ${JSON.stringify(counts)}`)
  console.log(`  follow-ups: ${followUps.length}`)
  for (const [key, , followUp] of followUps) console.log(`    ${key}: ${followUp}`)
})

test('dialog fields hidden on the web are hidden in the status file with their reason', { skip: hidden ? false : 'web/src/menus/hidden.ts does not exist' }, () => {
  // Every field isHiddenField names is hidden with its reason.
  const named = manifest.elements.filter((element) => hidden.isHiddenField(element.id))
  const wrong = named.filter((element) => !(status[`element:${element.id}`]?.status === 'hidden' && status[`element:${element.id}`].reason === hidden.hiddenFieldReason(element.id))).map((element) => element.id)
  assert.deepEqual(wrong, [], 'status disagrees with isHiddenField')
})

// Film in Chinese: every label Film draws has a zh-CN entry, and the editor's own strings have
// both locales, so a change that adds a label adds both. The rule
// for "draws" is in parity/i18n.mjs; labels read at run time are checked by the flow test.
const i18n = await import('./i18n.mjs')
const { CATALOGS, PHRASES } = await import('../src/strings.ts')
const zhCatalog = new URL('../src/i18n/zh-hans.tsv', import.meta.url)
const zh = existsSync(zhCatalog) ? i18n.readCatalog(zhCatalog) : { table: new Map(), twice: [] }

test('every label Film draws through phrase() has a zh-CN catalog entry', async () => {
  const drawn = await i18n.drawnLabels({ engineCommands: engine ? [...engine.values()] : null, engineEffects: engine?.effectLabels ?? null })
  const overrides = PHRASES['zh-CN'] ?? {}
  const missing = [...drawn].filter(([label]) => !zh.table.has(label) && !(label in overrides)).map(([label, origin]) => `${JSON.stringify(label)} (${origin})`)
  console.log(`zh-CN: ${drawn.size} drawn labels${engine ? '' : ' (engine not built: its command titles unchecked)'}, ${zh.table.size} catalog entries, ${missing.length} missing`)
  assert.deepEqual(missing.slice(0, 40), [], `add these to web/src/i18n/zh-hans.tsv (${missing.length} in all)`)
})

test("the editor's own strings have en-US and zh-CN, with the same placeholders", () => {
  const en = CATALOGS['en-US']
  const zhCN = CATALOGS['zh-CN'] ?? {}
  const missing = Object.keys(en).filter((key) => !(key in zhCN))
  const extra = Object.keys(zhCN).filter((key) => !(key in en))
  const placeholders = Object.keys(en).filter((key) => key in zhCN && i18n.placeholders(en[key]).join() !== i18n.placeholders(zhCN[key]).join())
  assert.deepEqual({ missing, extra, placeholders }, { missing: [], extra: [], placeholders: [] }, 'add both locales to web/src/strings.ts')
})

test('the zh-CN catalog lists each label once, keeps its placeholders, and has one source per label', () => {
  const placeholders = [...zh.table].filter(([source, translation]) => i18n.placeholders(source).join() !== i18n.placeholders(translation).join()).map(([source]) => source)
  const overridden = Object.keys(PHRASES['zh-CN'] ?? {}).filter((label) => zh.table.has(label))
  assert.deepEqual({ twice: zh.twice, placeholders, overridden }, { twice: [], placeholders: [], overridden: [] })
})
