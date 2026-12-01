// KitCommon 1.0's shared editor test on Film's sample project, through the development host:
// node tests/common.mjs [chromium|webkit]. kition-sdk's `checkCommonEditor`
// (`@kition/sdk/dev-host/common-smoke`) checks what the editor frame draws for every kit: the status
// bar, the export button and Mod+Shift+E opening the export dialog with the manifest's formats and
// Cancel before Export, the File menu's shared rows in their order (Import…, Save a Copy…,
// Export…, then Film's own rows, then Properties…) and the command palette. Film has no status-bar
// zoom (each monitor and the Timeline zoom on their own: kit.json `commonExempt` CM-S2) and no find
// in text. It runs once the project is open and the engine's commands are in. Then File ▸
// Properties… shows the project's facts. Prints PASS or FAIL per step. Run it with no HTTP proxy
// set: the dev server is on loopback.
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { checkCommonEditor } from '@kition/sdk/dev-host/common-smoke'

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
  // The project is open, and its commands are in: the Program monitor is drawn and File ▸ Export… exists.
  await kit.getByTestId('film-program-zoom').waitFor({ state: 'visible', timeout: 60000 })
  await kit.locator('.kui-frame-top [data-kit-ui-id="command:file.export"]').first().waitFor({ state: 'visible', timeout: 30000 })
  const results = await checkCommonEditor(kit, { exports: manifest.exports.length })
  for (const result of results) step(result.step, result.ok, result.detail)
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
