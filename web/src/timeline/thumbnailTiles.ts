// Pure, so `node --test` runs it.

/** Which pictures a video clip shows on the Timeline: its first frame, its first and last, or frames side by side along it. */
export type ThumbnailMode = 'head' | 'headAndTail' | 'continuous'

export const THUMBNAIL_MODES: readonly ThumbnailMode[] = ['head', 'headAndTail', 'continuous']

/** Most pictures one clip draws; only those in view are drawn, so a clip reaches this on no screen there is. */
const MAX_TILES = 256

/** One picture after the head's: where it starts in the clip's picture area, how wide it is drawn, and the time into the clip it shows. */
export type Tile = { key: string; x: number; width: number; offset: number }

/** The widths a small picture is asked at (points): the next one up from its drawn width, so a taller track asks again only now and then. */
const WIDTHS = [40, 80, 112, 160]

export function tileRequest(width: number, dpr: number) {
  return Math.round((WIDTHS.find((each) => each >= width) ?? 160) * dpr)
}

type TilesOf = {
  mode: ThumbnailMode
  /** The clip's picture area, in points, and the clip's length in seconds (before a drag that is under way, whose tail keeps its picture). */
  width: number
  duration: number
  /** A picture's width at the row's height. */
  tile: number
  /** The part of the picture area in view. */
  from: number
  to: number
  /** Points per second now, and where the zoom began: a zoom under way stretches the pictures it has rather than asking for others at every step. */
  pps: number
  settled: number
  /** How far a drag has cut the head (seconds, negative where it grew): the pictures stay with their media. */
  cut?: number
}

/**
 * The pictures a clip shows besides its head's. A continuous strip lies on a grid that starts at
 * the clip's head, so scrolling only brings in new pictures. A clip with no room for two shows its
 * head only.
 */
export function thumbnailTiles({ mode, width, duration, tile, from, to, pps, settled, cut = 0 }: TilesOf): Tile[] {
  if (mode === 'head' || !(tile >= 1) || !(width > 0) || !(pps > 0) || !(settled > 0)) return []
  if (mode === 'headAndTail') return width >= 2 * tile ? [{ key: 'tail', x: width - tile, width: tile, offset: duration }] : []
  const drawn = (tile * pps) / settled
  const shift = cut * pps
  const first = Math.floor((Math.max(from, 0) + shift) / drawn)
  const end = Math.ceil((Math.min(to, width) + shift) / drawn)
  const tiles: Tile[] = []
  for (let k = first; k < end && tiles.length < MAX_TILES; k += 1) {
    if (k !== 0) tiles.push({ key: String(k), x: k * drawn - shift, width: drawn, offset: (k * tile) / settled })
  }
  return tiles
}

type Source = { sourceIn: number; sourceOut: number; speed: number; reverse: boolean }

/** The frame of its media (at the sequence's rate) a clip shows `offset` seconds in, or with `last` the one it shows just before then. */
export function sourceFrame(clip: Source, offset: number, fps: number, last = false) {
  const speed = Math.abs(clip.speed)
  const seconds = clip.reverse ? clip.sourceOut - offset * speed : clip.sourceIn + offset * speed
  // The media's time at that moment lies between two frames: forwards the later one is next, backwards the earlier.
  const before = clip.reverse !== last ? 1 : 0
  return Math.max(0, Math.round(seconds * fps) - before)
}

/** How much of `clip`'s head a drag has cut, in seconds of the Timeline, from the media it leaves (`edited`). */
export function headCut(clip: Source, edited: Source) {
  const speed = Math.abs(clip.speed) || 1
  return (clip.reverse ? clip.sourceOut - edited.sourceOut : edited.sourceIn - clip.sourceIn) / speed
}
