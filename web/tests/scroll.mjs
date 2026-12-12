// The Program monitor's scrolling stops a margin past the picture: node tests/scroll.mjs [chromium|webkit].
// The wheel must not move the view more than 32 screen pixels past the picture on any
// side, at the opening zoom or zoomed in; a view larger than the picture and its margin keeps the
// picture centred. A scrollbar is over the picture's right or bottom edge only while the frame and its
// margin are longer than the view there.
import assert from 'node:assert/strict'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

/** The editor's scroll margin, in screen pixels (src/film.ts: SCROLL_MARGIN, the margin a fitted picture has). */
const MARGIN = 32
const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 900 } })
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90_000 })
  const kit = page.frameLocator('#kit')
  const surface = kit.getByTestId('film-program').getByTestId('kit-canvas-surface')
  await surface.waitFor()
  // The Program monitor carries the canvas's view on data-view.
  const workspace = kit.getByTestId('film-program')
  for (let attempt = 0; attempt < 200 && !(await workspace.getAttribute('data-view')); attempt += 1) await page.waitForTimeout(150)

  // The picture: the open sequence's frame, in document pixels.
  let settings = null
  for (let attempt = 0; attempt < 100 && !settings; attempt += 1) {
    settings = (await page.evaluate(async () => (async () => { for (let i = 0; i < 600; i += 1) { const read = document.querySelector('#kit')?.contentWindow?.filmPreview?.inspected?.(); if (read) return read; await new Promise((done) => setTimeout(done, 50)) } return null })())).details?.sequence?.settings ?? null
    if (!settings) await page.waitForTimeout(150)
  }
  const picture = { width: settings?.width ?? 0, height: settings?.height ?? 0 }
  assert(picture.width > 0 && picture.height > 0, `the picture has a size: ${JSON.stringify(picture)}`)
  const box = await surface.boundingBox()
  const middle = { x: box.x + box.width / 2, y: box.y + box.height / 2 }
  const read = async () => {
    const [zoom, x, y] = (await workspace.getAttribute('data-view')).split(' ').map(Number)
    return { zoom, x, y }
  }
  /** The view once it has stopped moving. */
  const settled = async () => {
    let before = await read()
    for (let attempt = 0; attempt < 40; attempt += 1) {
      await page.waitForTimeout(150)
      const now = await read()
      if (now.zoom === before.zoom && now.x === before.x && now.y === before.y) return now
      before = now
    }
    return before
  }
  /** Turns the wheel far past any edge, then gives the view. */
  const wheel = async (dx, dy) => {
    await page.mouse.move(middle.x, middle.y)
    for (let turn = 0; turn < 4; turn += 1) await page.mouse.wheel(dx, dy)
    return settled()
  }
  /** Where the view's start may be along one axis, in document pixels: [lowest, highest]. */
  const range = (shown, length, zoom) => {
    const extent = shown / zoom
    const margin = MARGIN / zoom
    return extent >= length + margin * 2 ? [(length - extent) / 2, (length - extent) / 2] : [-margin, length + margin - extent]
  }
  const check = async (when) => {
    const edges = [
      ['up', 0, -20000, 'y', 0],
      ['down', 0, 20000, 'y', 1],
      ['left', -20000, 0, 'x', 0],
      ['right', 20000, 0, 'x', 1],
    ]
    for (const [name, dx, dy, axis, end] of edges) {
      const view = await wheel(dx, dy)
      const want = range(axis === 'x' ? box.width : box.height, axis === 'x' ? picture.width : picture.height, view.zoom)[end]
      // Within two screen pixels.
      assert(Math.abs(view[axis] - want) * view.zoom <= 2, `${when}, wheel ${name}: the view stops ${MARGIN} px past the picture (${axis} ${view[axis]}, want ${want}; picture ${picture.width} x ${picture.height}, zoom ${view.zoom})`)
    }
  }

  // The content the scrollbars measure: the picture and its margin.
  const content = { start: (zoom) => -MARGIN / zoom, width: (zoom) => picture.width + (MARGIN * 2) / zoom, height: (zoom) => picture.height + (MARGIN * 2) / zoom }
  /**
   * The scrollbars: one along an axis only while the content (the frame and its margin) is longer than
   * the view there, at the view's position in it.
   */
  const bars = async (when) => {
    const view = await settled()
    for (const [axis, orientation, shown, length] of [['x', 'horizontal', box.width, content.width(view.zoom)], ['y', 'vertical', box.height, content.height(view.zoom)]]) {
      const bar = kit.getByTestId('film-program-scrollbars').locator(`[role="scrollbar"][aria-orientation="${orientation}"]`)
      const over = (length - shown / view.zoom) * view.zoom
      // Within two screen pixels of fitting, either is right.
      if (Math.abs(over) <= 2) continue
      assert.equal(await bar.count(), over > 0 ? 1 : 0, `${when}: the ${orientation} scrollbar is there only while the content is longer than the view (content ${length}, view ${shown / view.zoom}, zoom ${view.zoom})`)
      if (over > 0) {
        const at = Number(await bar.getAttribute('aria-valuenow'))
        assert(Math.abs(at - (view[axis] - content.start(view.zoom))) * view.zoom <= 2, `${when}: the ${orientation} scrollbar is at the view's position (${at}, view ${axis} ${view[axis]})`)
      }
    }
  }

  await check('at the opening zoom')
  await bars('at the opening zoom')

  // Zoomed in until the picture is well larger than the view on both axes: now there is room to scroll.
  const large = (zoom) => picture.width * zoom > box.width * 1.5 && picture.height * zoom > box.height * 1.5
  await page.mouse.move(middle.x, middle.y)
  await page.keyboard.down('Control')
  for (let turn = 0; turn < 60 && !large((await read()).zoom); turn += 1) {
    await page.mouse.wheel(0, -120)
    await page.waitForTimeout(100)
  }
  await page.keyboard.up('Control')
  const zoomed = await settled()
  assert(large(zoomed.zoom), `zoomed in: ${JSON.stringify(zoomed)}`)
  await check('zoomed in')

  // Zoomed in, both are there, and each moves the view: End goes to the content's far edge, Home to its near one.
  await bars('zoomed in')
  for (const [axis, orientation, shown, length] of [['x', 'horizontal', box.width, content.width], ['y', 'vertical', box.height, content.height]]) {
    const bar = kit.getByTestId('film-program-scrollbars').locator(`[role="scrollbar"][aria-orientation="${orientation}"]`)
    assert.equal(await bar.count(), 1, `zoomed in: the ${orientation} scrollbar is there`)
    await bar.focus()
    await page.keyboard.press('End')
    let view = await settled()
    assert(Math.abs(view[axis] - (content.start(view.zoom) + length(view.zoom) - shown / view.zoom)) * view.zoom <= 2, `End on the ${orientation} scrollbar shows the content's far edge (${axis} ${view[axis]})`)
    await page.keyboard.press('Home')
    view = await settled()
    assert(Math.abs(view[axis] - content.start(view.zoom)) * view.zoom <= 2, `Home on the ${orientation} scrollbar shows the content's near edge (${axis} ${view[axis]})`)
  }

  assert.deepEqual(errors, [], 'no page errors')
  console.log(`PASS ${which}: scrolling stops ${MARGIN} px past the picture`)
} finally {
  await browser.close()
  await server.close()
}
