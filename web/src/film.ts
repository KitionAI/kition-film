import type { KitEngineInfo, RasterRect } from '@kition/base/editor'
import { percentOf } from './displayUnits.ts'

/** An effect on a clip, as `inspect()` summarizes it (Effect Controls reads the full list with `clipEffects`). */
export type FilmEffectSummary = { effect: string; enabled: boolean; masks: number; keyframed: string[] }

/** One clip on a track, in seconds. */
export type FilmClip = {
  id: number
  /** The project item it plays. */
  item: number
  name: string
  start: number
  duration: number
  /** Where it starts and ends in its source, in seconds. */
  sourceIn: number
  sourceOut: number
  speed: number
  reverse: boolean
  /** Its link group (a video clip and its audio share one), or null. */
  link: number | null
  enabled: boolean
  gain: number
  label: string
  selected: boolean
  effects: FilmEffectSummary[]
  /** The Volume effect's level, in dB, which the Volume line shows. */
  volume: number
  /** The Volume level's keyframes: timeline time (seconds), media time (ticks), level (dB), in time order. */
  volumeKeys: Array<{ time: number; mediaTime: number; value: number }>
  /** Its time interpolation (`frameSampling`, `frameBlending`, `opticalFlow`), or null when the engine does not say. */
  timeInterpolation: string | null
}

/**
 * A transition on a track, in seconds: the clips it joins (`from` ends at the cut, `to` starts
 * there; one of them is null at a free clip end), its settings as `{param: value}`, and whether it
 * plays reversed.
 */
export type FilmTransition = { id: number; effect: string; start: number; duration: number; from: number | null; to: number | null; params: Record<string, unknown>; reverse: boolean }

export type FilmTrack = {
  id: number
  name: string
  kind: 'video' | 'audio'
  locked: boolean
  muted: boolean
  solo: boolean
  syncLock: boolean
  enabled: boolean
  clips: FilmClip[]
  transitions: FilmTransition[]
}

/** A sequence marker, in seconds. */
export type FilmMarker = { id: number; start: number; duration: number; kind: string; name: string; comment: string; color: string }

/** A split edit's marks (J and L cuts), in seconds, each null when unset. */
export type FilmSplit = { videoIn: number | null; videoOut: number | null; audioIn: number | null; audioOut: number | null }

/**
 * A project item in a bin. `stamp`: what a media item's pictures (a subclip's: its parent's) are
 * drawn from, as upstream's `item_revision` (its file, whether it is offline, its proxy shown);
 * its thumbnails are keyed on it, so they draw again after Make Offline or Link Media.
 */
/**
 * A project item's kind as the engine's reads give it (`inspect`'s bins, `project.items` rows, the
 * Info panel): a media item by its media kind, a sequence as `multicamSequence`, `mergedClip` or
 * `sequence`, else `subclip`, `adjustment` or `graphic`.
 */
export type ItemKind = 'movie' | 'audioOnly' | 'still' | 'imageSequence' | 'synthetic' | 'multicamSequence' | 'mergedClip' | 'sequence' | 'subclip' | 'adjustment' | 'graphic'

/** The Media Type text a person sees for each item kind. */
const ITEM_KIND_LABELS: Record<ItemKind, string> = {
  movie: 'Movie',
  audioOnly: 'Audio',
  still: 'Still Image',
  imageSequence: 'Image Sequence',
  synthetic: 'Synthetic',
  multicamSequence: 'Multi-Camera Source Sequence',
  mergedClip: 'Merged Clip',
  sequence: 'Sequence',
  subclip: 'Subclip',
  adjustment: 'Adjustment Layer',
  graphic: 'Graphic',
}

/** The Media Type text shown for an item kind (an unknown word is shown as it is). */
export const itemKindLabel = (kind: string | null | undefined) => (kind == null ? '' : (ITEM_KIND_LABELS[kind as ItemKind] ?? kind))

/** Whether an item kind is a media item's (footage, audio, a still, an image sequence, a generator). */
export const isMediaKind = (kind: string | null | undefined) => kind === 'movie' || kind === 'audioOnly' || kind === 'still' || kind === 'imageSequence' || kind === 'synthetic'

/** Whether an item kind is a sequence's (also a multi-camera source sequence and a merged clip). */
export const isSequenceKind = (kind: string | null | undefined) => kind === 'sequence' || kind === 'multicamSequence' || kind === 'mergedClip'

export type FilmProjectItem = { item: number; name: string; kind: string; duration: number; label: string; stamp?: string }
/** A bin and what it holds, in the project's order. */
export type FilmBin = { id: number; name: string; children: Array<FilmProjectItem | FilmBin> }

/** A search bin (File ▸ New ▸ Search Bin): a saved query and the items it matches now (`project.searchBins`). */
export type FilmSearchBin = { bin: number; name: string; items: number[] }

