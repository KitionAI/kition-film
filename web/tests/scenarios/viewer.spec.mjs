// A viewer's editor (Kit UI protocol UI-K7: the host opens the project read-only, `role=viewer` in
// the development host): nothing on screen invites an edit, and looking at the project (playing,
// stepping, zooming, selecting) writes nothing. A person's mouse and keys only.
import { test, expect, clips, editState } from './fixtures.mjs'

/** The project file's version as the development host keeps it: a write moves it. */
const version = (film) => film.page.evaluate(() => window.devHost.files.get('films/Sample.kfilm')?.version)
const tool = (film, id) => film.kit.locator(`[data-testid="film-tools"] [data-kit-ui-id="tool:${id}"]`)

test('V1 viewer: the Tools panel, track headers, Timeline toolbar and transports offer no edit; a tool key changes nothing', async ({ film, page }) => {
  await film.open('&role=viewer')
  // The Tools panel: Selection and Hand (Zoom in Hand's flyout), no tool that edits.
  await expect(tool(film, 'Selection')).toBeVisible()
  await expect(tool(film, 'Hand')).toBeVisible()
  for (const id of ['TrackSelectForward', 'Ripple', 'Razor', 'Slip', 'Pen', 'Type']) await expect(tool(film, id)).toHaveCount(0)
  await film.focus()
  await page.keyboard.press('c')
  await expect(film.kit.getByTestId('film-tools')).toHaveAttribute('data-active', 'Selection')
  await expect(film.kit.getByTestId('film-message')).toHaveCount(0)
  // Track headers: the track's label, none of its toggles.
  await expect(film.kit.getByTestId('film-track-V1-label')).toHaveText('V1')
  for (const control of ['V1-patch', 'V1-lock', 'V1-target', 'V1-sync', 'V1-output', 'A1-mute', 'A1-solo']) await expect(film.kit.getByTestId(`film-track-${control}`)).toHaveCount(0)
  // The Timeline's toolbar: Display Settings only.
  for (const id of ['nest', 'snap', 'linked', 'marker']) await expect(film.kit.getByTestId(`film-timeline-${id}`)).toHaveCount(0)
  await expect(film.kit.getByTestId('film-timeline-settings')).toBeVisible()
  // The Program monitor's transport: playing and going, no marking, lifting or extracting.
  await expect(film.kit.getByTestId('film-program-transport-playback.toggle')).toBeVisible()
  await expect(film.kit.getByTestId('film-program-transport-playhead.stepForward')).toBeVisible()
  for (const id of ['marker.add', 'marker.markIn', 'marker.markOut', 'sequence.lift', 'sequence.extract']) await expect(film.kit.getByTestId(`film-program-transport-${id}`)).toHaveCount(0)
  // The Project panel: no import, new bin, new item, clear or automate, and no Find dialog.
  for (const id of ['import', 'new-bin', 'new-item', 'delete', 'automate', 'find', 'footer-find']) await expect(film.kit.getByTestId(`film-project-${id}`)).toHaveCount(0)
})

test('V2 viewer: a clip press selects it but neither moves nor trims it; a right-click opens no menu; Delete, Cmd+X and Cmd+V do nothing and say nothing', async ({ film, page }) => {
  await film.open('&role=viewer')
  const before = await film.sequence()
  const written = await version(film)
  const clip = clips(before)[0]
  const box = await film.kit.getByTestId(`film-clip-${clip.clip}`).boundingBox()
  // A drag of the body and of the tail: nothing moves.
  await page.mouse.move(box.x + box.width * 0.45, box.y + 10)
  await page.mouse.down()
  await page.mouse.move(box.x + box.width * 0.45 + 75, box.y + 10, { steps: 6 })
  await page.mouse.up()
  await page.mouse.move(box.x + box.width - 3, box.y + box.height / 2)
  await page.mouse.down()
  await page.mouse.move(box.x + box.width * 0.75 - 3, box.y + box.height / 2, { steps: 6 })
  await page.mouse.up()
  // A click selects.
  await film.kit.getByTestId(`film-clip-${clip.clip}`).click({ position: { x: 30, y: 10 } })
  await expect.poll(async () => (await film.sequence()).selection).toContain(clip.clip)
  // A right-click: no clip menu.
  await film.kit.getByTestId(`film-clip-${clip.clip}`).click({ position: { x: 30, y: 10 }, button: 'right' })
  await expect(film.kit.getByTestId('film-clip-menu')).toHaveCount(0)
  await page.keyboard.press('Escape')
  await film.focus()
  for (const key of ['Backspace', 'Delete', 'ControlOrMeta+x', 'ControlOrMeta+v']) await page.keyboard.press(key)
  // A command after them flushes anything queued before the document is read.
  await film.command('playhead.set', { time: { seconds: 0 } })
  expect(editState(await film.sequence())).toEqual(editState(before))
  await expect(film.kit.getByTestId('film-message')).toHaveCount(0)
  expect(await version(film)).toBe(written)
})

test("V3 viewer: Properties shows the selected clip's values as text, with no field, keyframe button or reset", async ({ film }) => {
  await film.open('&role=viewer')
  const clip = clips(await film.sequence())[0]
  await film.kit.getByTestId(`film-clip-${clip.clip}`).click({ position: { x: 30, y: 10 } })
  const properties = film.kit.getByTestId('film-properties')
  await expect(properties).toBeVisible()
  await expect(properties.getByTestId('film-props-motion-position-row')).toBeVisible()
  await expect(properties.locator('.film-ec-readonly').first()).toBeVisible()
  await expect(properties.locator('input, textarea, select, [role="spinbutton"], [role="slider"]')).toHaveCount(0)
  await expect(properties.locator('[data-kit-ui-id="control:effect.addKeyframe"], [data-kit-ui-id="control:effect.reset"]')).toHaveCount(0)
})

test("V4 viewer: playing, stepping and moving the Timeline's zoom bar write nothing", async ({ film, page }) => {
  await film.open('&role=viewer')
  const written = await version(film)
  const before = await film.details()
  await film.kit.getByTestId('film-program-transport-playhead.stepForward').click()
  await expect.poll(async () => (await film.details()).playhead).toBeGreaterThan(before.playhead)
  await film.kit.getByTestId('film-program-transport-playback.toggle').click()
  await page.waitForTimeout(300)
  await film.kit.getByTestId('film-program-transport-playback.toggle').click()
  const ruler = await film.kit.getByTestId('film-timeline-zoombar').boundingBox()
  await page.mouse.click(ruler.x + ruler.width / 2, ruler.y + ruler.height / 2)
  await film.command('playhead.set', { time: { seconds: 0 } })
  expect(editState(await film.sequence())).toEqual(editState(before.sequence))
  expect(await version(film)).toBe(written)
  await expect(film.kit.getByTestId('film-message')).toHaveCount(0)
})
