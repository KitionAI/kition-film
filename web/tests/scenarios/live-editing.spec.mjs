import { expect, test, ticks } from './fixtures.mjs'

const room = '&kdm-state=1&live=1&leases=1&presence=1'
const peer = { principal: 'film-peer', name: 'Ada', color: '#bd4776' }
/** One frame of the opened project's 23.976 fps sequence (the dev host's Sample.kfilm), in ticks. */
const FRAME = (254_016_000_000 * 1001) / 24000
const clipId = id => 'clip:' + id
const trackId = id => 'track:' + id
const object = (page, id) => JSON.stringify({ type: 'object', page, id })
const container = page => JSON.stringify({ type: 'page', page })
const setPeers = (page, presence, scopes) => page.evaluate(([presence, leases]) => {
  window.devHost.setPeers(presence, leases)
}, [presence, scopes.map(scope => ({ scope, holder: { principalId: peer.principal, name: peer.name, color: peer.color, self: false } }))])
const version = page => page.evaluate(async () => Array.from(new Uint8Array(await window.devHost.connection().kdmState.version())))

async function twoTitles(film) {
  const { clip: first } = await film.command('graphics.newText', { text: 'Opening title', newClip: true, track: 0, time: 0, duration: ticks(1) })
  const { clip: second } = await film.command('graphics.newText', { text: 'Credits', newClip: true, track: 0, time: 48 * FRAME, duration: ticks(1) })
  const sequence = await film.sequence()
  const track = sequence.video.find(t => t.items.some(c => c.clip === second))
  return { first, second, track: track.id, sequence: sequence.id }
}

async function titles(film) {
  // Retain the dev host's open document and its agreed KDM state identity.
  await film.command('sequence.addTracks', { video: 1, audio: 0, videoAfter: 'first' })
  return twoTitles(film)
}

// Count actual peer-coloured pixels in the Playwright capture, including the dashed outline.
// A computed CSS colour alone cannot detect a mark drawn behind the clip or outside its lane.
async function colouredPixels(page, locator) {
  const bytes = await locator.screenshot()
  return page.evaluate(async base64 => {
    const image = new Image()
    image.src = 'data:image/png;base64,' + base64
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = image.width
    canvas.height = image.height
    const ctx = canvas.getContext('2d')
    ctx.drawImage(image, 0, 0)
    const rgba = ctx.getImageData(0, 0, canvas.width, canvas.height).data
    let count = 0
    for (let i = 0; i < rgba.length; i += 4) {
      if (rgba[i] === 189 && rgba[i + 1] === 71 && rgba[i + 2] === 118) count++
    }
    return count
  }, bytes.toString('base64'))
}

for (const scheme of ['light', 'dark']) {
  test('film.collab.live peer colours and clean output in ' + scheme, async ({ film, page }) => {
    await film.open(room + '&scheme=' + scheme)
    const { first, second, track, sequence } = await titles(film)
    // The agent's file.render names the sequence by its typed id (`target.id`).
    const render = async () => (await film.agent('file.render', { target: { id: `sequence:${sequence}`, time: 0 }, maxSize: 128 })).png
    const exported = await render()
    expect(exported).toMatch(/^iVBORw0KGgo/)
    await film.command('timeline.select', { clips: [first] })
    await expect.poll(() => page.evaluate(() => window.devHost.presences.at(-1)?.selection)).toContain(clipId(first))
    const monitor = film.kit.locator('[data-testid="film-program"] canvas').first()
    const frame = await monitor.evaluate(canvas => canvas.toDataURL())
    // The Sample's video clip draws a thumbnail (titles draw none).
    const thumbnail = film.kit.getByTestId('film-clip-thumbnail').first()
    const thumb = await thumbnail.evaluate(canvas => canvas.toDataURL())
    const saved = await version(page)
    const held = object(trackId(track), clipId(second))
    const pane = film.kit.locator('.kui-collaboration-overlay')
    const mark = kind => pane.locator('[data-mark="' + kind + '"]').first()
    await setPeers(page, [{ ...peer, selection: [clipId(first)] }], [held])
    for (const kind of ['selection', 'lease']) {
      await expect(mark(kind)).toBeVisible()
      expect(await colouredPixels(page, mark(kind))).toBeGreaterThan(8)
    }
    await film.focus()
    await page.keyboard.press("ControlOrMeta+Alt+'")
    const field = film.kit.getByTestId('film-program-text-edit')
    await expect(field).toHaveValue('Opening title')
    await field.evaluate(el => { el.setSelectionRange(1, 4); el.dispatchEvent(new Event('select', { bubbles: true })) })
    await expect.poll(() => page.evaluate(() => window.devHost.presences.at(-1)?.textRange?.focus.offset)).toBe(4)
    const range = await page.evaluate(() => window.devHost.presences.at(-1).textRange)
    await setPeers(page, [{ ...peer, selection: [], textRange: range, caret: range.focus }], [])
    await expect(mark('caret')).toContainText(peer.name)
    expect(await colouredPixels(page, mark('caret'))).toBeGreaterThan(3)
    await expect(mark('range')).toBeVisible()
    expect(await version(page)).toEqual(saved)
    expect(await render()).toBe(exported)
    expect(await monitor.evaluate(canvas => canvas.toDataURL())).toBe(frame)
    expect(await thumbnail.evaluate(canvas => canvas.toDataURL())).toBe(thumb)
    await page.emulateMedia({ media: 'print' })
    await expect(mark('caret')).toBeHidden()
  })
}

