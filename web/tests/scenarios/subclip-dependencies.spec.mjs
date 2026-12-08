import { test, expect, clips, editState, TICKS } from './fixtures.mjs'

/** One frame of this test's 24 fps sequences, in ticks: sequence.inspect gives times in ticks. */
const FRAME = 254_016_000_000 / 24

for (const removeBin of [false, true]) {
  test(`F57 deleting a subclip's ${removeBin ? 'parent bin' : 'parent source'} refuses atomically; explicit deletion and undo restore usable media`, async ({ film, page }) => {
    await film.open()
    await film.command('file.newProject', { name: 'Subclip dependencies' })
    await film.command('sequence.new', { name: 'Subclip', width: 64, height: 36, fps: 24, video: 1, audio: 0 })
    const { item: parent } = await film.command('item.newColorMatte', { color: { rgb: '#FF0000' }, duration: { seconds: 2 } })
    const { item: subclip } = await film.command('clip.makeSubclip', { item: parent, startFrame: 12, endFrame: 24, name: 'Half-second excerpt' })
    const { bin } = await film.command('bin.add', { name: 'Originals' })
    await film.command('project.moveToBin', { items: [parent], bin })
    await film.command('timeline.place', { item: subclip, time: { seconds: 0 } })
    const timeline = editState(await film.sequence())
    expect(clips(await film.sequence()).map(clip => [clip.item, clip.start / FRAME, clip.duration / FRAME, clip.sourceIn])).toEqual([[subclip, 0, 12, TICKS / 2]])
    await film.command('project.select', { items: [removeBin ? bin : parent] })
    const history = await film.history()
    const project = await film.command('project.items')
    const error = await film.attempt('project.delete')
    expect(error).toContain('subclip')
    expect(await film.history()).toEqual(history)
    expect(await film.command('project.items')).toEqual(project)
    expect(editState(await film.sequence())).toEqual(timeline)
    await film.command('project.select', { items: [removeBin ? bin : parent, subclip] })
    await film.command('project.delete')
    expect(clips(await film.sequence())).toEqual([])
    await film.undo()
    await expect.poll(async () => editState(await film.sequence())).toEqual(timeline)
    await film.saveReopen()
    expect(editState(await film.sequence())).toEqual(timeline)
    await film.command('source.open', { item: subclip })
    await film.command('source.inspect')
    await film.command('playhead.set', { frame: 6 })
    // Check the real raster still resolves the parent after history and persistence.
    await expect.poll(() => film.kit.getByTestId('film-program').evaluate(program => {
      const canvas = program.querySelector('canvas')
      return Array.from(canvas.getContext('2d').getImageData(Math.floor(canvas.width / 2), Math.floor(canvas.height / 2), 1, 1).data)
    })).toEqual([255, 0, 0, 255])
  })
}
