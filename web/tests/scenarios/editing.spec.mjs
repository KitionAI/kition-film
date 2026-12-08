import { test, expect, clips, editState, TICKS } from './fixtures.mjs'

/** One frame of the opened project's 23.976 fps sequence, in ticks: sequence.inspect gives times in ticks. */
const FRAME = (254_016_000_000 * 1001) / 24000

test('F17 a huge forward frame step never wraps backward and the editor remains usable', async ({ film }) => {
  await film.open()
  await film.command('playhead.set', { frame: 2400 })
  const before = await film.details()
  await film.command('playhead.step', { frames: 9_223_372_036_854_775_000 })
  expect((await film.details()).playhead).toBeGreaterThanOrEqual(before.playhead)
  await film.command('playhead.set', { frame: 24 })
  await film.command('sequence.addEdit', {})
  expect(clips(await film.sequence())).toHaveLength(2)
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(before.sequence))
})

test('F01 razor splits linked picture and sound; undo, redo and save/reopen preserve the edit', async ({ film, page }) => {
  await film.open()
  const before = await film.sequence()
  const clip = clips(before)[0]
  const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
  await film.focus()
  await page.keyboard.press('c')
  await expect(film.kit.getByTestId('film-tools')).toHaveAttribute('data-active', 'Razor')
  await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.5)
  await expect.poll(async () => clips(await film.sequence()).length).toBe(clips(before).length + 1)
  const after = await film.sequence()
  expect(clips(after, 'audio')).toHaveLength(clips(before, 'audio').length + 1)
  expect(clips(after).reduce((sum, item) => sum + item.duration, 0)).toBe(clips(before).reduce((sum, item) => sum + item.duration, 0))
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(before))
  await film.redo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(after))
  await film.saveReopen()
  expect(editState(await film.sequence())).toEqual(editState(after))
})

test('F02 denied timeline move cannot mutate via pointer; lifting the restriction permits a fresh gesture', async ({ film, page }) => {
  await film.open()
  const before = await film.sequence()
  const clip = clips(before)[0]
  const drag = async () => {
    const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
    await page.mouse.move(box.x + box.width * 0.45, box.y + 10)
    await page.mouse.down()
    await page.mouse.move(box.x + box.width * 0.45 + 75, box.y + 10, { steps: 6 })
    await page.mouse.up()
  }
  await film.configure({ disable: ['command:timeline.move'] })
  await drag()
  await expect(film.kit.getByTestId('film-message')).toBeVisible()
  expect(editState(await film.sequence())).toEqual(editState(before))
  await film.configure({ disable: [] })
  await drag()
  await expect.poll(async () => clips(await film.sequence()).find(item => item.clip === clip.clip)?.start).not.toBe(clip.start)
})

test('F03 revoking then restoring move permission cancels the held drag', async ({ film, page }) => {
  await film.open()
  const before = await film.sequence()
  const clip = clips(before)[0]
  const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
  await page.mouse.move(box.x + box.width * 0.45, box.y + 10)
  await page.mouse.down()
  await page.mouse.move(box.x + box.width * 0.45 + 75, box.y + 10, { steps: 6 })
  await film.configure({ disable: ['command:timeline.move'] })
  await film.configure({ disable: [] })
  await page.mouse.up()
  // A subsequent command flushes queued pointer commands before inspecting the document.
  await film.command('playhead.set', { time: { seconds: 0 } })
  expect(editState(await film.sequence())).toEqual(editState(before))
})

test('F04 viewer can seek but cannot cut the timeline through keys or the razor', async ({ film, page }) => {
  await film.open('&role=viewer')
  const before = await film.sequence()
  await film.command('playhead.set', { time: { seconds: 1 } })
  await film.focus()
  await page.keyboard.press('ControlOrMeta+k')
  await page.keyboard.press('c')
  const clip = clips(before)[0]
  const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
  await page.mouse.click(box.x + box.width / 2, box.y + 10)
  await film.command('playhead.set', { frame: 12 })
  expect(editState(await film.sequence())).toEqual(editState(before))
  expect((await film.details()).playhead).toBe(TICKS * 1001 / 24000 * 12)
})

test('F09 trimming a clip tail trims its linked sound by twelve frames and survives history/reopen', async ({ film, page }) => {
  await film.open()
  const before = await film.sequence()
  const clip = clips(before)[0]
  const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
  await page.mouse.move(box.x + box.width - 3, box.y + box.height / 2)
  await page.mouse.down()
  await page.mouse.move(box.x + box.width * 0.75 - 3, box.y + box.height / 2, { steps: 6 })
  await page.mouse.up()
  await expect.poll(async () => clips(await film.sequence())[0].duration / FRAME).toBe(36)
  const after = await film.sequence()
  expect(clips(after, 'audio')[0].duration / FRAME).toBe(36)
  expect(clips(after)[0].sourceIn).toBe(clip.sourceIn)
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(before))
  await film.redo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(after))
  await film.saveReopen()
  expect(editState(await film.sequence())).toEqual(editState(after))
})

test('F10 add-edit respects a locked video track while splitting unlocked sound', async ({ film, page }) => {
  await film.open()
  await film.kit.getByTestId('film-track-V1-lock').click()
  await expect.poll(async () => (await film.sequence()).video[0].locked).toBe(true)
  await film.command('playhead.set', { frame: 24 })
  const before = await film.sequence()
  await film.focus()
  await page.keyboard.press('ControlOrMeta+k')
  await expect.poll(async () => clips(await film.sequence(), 'audio').length).toBe(2)
  const after = await film.sequence()
  expect(after.video).toEqual(before.video)
  expect(clips(after, 'audio').map(clip => clip.duration / FRAME)).toEqual([24, 24])
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(before))
  await film.redo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(after))
  await film.saveReopen()
  expect(editState(await film.sequence())).toEqual(editState(after))
})

test('F11 keyboard Delete removes selected linked clips; undo restores source ranges for save/reopen', async ({ film, page }) => {
  await film.open()
  const before = await film.sequence()
  const clip = clips(before)[0]
  await film.kit.getByTestId(`film-clip-${clip.clip}`).click({ position: { x: 30, y: 10 } })
  await expect.poll(async () => (await film.sequence()).selection.length).toBe(2)
  await page.keyboard.press('Backspace')
  await expect.poll(async () => clips(await film.sequence()).length).toBe(0)
  expect(clips(await film.sequence(), 'audio')).toHaveLength(0)
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(editState(before))
  // The reference editor also leaves the restored clips unselected after Clear/Undo.
  expect((await film.sequence()).selection).toEqual([])
  await film.saveReopen()
  expect(editState(await film.sequence())).toEqual(editState(before))
})
