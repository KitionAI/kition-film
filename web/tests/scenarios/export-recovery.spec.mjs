import { test, expect, holdWorkerCall, tinyMovie } from './fixtures.mjs'

test('F27 a host storage failure reports the error, preserves the document, and allows a fresh export', async ({ film, page }) => {
  await film.open()
  await tinyMovie(film)
  const before = await film.details()
  const history = await film.history()
  await page.evaluate(() => {
    const files = window.devHost.files
    const set = files.set
    files.set = function(path, value) {
      if (path.endsWith('.mp4') && path.startsWith('films/')) {
        files.set = set
        throw new Error('Review simulated storage full')
      }
      return set.call(this, path, value)
    }
  })
  await film.exportMovie()
  // The failure stays in the export dialog, with its values (KitCommon CM-F12).
  await expect(film.kit.getByTestId('film-export-dialog-error')).toContainText('Review simulated storage full')
  await expect(film.kit.getByTestId('film-export-dialog-progress')).toHaveCount(0)
  expect(await page.evaluate(() => window.devHost.files.has('films/Sample.mp4'))).toBe(false)
  expect(await film.details()).toEqual(before)
  expect(await film.history()).toEqual(history)
  await film.exportMovie()
  await expect.poll(() => page.evaluate(() => window.devHost.files.has('films/Sample.mp4')), { timeout: 30_000 }).toBe(true)
  await expect(film.kit.getByTestId('film-export-dialog-progress')).toHaveCount(0)
})

test('F28 permission revoke/restore during export byte transfer cancels the old export intent', async ({ film, page }) => {
  await film.open()
  await tinyMovie(film)
  const gate = await holdWorkerCall(film, 'takeOutput')
  await film.exportMovie()
  await gate.wait()
  await film.configure({ disable: ['command:file.export'] })
  await film.configure({ disable: [] })
  await gate.release()
  await expect(film.kit.getByTestId('film-export-dialog-progress')).toHaveCount(0)
  expect(await page.evaluate(() => window.devHost.files.has('films/Sample.mp4'))).toBe(false)
  await film.exportMovie()
  await expect.poll(() => page.evaluate(() => window.devHost.files.has('films/Sample.mp4')), { timeout: 30_000 }).toBe(true)
})
