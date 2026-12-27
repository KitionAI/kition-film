import { test, expect, clips, editState } from './fixtures.mjs'

test('an effect of a clip on a locked track is kept, and the status bar says why; unlocked, the same click changes it', async ({ film }) => {
  await film.open()
  const clip = clips(await film.sequence())[0].clip
  await film.command('effect.setParam', { clip, effect: 'motion', param: 'rotation', value: 15 })
  await film.command('timeline.select', { clips: [clip] })
  await film.kit.getByTestId('film-track-V1-lock').click()
  await expect.poll(async () => (await film.sequence()).video[0].locked).toBe(true)
  const before = editState(await film.sequence()), history = await film.history()

  // Properties: Reset Effect of Motion (the Transform section).
  const reset = film.kit.getByTestId('film-props-transform-reset')
  await reset.click()
  await expect(film.kit.getByTestId('film-message')).toContainText('track is locked')
  // What the Effects panel, Effect Controls and the mask tools run.
  for (const [command, params] of [
    ['effect.apply', { clips: [clip], effect: 'gaussianBlur' }],
    ['effect.setParam', { clip, effect: 'motion', param: 'rotation', value: 30 }],
    ['effect.toggleAnimation', { clip, effect: 'motion', param: 'rotation' }],
    ['mask.add', { clip, effect: 'opacity', shape: 'ellipse' }],
  ]) expect(await film.attempt(command, params), command).toContain('track is locked')
  expect(editState(await film.sequence())).toEqual(before)
  expect(await film.history()).toEqual(history)

  await film.kit.getByTestId('film-track-V1-lock').click()
  await expect.poll(async () => (await film.sequence()).video[0].locked).toBe(false)
  const unlocked = editState(await film.sequence())
  await reset.click()
  await expect.poll(async () => editState(await film.sequence())).not.toEqual(unlocked)
  await film.undo()
  await expect.poll(async () => editState(await film.sequence())).toEqual(unlocked)
})
