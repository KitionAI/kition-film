import { test, expect, editState, TICKS, holdWorkerCommandReply } from './fixtures.mjs'

for (const [keys, clear, shortcut] of [
  [['i'], 'marker.clearIn', 'ControlOrMeta+Shift+i'],
  [['o'], 'marker.clearOut', 'ControlOrMeta+Shift+o'],
  [['i', 'o'], 'marker.clearInOut', null],
]) {
  test(`F97 ${clear} follows pending Source marks and retains undo/redo order`, async ({ film, page }) => {
    await film.open()
    await film.command('file.newProject', { name: 'Pending marks then clear' })
    await film.command('sequence.new', { width: 64, height: 36, fps: 24 })
    const item = (await film.command('item.newBarsAndTone', { duration: { seconds: 10 } })).item
    await film.command('source.open', { id: item })
    await film.command('project.setMarks', { id: item, markIn: TICKS, markOut: 9 * TICKS })
    await film.command('source.setPlayhead', { time: { seconds: 3 } })
    await expect(film.kit.getByTestId('film-source-time')).toHaveText('00:00:03:00')
    await film.kit.getByTestId('film-source').click()
    await film.focus()
    await film.frame().evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    const before = await film.history(), sequence = editState(await film.sequence())
    const gate = await holdWorkerCommandReply(film, 'source.inspect')
    await page.keyboard.press(keys[0])
    await gate.wait()
    await film.frame().evaluate(() => {
      const post = Worker.prototype.postMessage
      window.markOrder = []
      Worker.prototype.postMessage = function(message, ...rest) {
        if (message?.request?.method === 'execute' && message.request.command.startsWith('marker.')) window.markOrder.push(message.request.command)
        return post.call(this, message, ...rest)
      }
    })
    for (const key of keys.slice(1)) await page.keyboard.press(key)
    if (shortcut) await page.keyboard.press(shortcut)
    else await film.menu(clear)
    await gate.release()
    const expectedOrder = [...keys.map(k => k === 'i' ? 'marker.markIn' : 'marker.markOut'), clear]
    await expect.poll(() => film.frame().evaluate(() => window.markOrder)).toEqual(expectedOrder)
    const cleared = { markIn: keys.includes('i') ? null : TICKS, markOut: keys.includes('o') ? null : 9 * TICKS }
    const readMarks = async () => { const s = await film.command('source.inspect'); return { markIn: s.markIn, markOut: s.markOut } }
    await expect.poll(readMarks).toEqual(cleared)
    expect((await film.history()).undo).toHaveLength(before.undo.length + keys.length + 1)
    await film.undo()
    await expect.poll(readMarks).toEqual({ markIn: keys.includes('i') ? 3 * TICKS : TICKS, markOut: keys.includes('o') ? 3 * TICKS : 9 * TICKS })
    await film.redo()
    await expect.poll(readMarks).toEqual(cleared)
    expect(editState(await film.sequence())).toEqual(sequence)
    await film.saveReopen()
    await film.command('source.open', { id: item })
    expect(await readMarks()).toEqual(cleared)
  })
}
