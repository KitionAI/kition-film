// The editor's frame, menus and tools as the frame redesign asks (F-UI1..8), through the development
// host in Chinese, 1280 px wide: the top bar's save state, Ask Agent and More, without Export, Undo
// or Redo; no timing readout in the status bar; a Tools panel whose tools each have their own icon
// and say their name and key; an icon on every menu row, and different icons on the rows of a menu
// and of a submenu (but the submenus that pick one value of a list); no English left in the Chinese
// menus but format and product names; File's New Item ▸ and one Export ▸; an edit that saves itself;
// Classic keeping every menu tab's ribbon at 1280 px, with Undo drawn once.
// node tests/frame-ui.mjs [chromium|webkit]
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const MENUS = ['File', 'Edit', 'Clip', 'Sequence', 'Markers', 'Graphics and Titles', 'View', 'Window', 'Help']
/** Submenus whose rows pick one value of a list: they share the submenu's mark (the SDK's format rows too). */
const LISTS = new Set(['menu:File/Export', 'menu:Edit/Label', 'menu:View/Playback Resolution', 'menu:View/Paused Resolution', 'menu:View/Magnification'])
/** English a Chinese menu keeps: format, product and channel names. */
const NAMES = /^(?:MP4|MOV|MXF|PNG|TIF|BMP|GIF|WAV|AIF|EDL|XML|FCPXML|OTIO|AAF|OMF|ALE|Kition|Film|Flash|Alpha)$/
/** The drawn icon of a button or menu row: its first svg's markup. */
/** A menu's own rows (a submenu's row sits in a wrapper), not its submenus' rows. */
const ROWS = ':scope > [role="menuitem"], :scope > [role="menuitemradio"], :scope > [role="menuitemcheckbox"], :scope > :not([role="menu"]) > [role="menuitem"]'
const iconOf = (locator) => locator.evaluate((element) => element.querySelector('svg')?.innerHTML ?? '')
const closeMenus = async () => {
  for (let i = 0; i < 4; i += 1) await page.keyboard.press('Escape')
  await page.waitForTimeout(150)
}
const open = async (modes) => {
  await page.goto(`${origin}/dev.html?locale=zh-CN&modes=${modes}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.getByTestId('film-clip-10').waitFor({ timeout: 60000 })
  await page.waitForTimeout(800)
}

/** Every row of the open menu at `depth` and of its submenus: no row without an icon, and no two rows of one menu alike. */
async function readMenu(depth, path, list, bare, same, english) {
  const menu = kit.locator('[role="menu"]').nth(depth)
  await menu.waitFor({ timeout: 3000 })
  const seen = new Map()
  let rows = 0
  for (const row of await menu.locator(ROWS).all()) {
    if (!(await row.isVisible())) continue
    rows += 1
    const name = (await row.innerText()).split('\n')[0].trim()
    const icon = await iconOf(row)
    const id = await row.getAttribute('data-kit-ui-id')
    if (!icon) bare.push(`${path}: ${name}`)
    // A checked row shows its check mark, not its icon.
    else if (!list && (await row.getAttribute('aria-checked')) !== 'true') {
      if (seen.has(icon)) same.push(`${path}: ${seen.get(icon)} = ${name}`)
      else seen.set(icon, name)
    }
    for (const word of name.match(/[A-Za-z][A-Za-z0-9]+/g) ?? []) if (!NAMES.test(word)) english.push(`${path}: ${name}`)
    if ((await row.getAttribute('aria-haspopup')) === 'menu') {
      await row.hover()
      await page.waitForTimeout(200)
      rows += await readMenu(depth + 1, `${path}/${name}`, LISTS.has(id ?? ''), bare, same, english)
      await row.hover()
    }
  }
  return rows
}

try {
  await open('menus,classic')

  // F-UI1: the top bar's right side is the save state, Ask Agent and More; no Export, Undo or Redo there.
  const top = kit.locator('.kui-frame-top')
  step('the top bar says Saved', (await kit.getByTestId('film-save-state').getAttribute('data-state')) === 'saved')
  step('the top bar has Ask Agent and More', (await kit.getByTestId('film-ask-agent').count()) === 1 && (await kit.getByTestId('film-more').count()) === 1)
  step('no Export, Undo or Redo in the top bar', (await top.locator('[data-testid="film-export"], [data-testid="film-undo"], [data-testid="film-redo"]').count()) === 0)
  // F-UI2: the status bar shows the sequence, not how long the project took to open and draw.
  const statusText = (await kit.locator('.kui-statusbar, [class*="status"]').first().innerText()).replace(/\s+/g, ' ')
  step('no timing readout in the status bar', (await kit.getByTestId('film-stats').count()) === 0 && !/毫秒|帧\/秒 ·/.test(statusText), statusText)

  // F-UI3: every tool in the Tools panel (and in its flyouts) has an icon of its own, and names itself and its key.
  const tools = new Map()
  for (const button of await kit.locator('.film-tools .kui-tool-slot > button').all()) {
    tools.set(await button.getAttribute('data-testid'), { icon: await iconOf(button), label: await button.getAttribute('aria-label') })
  }
  for (const slot of await kit.locator('.film-tools .kui-tool-slot[data-grouped="true"]').all()) {
    await slot.click({ button: 'right' })
    const flyout = kit.locator('.kui-tool-flyout')
    await flyout.waitFor()
    for (const item of await flyout.locator('[role="menuitemradio"]').all()) {
      const id = await item.getAttribute('data-testid')
      if (!tools.has(id)) tools.set(id, { icon: await iconOf(item), label: (await item.innerText()).replace(/\s+/g, ' ') })
    }
    await closeMenus()
  }
  const byIcon = new Map()
  for (const [id, { icon }] of tools) byIcon.set(icon, [...(byIcon.get(icon) ?? []), id])
  const shared = [...byIcon.values()].filter((ids) => ids.length > 1)
  step('every tool has its own icon', tools.size >= 8 && shared.length === 0, `${tools.size} tools; shared: ${JSON.stringify(shared)}`)
  const selection = [...tools.values()][0]?.label ?? ''
  step('a tool names itself and its key', /^选择工具 \(V\)$/.test(selection), selection)

  // F-UI4, F-UI5: every row of every menu has an icon; the rows of a menu differ; no English but names.
  const bare = []
  const same = []
  const english = []
  let read = 0
  for (const menu of MENUS) {
    await kit.getByTestId(`film-menu-${menu}`).click()
    await kit.locator('[role="menu"]').first().locator('[role="menuitem"]').first().waitFor()
    read += await readMenu(0, menu, false, bare, same, english)
    await closeMenus()
  }
  step('the menus are read', read > 250, `${read} rows`)
  step('every menu row has an icon', bare.length === 0, bare.join(', '))
  step('the rows of a menu and of a submenu have different icons', same.length === 0, same.join(', '))
  step('no English in the Chinese menus but names', english.length === 0, english.join(', '))

  // F-UI6: File's own New ▸ is New Item ▸ beside the host's New; Export ▸ is there once, and Film's
  // own exports are rows that say what they export.
  await kit.getByTestId('film-menu-File').click()
  const fileMenu = kit.locator('[role="menu"]').first()
  await fileMenu.locator('[role="menuitem"]').first().waitFor()
  const fileRows = (await fileMenu.locator(ROWS).allInnerTexts()).map((text) => text.split('\n')[0].trim())
  step('File has one Export submenu', fileRows.filter((text) => text === '导出').length === 1, JSON.stringify(fileRows))
  step('File › New Item ▸ and no second New', fileRows.includes('新建项') && !fileRows.includes('新建'), JSON.stringify(fileRows))
  step('File › Export Captions…, and no File row exports a graphics preset (Graphics and Titles does)', fileRows.includes('导出字幕…') && !fileRows.some((text) => text.includes('图形预设')), JSON.stringify(fileRows))
  await closeMenus()

  // F-UI7: an edit saves itself; the top bar says Saved again and offers no Save button.
  const version = () => page.evaluate(() => window.devHost.files.get('films/Sample.kfilm')?.version ?? 0)
  const before = await version()
  await page.evaluate(async () => {
    // The agent's marker.add names its sequence and its start.
    const connection = window.devHost.connection()
    const read = (await (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })()).details
    return connection.ai.run([{ command: 'marker.add', params: { sequence: `sequence:${read.project.activeSequence}`, start: 0, name: 'Saved by itself' } }], false, { times: 'seconds' })
  })
  step('an edit saves without Save', await until(async () => (await version()) > before, 100), `version ${before} → ${await version()}`)
  step('and the top bar says Saved', await until(async () => (await kit.getByTestId('film-save-state').getAttribute('data-state')) === 'saved', 60))
  step('no Save button left', await until(async () => (await kit.getByTestId('film-save').count()) === 0, 60))

  // F-UI8: Classic keeps every menu tab's ribbon at 1280 px, and draws Undo once.
  await open('classic,menus')
  const stepped = []
  for (const tab of ['home', ...MENUS]) {
    await kit.getByTestId(`ribbon-tab-${tab}`).click()
    await page.waitForTimeout(400)
    if ((await kit.locator('.kui-app').first().getAttribute('data-mode')) !== 'classic') {
      stepped.push(tab)
      break
    }
    if (tab === 'Edit') step('Edit\'s ribbon draws Undo once', (await kit.locator('[data-kit-ui-id="command:edit.undo"], [data-kit-ui-id="action:undo"]').count()) === 1)
    await page.keyboard.press('Escape')
  }
  step('Classic keeps every menu tab\'s ribbon at 1280 px', stepped.length === 0, stepped.join(', '))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)