test('film.collab.live clip, track and sequence refusal is atomic', async ({ film, page }) => {
  await film.open(room)
  const { first, second, track, sequence } = await titles(film)
  await film.command('timeline.select', { clips: [first] })
  const before = await version(page)
  const history = await film.history()
  const clip = object(trackId(track), clipId(first))
  for (const [scope, cmd, params] of [
    [clip, 'clip.rename', { clip: first, name: 'Blocked' }],
    [clip, 'edit.delete', { clips: [first] }],
    [clip, 'edit.rippleDelete', { clips: [second] }],
    [clip, 'sequence.deleteTrack', { track }],
    [clip, 'sequence.addTracks', { video: 1, audio: 0, videoAfter: 'first' }],
    [container(trackId(track)), 'clip.rename', { clip: first, name: 'Blocked' }],
    [container('sequence:' + sequence), 'clip.enable', { clips: [first, second] }],
  ]) {
    await setPeers(page, [peer], [scope])
    await film.attempt(cmd, params)
    await expect(page.locator('#status')).toContainText(peer.name)
    await expect(page.locator('#status span')).toHaveCSS('color', 'rgb(189, 71, 118)')
    expect(await version(page), cmd).toEqual(before)
    expect(await film.history(), cmd).toEqual(history)
  }
  await setPeers(page, [peer], [clip])
  const box = await film.kit.getByTestId('film-clip-' + first).boundingBox()
  const x = box.x + box.width / 2
  const y = box.y + box.height / 2
  await page.mouse.move(x, y)
  await page.mouse.down()
  await page.mouse.move(x + 65, y, { steps: 6 })
  await page.mouse.up()
  expect(await version(page)).toEqual(before)
  expect(await film.history()).toEqual(history)
  await film.command('clip.rename', { clip: second, name: 'Allowed' })
  expect(await version(page)).not.toEqual(before)
})

async function startPeer(page, sequence) {
  const capabilities = await page.evaluate(() => window.devHost.connection().capabilities)
  expect(capabilities).toContain('live-editing')
  expect(capabilities).toContain('touched-objects')
  await page.evaluate(async sequence => {
    const host = window.devHost
    const c = host.connection()
    const pending = await c.live.export()
    await c.live.accept(1, pending.changes)
    await c.save()
    const name = 'films/Sample.kfilm'
    const saved = host.history.kdmState(name)
    const { default: init, FilmDocument } = await import('/engine/kition_film_kit.js')
    await init()
    const writer = FilmDocument.openWithKdmState(name, new Uint8Array(host.files.get(name).bytes), new Uint8Array(saved.snapshot), new Uint8Array(saved.blobs))
    writer.startLive(1n)
    writer.execute('sequence.open', JSON.stringify({ id: sequence }))
    let seq = 1
    window.receiveFilmCommand = async (cmd, params) => {
      if (cmd === 'edit.delete') writer.execute('timeline.select', JSON.stringify({ clips: params.clips, linked: false }))
      writer.execute(cmd, JSON.stringify(params))
      const changes = writer.exportLive()
      if (!changes.length) throw Error('peer edit produced no changes')
      writer.acceptLive(BigInt(++seq), changes)
      await c.live.receive(seq, changes.slice().buffer, writer.blobs().slice().buffer)
    }
  }, sequence)
  return (cmd, params) => page.evaluate(([cmd, params]) => window.receiveFilmCommand(cmd, params), [cmd, params])
}

