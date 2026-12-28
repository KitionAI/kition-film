// KitCommon 1.0's shared editor test on Film's sample project, through the development host:
// node tests/common.mjs [chromium|webkit]. kition-base's `checkCommonEditor`
// (`@kition/base/dev-host/common-smoke`) checks what the editor frame draws for every kit: the status
// bar, the export button and Mod+Shift+E opening the export dialog with the manifest's formats and
// Cancel before Export, the name received by the development host, the File menu's shared rows in their order (Import…, Save a Copy…,
// Export…, then Film's own rows, then Properties…) and the command palette. Film has no status-bar
// zoom (each monitor and the Timeline zoom on their own: kit.json `commonExempt` CM-S2) and no find
// in text. It runs once the project is open and the engine's commands are in. Then File ▸
// Properties… shows the project's facts. Prints PASS or FAIL per step. Run it with no HTTP proxy
// set: the dev server is on loopback.
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { checkCommonEditor } from '@kition/base/dev-host/common-smoke'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1', hmr: false }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${manifest.id} ${name}${detail ? ` - ${detail}` : ''}`)
}
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage()
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto(`${origin}/dev.html?modes=menus&locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  const kit = await (await page.waitForSelector('#kit')).contentFrame()
  // The project is open, and its commands are in: the Program monitor is drawn and File ▸ Export ▸ exists.
  await kit.getByTestId('film-program-zoom').waitFor({ state: 'visible', timeout: 60000 })
  await kit.getByTestId('film-menu-File').click()
  await kit.getByTestId('film-file-export-menu').waitFor({ state: 'visible', timeout: 30000 })
  // Use a short image sequence to exercise multi-file names on the sample and in the shared smoke.
  // File ▸ Export ▸ More Export Options… (the top bar no longer holds Export).
  await kit.getByTestId('film-file-export-menu').hover()
  await kit.getByTestId('film-file-export-more').click()
  const exportDialog = kit.getByTestId('film-export-dialog')
  const format = kit.getByTestId('film-export-dialog-format')
  await format.selectOption('mov')
  await kit.getByTestId('film-export-dialog-field-codec').selectOption('apv')
  await format.selectOption('mp4')
  step('format change', (await kit.getByTestId('film-export-dialog-field-codec').locator('option:checked').textContent()).includes('H.264') &&
    await kit.getByTestId('film-export-dialog-field-apvProfile').count() === 0, 'MP4 offers its default codec after APV')
  await format.selectOption('png')
  await kit.getByTestId('film-export-dialog-field-size-preset').selectOption('360')
  const number = async (field, value) => {
    const input = kit.getByTestId(`film-export-dialog-field-${field}-input`)
    await input.fill(value)
    await input.press('Tab')
  }
  await number('fps', '2')
  await kit.getByTestId('film-export-dialog-field-timeSpan').selectOption('custom')
  // frames 0 to 23 of the sample's 23.976 fps sequence: just under a second, two images at 2 fps
  await number('startFrame', '0')
  await number('endFrame', '23')
  await kit.getByTestId('film-export-dialog-file-name').fill('Review')
  await kit.getByTestId('film-export-dialog-export').click()
  await exportDialog.waitFor({ state: 'hidden', timeout: 30000 })
  const named = await page.evaluate(() => window.devHost.exportNames.slice())
  step('numbered export', named.join(',') === 'Review-000.png,Review-001.png', named.join(', '))
  const results = await checkCommonEditor(kit, { exports: manifest.exports.length })
  for (const result of results) step(result.step, result.ok, result.detail)
  // The development host writes the copy beside the original under its next free name.
  const original = await page.evaluate(() => Array.from(new Uint8Array(window.devHost.files.get('films/Sample.kfilm').bytes)))
  await kit.getByTestId('film-menu-File').click()
  await kit.locator('[data-testid="film-cmd-file.saveCopy"], [data-testid="film-control-file.saveCopy"]').first().click()
  await page.waitForFunction(() => window.devHost.files.has('films/Sample 2.kfilm'))
  // The copy is a .kfilm container: its content.json (deflated) holds the project, named Sample.
  const copied = await page.evaluate(async () => {
    const bytes = (name) => new Uint8Array(window.devHost.files.get(name).bytes)
    const zip = bytes('films/Sample 2.kfilm')
    const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength)
    const entries = {}
    for (let at = 0; at + 30 <= zip.length && view.getUint32(at, true) === 0x04034b50; ) {
      const method = view.getUint16(at + 8, true)
      const size = view.getUint32(at + 18, true)
      const nameLength = view.getUint16(at + 26, true)
      const extra = view.getUint16(at + 28, true)
      const name = new TextDecoder().decode(zip.subarray(at + 30, at + 30 + nameLength))
      const data = zip.subarray(at + 30 + nameLength + extra, at + 30 + nameLength + extra + size)
      entries[name] = method === 0 ? data : new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer())
      at += 30 + nameLength + extra + size
    }
    const text = (name) => (entries[name] ? new TextDecoder().decode(entries[name]) : '')
    return { original: Array.from(bytes('films/Sample.kfilm')), mimetype: text('mimetype'), content: text('content.json') }
  })
  step(
    'save a copy',
    copied.mimetype === 'application/vnd.kition.film+zip' && copied.content.includes('"Sample"') && JSON.stringify(copied.original) === JSON.stringify(original),
    'the frame saved a project copy and preserved the open file'
  )
  // File ▸ Properties… (CM-S10): the project's facts from file.properties, no metadata to change.
  await kit.getByTestId('film-menu-File').click()
  await kit.locator('[data-testid="film-cmd-file.properties"], [data-testid="film-control-file.properties"]').first().click()
  const dialog = kit.locator('[data-testid$="-properties-dialog"], [data-testid="film-properties"]').first()
  const shown = await dialog.waitFor({ state: 'visible', timeout: 10000 }).then(() => true).catch(() => false)
  const text = shown ? await dialog.textContent() : ''
  step('properties', shown && text.includes('Sequence 01') && text.includes('1280 × 720'), `File ▸ Properties… shows the project's facts: ${text.slice(0, 200)}`)
  await page.keyboard.press('Escape')
  step('no page errors', errors.length === 0, errors.join(' | '))
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)