/** What the Film editor shows about the open project. */
export type FilmInfo = {
  name: string
  /** The project's name (the Project panel's root bin). */
  project: string
  width: number
  height: number
  fps: number
  /** One frame, in seconds. */
  frame: number
  dropFrame: boolean
  /** The sequence's audio sample rate, in Hz. */
  sampleRate: number
  duration: number
  playhead: number
  tracks: FilmTrack[]
  selection: number[]
  /** The sequence's In and Out marks, in seconds, or null. */
  in: number | null
  out: number | null
  markers: FilmMarker[]
  split: FilmSplit
  /** The project's bins and items. */
  root: FilmBin | null
  /** The item open in the Source monitor, or null. */
  sourceItem: number | null
  activeSequence: number | null
  sequenceSizes: Record<string, { width: number; height: number }>
  canUndo: boolean
  canRedo: boolean
  summary: string
  /** The engine's time unit, for commands that take ticks. */
  ticksPerSecond: number
  /** Project Settings ▸ General's Title and Action Safe Areas, (horizontal, vertical) percent: what Safe Margins draw. */
  safeAreas: SafeAreas
}

/** The Title and Action Safe Areas, each (horizontal, vertical) percent of the picture left outside it. */
export type SafeAreas = { title: [number, number]; action: [number, number] }
/** The project's default safe areas (upstream's 80% title and 90% action). */
export const DEFAULT_SAFE_AREAS: SafeAreas = { title: [20, 20], action: [10, 10] }

/** An inspected safe area, `{ horizontal, vertical }`, as a pair; `fallback` for a missing or malformed one. */
function areaOf(raw: unknown, fallback: [number, number]): [number, number] {
  if (!raw || typeof raw !== 'object') return fallback
  const { horizontal, vertical } = raw as { horizontal?: unknown; vertical?: unknown }
  const [h, v] = [Number(horizontal), Number(vertical)]
  // The engine answers ratios of the frame; the monitors draw percent.
  return Number.isFinite(h) && Number.isFinite(v) ? [percentOf(h), percentOf(v)] : fallback
}

type InspectedItem = {
  clip?: number
  item?: number
  name?: string
  start?: number
  duration?: number
  sourceIn?: number
  sourceOut?: number
  speed?: number
  reverse?: boolean
  link?: number | null
  enabled?: boolean
  gain?: number
  label?: string
  timeInterpolation?: string
  effects?: Array<{ effect?: string; enabled?: boolean; masks?: number; params?: Record<string, { keyframes?: unknown[]; value?: unknown }> }>
}

type InspectedTrack = {
  id?: number
  name?: string
  locked?: boolean
  muted?: boolean
  solo?: boolean
  syncLock?: boolean
  enabled?: boolean
  items?: InspectedItem[]
  transitions?: Array<{ id?: number; effect?: string; start?: number; duration?: number; from?: number | null; to?: number | null; params?: Record<string, unknown> | null; reverse?: boolean }>
}

type InspectedBin = { id?: number; item?: number; name?: string | null; kind?: string | null; duration?: number | null; label?: string | null; stamp?: string | null; children?: InspectedBin[] }

type Inspected = {
  sequenceSizes?: FilmInfo['sequenceSizes']
  canUndo?: boolean
  canRedo?: boolean
  project?: { name?: string; root?: InspectedBin; activeSequence?: number | null; sourceItem?: number | null; safeAreas?: { title?: unknown; action?: unknown } }
  sequence?: {
    name?: string
    settings?: { width?: number; height?: number; frameRate?: { numerator?: number; denominator?: number }; dropFrame?: boolean; sampleRate?: number }
    duration?: number
    video?: InspectedTrack[]
    audio?: InspectedTrack[]
    selection?: number[]
    markIn?: number | null
    markOut?: number | null
    markers?: Array<{ id?: number; start?: number; duration?: number; kind?: string; name?: string; comment?: string; color?: string }>
    split?: { videoIn?: number | null; videoOut?: number | null; audioIn?: number | null; audioOut?: number | null } | null
  } | null
  playhead?: number
  ticksPerSecond?: number
}

/** The engine's time unit: ticks per second. */
export const TICKS_PER_SECOND = 254_016_000_000

/** `seconds` as the whole number of ticks a command takes. */
export function ticksOf(seconds: number): number {
  return Math.round(seconds * TICKS_PER_SECOND)
}

function bin(entry: InspectedBin, tps: number): FilmBin {
  return {
    id: entry.id ?? 0,
    name: entry.name ?? '',
    children: (entry.children ?? []).map((child) =>
      child.children
        ? bin(child, tps)
        : { item: child.item ?? 0, name: child.name ?? '', kind: child.kind ?? '', duration: (child.duration ?? 0) / tps, label: child.label ?? '', ...(child.stamp ? { stamp: child.stamp } : {}) },
    ),
  }
}