test('film.collab.live an edit whose trial run fails is refused with a notice', async ({ film, page }) => {
  await film.open(room)
  await titles(film)
  const before = await version(page)
  const history = await film.history()
  // The engine cannot tell what this edit changes (L4): nothing is written, and the person is told.
  await film.attempt('clip.rename', { clip: 999_999, name: 'Unknown' })
  await expect(page.locator('#status')).toContainText('could not tell what this edit changes')
  expect(await version(page)).toEqual(before)
  expect(await film.history()).toEqual(history)
})

test('film.collab.live incoming clip edits preserve the drag and composed title until removal', async ({ film, page }) => {
  await film.open(room)
  const { first, second, sequence } = await titles(film)
  const send = await startPeer(page, sequence)
  const clip = film.kit.getByTestId('film-clip-' + first)
  const box = await clip.boundingBox()
  const x = box.x + box.width / 2
  const y = box.y + box.height / 2
  const start = (await film.sequence()).video.flatMap(t => t.items).find(c => c.clip === first).start
  await page.mouse.move(x, y)
  await page.mouse.down()
  await page.mouse.move(x + 55, y, { steps: 6 })
  await send('clip.rename', { clip: second, name: 'Remote clip' })
  await page.mouse.up()
  await expect.poll(async () => (await film.sequence()).video.flatMap(t => t.items).find(c => c.clip === first).start).not.toBe(start)
  // The dragged title is in the picture again where it now starts.
  const moved = (await film.sequence()).video.flatMap(t => t.items).find(c => c.clip === first)
  await film.command('playhead.set', { time: moved.start + Math.floor(moved.duration / 2) })
  await film.command('timeline.select', { clips: [first] })
  await film.focus()
  await page.keyboard.press("ControlOrMeta+Alt+'")
  const field = film.kit.getByTestId('film-program-text-edit')
  await expect(field).toBeFocused()
  await field.evaluate(el => { el.setSelectionRange(1, 4); el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '序' })) })
  const viewport = await page.evaluate(() => window.devHost.presences.at(-1)?.viewport)
  await send('graphics.setText', { clip: second, text: 'End', layer: 0 })
  await expect(field).toBeFocused()
  expect(await field.evaluate(el => [el.value, el.selectionStart, el.selectionEnd])).toEqual(['Opening title', 1, 4])
  expect(await page.evaluate(() => window.devHost.presences.at(-1)?.viewport)).toEqual(viewport)
  await field.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '序' })))
  await send('edit.delete', { clips: [first] })
  await expect(field).toHaveCount(0)
  expect((await film.sequence()).selection).not.toContain(first)
  await expect(page.locator('#status')).toContainText(/removed|deleted/i)
})

/**
 * Fixes the order in which the kit's engine worker hears and answers, before the kit loads, and
 * keeps the notices the editor sends its host. A request that `filmOrder.hold` picks waits until a
 * peer's change is sent to the worker, and follows it at once. With `filmOrder.together` the answer
 * to that change waits for the held request's, and the editor hears both in one task.
 */
const orderEngine = page => page.addInitScript(() => {
  const order = window.filmOrder = { hold: null, held: 0, together: false, notices: [] }
  const post = MessagePort.prototype.postMessage
  MessagePort.prototype.postMessage = function(message, ...args) {
    if (message?.method === 'host/notify') order.notices.push(message.params.title)
    return post.call(this, message, ...args)
  }
  const waiting = []
  const answers = new Map()
  window.Worker = class extends window.Worker {
    postMessage(message, ...rest) {
      if (order.hold && message?.request && order.hold(message.request)) {
        order.hold = null
        order.held += 1
        waiting.push([message, rest])
        return
      }
      super.postMessage(message, ...rest)
      if (message?.request?.method !== 'liveReceive' || !waiting.length) return
      const [next, args] = waiting.shift()
      if (order.together) answers.set(message.id, null).set(next.id, null)
      super.postMessage(next, ...args)
    }
    set onmessage(listener) {
      super.onmessage = event => {
        if (!answers.has(event.data?.id)) return listener(event)
        answers.set(event.data.id, event)
        const events = [...answers.values()]
        if (events.includes(null)) return
        answers.clear()
        for (const each of events) listener(each)
      }
    }
  }
})

