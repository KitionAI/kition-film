// The project reports the media files it links (KitLinks LK4), through the development host:
// node tests/links.mjs [chromium|webkit]. The sample's clip is reported by its document-relative
// path after the project opens; a generator added after it is no link.
// Needs the engine built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const links = () => page.evaluate(() => window.devHost.links())
// The agent's steps: it speaks seconds (`times: 'seconds'`), as Kition's tools speak for it.
const ai = (steps) => page.evaluate(async (steps) => window.devHost.connection().ai.run(steps, false, { times: 'seconds' }), steps)

try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90_000 })
  await page.frameLocator('#kit').getByTestId('film-clip-10').waitFor({ timeout: 60_000 })
  const clip = { id: 'item:8', kind: 'media', target: { path: '../clips/bars.mp4' }, text: 'bars.mp4' }
  step('the opened project reports its clip', await until(async () => JSON.stringify(await links()) === JSON.stringify([clip])), JSON.stringify(await links()))
  // The agent's form: a colour, no `{seconds}` (a closed form; a matte without a length takes one where it is placed).
  await ai([{ command: 'item.newColorMatte', params: { color: { rgb: '#FF0000' } } }])
  await page.waitForTimeout(1500)
  step('a generator is no link', JSON.stringify(await links()) === JSON.stringify([clip]), JSON.stringify(await links()))
  step('no page errors', errors.length === 0, errors.join(' | '))
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)