/** A number parameter's value as `inspect()` answers it, or null when it is not a number. */
function floatParam(value: unknown) {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

/** Every project item in `root`'s bins, by id. */
export function projectItems(root: FilmBin | null) {
  const items = new Map<number, FilmProjectItem>()
  const walk = (bin: FilmBin) => {
    for (const child of bin.children) {
      if ('children' in child) walk(child)
      else items.set(child.item, child)
    }
  }
  if (root) walk(root)
  return items
}

/** Reads the active sequence, its tracks and clips, the playhead, and the project's bins from the engine's inspect JSON. */
export function describe(info: KitEngineInfo): FilmInfo {
  const inspected = info.inspected as Inspected
  const tps = inspected.ticksPerSecond || TICKS_PER_SECOND
  const seconds = (ticks: number | null | undefined) => (ticks == null ? null : ticks / tps)
  const sequence = inspected.sequence ?? null
  const rate = sequence?.settings?.frameRate
  const fps = rate?.numerator && rate.denominator ? rate.numerator / rate.denominator : 30
  const selection = sequence?.selection ?? []
  const tracks = (kind: 'video' | 'audio', list: InspectedTrack[] | undefined): FilmTrack[] => (list ?? []).map((track) => ({
    id: track.id ?? 0,
    name: track.name ?? '',
    kind,
    locked: track.locked ?? false,
    muted: track.muted ?? false,
    solo: track.solo ?? false,
    syncLock: track.syncLock ?? false,
    enabled: track.enabled ?? true,
    clips: (track.items ?? []).map((item) => ({
      id: item.clip ?? 0,
      item: item.item ?? 0,
      name: item.name ?? '',
      start: (item.start ?? 0) / tps,
      duration: (item.duration ?? 0) / tps,
      sourceIn: (item.sourceIn ?? 0) / tps,
      sourceOut: (item.sourceOut ?? 0) / tps,
      speed: item.speed ?? 1,
      reverse: item.reverse ?? false,
      link: item.link ?? null,
      enabled: item.enabled ?? true,
      gain: item.gain ?? 0,
      label: item.label ?? 'violet',
      selected: selection.includes(item.clip ?? -1),
      effects: (item.effects ?? []).map((effect) => ({
        effect: effect.effect ?? '',
        enabled: effect.enabled ?? true,
        masks: effect.masks ?? 0,
        keyframed: Object.entries(effect.params ?? {}).filter(([, param]) => (param.keyframes?.length ?? 0) > 0).map(([name]) => name),
      })),
      volume: floatParam(item.effects?.find((effect) => effect.effect === 'volume')?.params?.level?.value) ?? 0,
      volumeKeys: volumeKeysOf(item.effects?.find((effect) => effect.effect === 'volume')?.params?.level?.keyframes, tps),
      timeInterpolation: item.timeInterpolation ?? null,
    })),
    transitions: (track.transitions ?? []).map((transition) => ({
      id: transition.id ?? 0,
      effect: transition.effect ?? '',
      start: (transition.start ?? 0) / tps,
      duration: (transition.duration ?? 0) / tps,
      from: transition.from ?? null,
      to: transition.to ?? null,
      params: transitionParams(transition.params),
      reverse: transition.reverse ?? false,
    })),
  }))
  const video = tracks('video', sequence?.video)
  const audio = tracks('audio', sequence?.audio)
  const fpsLabel = Number.isInteger(fps) ? String(fps) : fps.toFixed(3)
  const split = sequence?.split ?? {}
  return {
    name: sequence?.name ?? inspected.project?.name ?? '',
    project: inspected.project?.name ?? '',
    width: info.width,
    height: info.height,
    fps,
    frame: 1 / fps,
    dropFrame: sequence?.settings?.dropFrame ?? false,
    sampleRate: sequence?.settings?.sampleRate ?? 48_000,
    duration: (sequence?.duration ?? 0) / tps,
    playhead: (inspected.playhead ?? 0) / tps,
    // Video tracks stack upwards, as editors draw them: the top track first.
    tracks: [...video.reverse(), ...audio],
    selection,
    in: seconds(sequence?.markIn),
    out: seconds(sequence?.markOut),
    markers: (sequence?.markers ?? []).map((marker) => ({
      id: marker.id ?? 0,
      start: (marker.start ?? 0) / tps,
      duration: (marker.duration ?? 0) / tps,
      kind: marker.kind ?? '',
      name: marker.name ?? '',
      comment: marker.comment ?? '',
      color: marker.color ?? '',
    })),
    split: { videoIn: seconds(split.videoIn), videoOut: seconds(split.videoOut), audioIn: seconds(split.audioIn), audioOut: seconds(split.audioOut) },
    root: inspected.project?.root ? bin(inspected.project.root, tps) : null,
    sourceItem: inspected.project?.sourceItem ?? null,
    activeSequence: inspected.project?.activeSequence ?? null,
    sequenceSizes: inspected.sequenceSizes ?? {},
    canUndo: inspected.canUndo ?? info.canUndo,
    canRedo: inspected.canRedo ?? info.canRedo,
    summary: `${info.width} x ${info.height} px, ${fpsLabel} fps, ${video.length} video and ${audio.length} audio tracks`,
    ticksPerSecond: tps,
    safeAreas: { title: areaOf(inspected.project?.safeAreas?.title, DEFAULT_SAFE_AREAS.title), action: areaOf(inspected.project?.safeAreas?.action, DEFAULT_SAFE_AREAS.action) },
  }
}

/** `hh:mm:ss:ff` for a time in seconds. */
export function timecode(seconds: number, fps: number) {
  const rounded = Math.max(0, Math.round(fps))
  const frames = Math.floor(Math.max(0, seconds) * fps + 1e-6)
  const ff = rounded ? frames % rounded : 0
  const total = rounded ? Math.floor(frames / rounded) : Math.floor(seconds)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${pad(Math.floor(total / 3600))}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}:${pad(ff)}`
}

/**
 * What File ▸ Import accepts, by extension, as upstream's `file_dialog`: the engine's video, audio,
 * and still types (`kition_media_source`), then captions and interchange files, which the engine's
 * `file.import` detects and imports too.
 */
export const IMPORT_TYPES = [
  ...['mp4', 'm4v', 'mov', 'mkv', 'webm', 'avi', 'mxf', 'mts', 'm2ts', 'm2t', 'ts', 'mpg', 'mpeg', 'vob', 'mod', 'tod', 'm2v', 'm1v', 'mpv', '3gp', 'y4m', 'apv'],
  ...['wav', 'wave', 'bwf', 'aif', 'aiff', 'mp3', 'mp2', 'm4a', 'aac', 'flac', 'ogg', 'opus'],
  ...['png', 'jpg', 'jpeg', 'gif', 'webp', 'tif', 'tiff', 'bmp'],
  ...['srt', 'vtt', 'scc', 'edl', 'xml', 'fcpxml', 'otio', 'aaf', 'omf'],
]

/** What Get Media File Properties for ▸ File… and Link Media's Locate… accept: the media types only (upstream's video, audio, and still extensions). */
export const MEDIA_TYPES = IMPORT_TYPES.slice(0, IMPORT_TYPES.indexOf('srt'))

/** What Attach Proxies… and Reconnect Full Resolution Media… accept: upstream's video extensions. */
export const VIDEO_TYPES = IMPORT_TYPES.slice(0, IMPORT_TYPES.indexOf('wav'))

/** How far past the picture's edge the Program monitor's view scrolls, in screen pixels: the margin a fitted picture has, so a fitted picture does not scroll. */
export const SCROLL_MARGIN = 32

/**
 * Where scrolling stops: the picture and `SCROLL_MARGIN` screen pixels of canvas around it, in
 * document pixels at `zoom`. A view larger than that keeps the picture centred.
 */
export function picturePanBounds(width: number, height: number, zoom: number | null): RasterRect | null {
  if (!zoom || !(width > 0) || !(height > 0)) return null
  const margin = SCROLL_MARGIN / zoom
  return { x0: -margin, y0: -margin, x1: width + margin, y1: height + margin }
}

/** The Volume level's keyframes as `inspect()` gives them (`time` on the timeline, `mediaTime`, `value`), the damaged ones left out. */
function volumeKeysOf(keyframes: unknown[] | undefined, tps: number): FilmClip['volumeKeys'] {
  const out: FilmClip['volumeKeys'] = []
  for (const raw of keyframes ?? []) {
    const key = raw as { time?: unknown; mediaTime?: unknown; value?: unknown }
    const value = floatParam(key.value)
    if (typeof key.time !== 'number' || typeof key.mediaTime !== 'number' || value == null || !Number.isFinite(key.time)) continue
    out.push({ time: key.time / tps, mediaTime: key.mediaTime, value })
  }
  return out.sort((a, b) => a.time - b.time)
}

/** A transition's settings as `sequence.inspect` gives them, as `{param: value}` (a keyframed parameter's `{value}`). */
function transitionParams(params: Record<string, unknown> | null | undefined): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const [name, param] of Object.entries(params ?? {})) out[name] = param !== null && typeof param === 'object' && !Array.isArray(param) && 'value' in param ? (param as { value: unknown }).value : param
  return out
}