/** A peer and the person, whose text field is open on the first title; the peer's other title and the notices so far. */
async function editingTitle(film, page) {
  await orderEngine(page)
  await film.open(room)
  const { first, second, sequence } = await titles(film)
  const send = await startPeer(page, sequence)
  await film.command('playhead.set', { time: 6 * FRAME })
  await film.command('timeline.select', { clips: [first] })
  await film.focus()
  await page.keyboard.press("ControlOrMeta+Alt+'")
  const field = film.kit.getByTestId('film-program-text-edit')
  await expect(field).toBeFocused()
  const held = () => film.frame().evaluate(() => window.filmOrder.held)
  const removed = () => film.frame().evaluate(() => window.filmOrder.notices.filter(title => /removed/.test(title)))
  return { first, second, send, field, held, removed }
}

test('film.collab.live a title deleted while its typing is on the way is told as removed', async ({ film, page }) => {
  const { first, send, field, held, removed } = await editingTitle(film, page)
  await film.frame().evaluate(() => { window.filmOrder.hold = request => request.method === 'execute' && request.command === 'graphics.setText' })
  await page.keyboard.type('x')
  await expect.poll(held).toBe(1)
  // The engine takes the peer's delete first, then the typing, which finds no title and changes nothing.
  await send('edit.delete', { clips: [first] })
  await expect(field).toHaveCount(0)
  await expect(page.locator('#status')).toContainText('was removed by someone else')
  expect(await removed()).toHaveLength(1)
})

test('film.collab.live a title found deleted before its change is shown is told after that change', async ({ film, page }) => {
  const { first, second, send, field, held, removed } = await editingTitle(film, page)
  await film.frame().evaluate(() => {
    window.filmOrder.hold = request => request.method === 'invoke' && request.name === 'graphicLayers'
    window.filmOrder.together = true
  })
  // The peer's typing in the other title has the picture's titles read again; that read reaches the
  // engine right after the peer's delete, and its answer comes with the delete's.
  await send('graphics.setText', { clip: second, text: 'End', layer: 0 })
  await expect.poll(held).toBe(1)
  await send('edit.delete', { clips: [first] })
  await expect(field).toHaveCount(0)
  // The host's status shows what it heard last: the change, then the notice about it.
  await expect(page.locator('#status')).toContainText('was removed by someone else')
  expect(await removed()).toHaveLength(1)
})

test('film.collab.live deleting the title one is editing tells nobody it was removed', async ({ film, page }) => {
  const { first, field, removed } = await editingTitle(film, page)
  await page.keyboard.type('x')
  await expect(field).toHaveValue('x')
  await film.command('edit.delete')
  await expect(field).toHaveCount(0)
  expect((await film.sequence()).video.flatMap(t => t.items).some(c => c.clip === first)).toBe(false)
  expect(await removed()).toEqual([])
})

test('film.collab.live a saved checkpoint reopens without notifying another edit', async ({ film, page }) => {
  // Count before the editor module loads. A subscriber attached after open could miss the defect.
  await page.addInitScript(() => {
    window.filmKdmStateChanges = 0
    window.filmOpenInstance = crypto.randomUUID()
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function(message, ...args) {
      if (message?.method === 'kdmState/changed') window.filmKdmStateChanges++
      return post.call(this, message, ...args)
    }
  })
  await film.open(room)
  await titles(film)
  await expect.poll(() => film.frame().evaluate(() => window.filmKdmStateChanges)).toBeGreaterThan(0)
  const saved = await page.evaluate(async () => {
    const c = window.devHost.connection()
    const batch = await c.live.export()
    await c.live.accept(1, batch.changes)
    await c.save()
    return Array.from(new Uint8Array(await c.kdmState.version()))
  })
  const instance = await film.frame().evaluate(() => window.filmOpenInstance)
  await page.evaluate(() => window.devHost.reload())
  await expect.poll(() => film.kit.locator('body').evaluate(() => window.filmOpenInstance)).not.toBe(instance)
  await film.kit.getByTestId('film-program-zoom').waitFor()
  expect(await version(page)).toEqual(saved)
  expect(await page.evaluate(async () => (await window.devHost.connection().live.export()).changes.byteLength)).toBe(0)
  expect(await film.frame().evaluate(() => window.filmKdmStateChanges)).toBe(0)
})
