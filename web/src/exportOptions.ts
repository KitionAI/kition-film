import { type ExportField, type ExportOptions, type ExportScopeOption, type ExportValue, type Phrases } from '@kition/base/editor'

/**
 * File ▸ Export… (KitCommon 1.0 CM-F): the SDK's one export dialog over `file.export`, with Film's
 * scopes and fields. The scope is the sequence to export (the active one first); the fields are
 * `file.export`'s parameters for the chosen format, grouped as a person sets them: the codec and
 * its profile, the time span, the picture, the rate control, the sound, captions, and a preset. A
 * long export runs in the engine as a job (`exportStep`, `exportCancel`), and its files come back
 * as outputs (`takeOutput`).
 */

/** The formats written from a sequence (all but the media log), which the sequence scopes apply to. */
const SEQUENCE_FORMATS = ['mp4', 'mov', 'mxf', 'png', 'tif', 'bmp', 'gif', 'wav', 'aif', 'edl', 'xml', 'fcpxml', 'otio', 'aaf', 'omf'] as const
const MOVIES = new Set(['mp4', 'mov', 'mxf'])
const PICTURES = new Set(['mp4', 'mov', 'mxf', 'png', 'tif', 'bmp', 'gif'])
const MEDIA = new Set(['mp4', 'mov', 'mxf', 'png', 'tif', 'bmp', 'gif', 'wav', 'aif'])

/** Each movie container's codecs, the first its default (the engine's `media_codec`): those Film has an encoder for, so no H.265. */
const CODECS: Readonly<Record<string, readonly string[]>> = {
  mp4: ['h264'],
  mov: ['prores', 'dnxhr', 'apv', 'mjpeg', 'h264'],
  mxf: ['dnxhr', 'prores', 'h264'],
}
const CODEC_LABELS: Readonly<Record<string, string>> = { h264: 'H.264', prores: 'ProRes', dnxhr: 'DNxHR', apv: 'APV', mjpeg: 'Motion JPEG' }

/** What the export options read of the editor when the dialog asks. */
export type FilmExportContext = {
  /** The project's sequences, in the project's order. */
  sequences: () => ReadonlyArray<{ id: number; name: string }>
  /** The active sequence, and whether it has In and Out (the default time span is then In to Out). */
  active: () => { id: number | null; inOut: boolean }
  /** The export presets (`export.presets.list`): each one's name and the extension it writes. */
  presets: () => ReadonlyArray<{ name: string; extension: string }>
  sequenceSize: (scope: string | undefined) => { width: number; height: number } | undefined
  /** The active sequence's frame rate, length and In and Out marks, in seconds (null when unmarked). */
  timing: () => { fps: number; duration: number; in: number | null; out: number | null }
  phrase: Phrases
  /** "{name} (active)". */
  activeLabel: (name: string) => string
}

/** Film's standard export heights keep the selected sequence's aspect ratio and use even widths. */
export function sequenceSizePresets(size: { width: number; height: number } | undefined) {
  const aspect = size && size.width > 0 && size.height > 0 ? size.width / size.height : 16 / 9
  return [2160, 1080, 720, 540, 360].map((height) => {
    const width = Math.max(2, 2 * Math.round(height * aspect / 2))
    return { id: String(height), label: `${width} × ${height}`, width, height }
  })
}

const option = (value: string, label: string) => ({ value, label })

/**
 * Bitrates at the display boundary. `file.export` takes `bitrate` and `maxBitrate` in whole bits
 * per second; a person reads and types kilobits per second. The rule, in one place: what is shown
 * is the parameter divided by 1000, and what is typed is multiplied by 1000 before it is sent.
 * The dialog keeps the shown number under a key of its own (`<parameter>Shown`, which
 * `file.export` does not take, so the dialog drops it), and `bitrateParams` writes the parameter.
 */
const BITS_PER_KILOBIT = 1000
const SHOWN = 'Shown'
const BITRATES = ['bitrate', 'maxBitrate'] as const

/** The field of the parameter `field` (bits per second) as the dialog shows it: kbit/s. */
export function shownBitrateField(field: ExportField, label: string): ExportField {
  const shown = typeof field.default === 'number' ? field.default / BITS_PER_KILOBIT : undefined
  const { default: _bits, ...rest } = field
  return { ...rest, name: `${field.name}${SHOWN}`, kind: 'number', label, unit: 'kbit/s', min: 100, step: 100, ...(shown !== undefined ? { default: shown } : {}) } as ExportField
}

/** `file.export`'s bitrate parameters for the shown fields among `fields` and the dialog's `value`. */
export function bitrateParams(value: ExportValue, fields: readonly ExportField[]): Record<string, number> {
  const params: Record<string, number> = {}
  for (const name of BITRATES) {
    const field = fields.find((entry) => entry.name === `${name}${SHOWN}`)
    if (!field) continue
    const typed = value[field.name] ?? field.default
    if (typeof typed === 'number' && Number.isFinite(typed)) params[name] = Math.round(typed * BITS_PER_KILOBIT)
  }
  return params
}

/** The fields for `value`'s format and the chosen sequence (`scope`), from those `file.export`'s schema made. */
export function filmExportFields(context: FilmExportContext, value: ExportValue, scope: string | undefined, made: readonly ExportField[]): ExportField[] {
  const { phrase } = context
  const format = value.format
  const byName = new Map(made.map((field) => [field.name, field]))
  const fields: ExportField[] = []
  /** The field `name` (when the schema made it for this format) with `patch` over it. */
  const add = (name: string, patch: Partial<ExportField> & { label: string }) => {
    const field = byName.get(name)
    if (!field || (field.formats && !field.formats.includes(format))) return
    fields.push({ ...field, ...patch } as ExportField)
  }
  /**
   * A choice. Without `preset` its first row (an empty value) leaves the parameter out, so the
   * engine's own default holds: "Default", unless the rows begin with an empty value of their own.
   */
  const choice = (name: string, label: string, options: ReadonlyArray<{ value: string; label: string }>, preset?: string) => {
    const rows = preset !== undefined || options[0]?.value === '' ? options : [option('', phrase('Default')), ...options]
    add(name, { kind: 'choice', label: phrase(label), options: rows, ...(preset !== undefined ? { default: preset } : {}) } as Partial<ExportField> & { label: string })
  }
  const number = (name: string, label: string, extra: { unit?: string; min?: number; max?: number; step?: number; clearable?: boolean } = {}) => add(name, { kind: 'number', label: phrase(label), ...extra } as Partial<ExportField> & { label: string })
  const check = (name: string, label: string) => add(name, { label: phrase(label) })

  // A preset of the format first: one chosen decides the codec, the picture and the rate, so only
  // the time span and the sequence are asked beside it.
  const presets = MEDIA.has(format) ? context.presets().filter((preset) => preset.extension === format) : []
  if (presets.length) choice('preset', 'Preset', [option('', phrase('None')), ...presets.map((preset) => option(preset.name, preset.name))])
  const preset = presets.some((preset) => preset.name === value.preset)

  // The codec and its profile (movies).
  const codecs = preset ? undefined : CODECS[format]
  const codec = codecs ? codecs.find((id) => id === value.codec) ?? codecs[0] : null
  if (codecs) {
    const engineDefault = option('', `${phrase('Default')} (${CODEC_LABELS[codecs[0]]})`)
    choice('codec', 'Video codec', [engineDefault, ...codecs.map((id) => option(id, CODEC_LABELS[id]))])
  }
  if (codec === 'prores') choice('proresProfile', 'ProRes profile', [option('proxy', 'Proxy'), option('lt', 'LT'), option('standard', phrase('Standard')), option('hq', 'HQ')])
  if (codec === 'dnxhr') choice('dnxProfile', 'DNxHR profile', [option('lb', 'LB'), option('sq', 'SQ'), option('hq', 'HQ'), option('hqx', 'HQX')])
  if (codec === 'apv') choice('apvProfile', 'APV profile', [option('422-10', '4:2:2 10-bit'), option('422-12', '4:2:2 12-bit'), option('444-10', '4:4:4 10-bit'), option('444-12', '4:4:4 12-bit')])
  if (format === 'mxf') check('opAtom', 'OP-Atom (picture and each sound channel in files of their own)')

  // The time span of the sequence (media formats): In to Out when the sequence has both.
  if (MEDIA.has(format)) {
    const active = context.active()
    const inOut = scope === undefined || scope === String(active.id) ? active.inOut : false
    choice('timeSpan', 'Time span', [option('entire', phrase('Entire sequence')), option('inOut', phrase('In to Out')), option('workArea', phrase('Work area')), option('custom', phrase('Custom'))], inOut ? 'inOut' : 'entire')
    if (value.timeSpan === 'custom') {
      // Frames of the sequence: whole numbers the engine reads as they are (`startFrame`, `endFrame`).
      number('startFrame', 'Start', { unit: 'frames', min: 0, step: 1 })
      number('endFrame', 'End', { unit: 'frames', min: 0, step: 1 })
    }
  }

  if (preset) return fields

  // The picture.
  if (PICTURES.has(format)) {
    add('scale', { label: phrase('Scale') })
    add('size', { kind: 'size', label: phrase('Size'), linked: false, min: 16, presets: sequenceSizePresets(context.sequenceSize(scope)) })
    number('fps', 'Frame rate', { unit: 'fps', min: 1, max: 240 })
    if (format === 'png' || format === 'tif') check('alphaChannel', 'Keep transparency')
  }

  // The rate control (movies): H.264 has bitrates; quality is constant quality for H.264 and Motion JPEG's.
  if (MOVIES.has(format)) {
    if (codec === 'h264' || codec === 'mjpeg') number('quality', 'Quality', { min: 1, max: 100, step: 1, clearable: true })
    if (codec === 'h264') {
      choice('bitrateMode', 'Bitrate mode', [option('cbr', phrase('Constant bitrate')), option('vbr1Pass', phrase('Variable bitrate, 1 pass')), option('vbr2Pass', phrase('Variable bitrate, 2 passes')), option('quality', phrase('Constant quality'))])
      if (value.bitrateMode !== 'quality') {
        // Shown and typed in kbit/s; `file.export` gets bits per second (`bitrateParams`).
        const shown = (name: 'bitrate' | 'maxBitrate', label: string) => {
          const field = byName.get(name)
          if (field && (!field.formats || field.formats.includes(format))) fields.push(shownBitrateField(field, phrase(label)))
        }
        shown('bitrate', 'Bitrate')
        shown('maxBitrate', 'Maximum bitrate')
      }
      number('keyframeDistance', 'Keyframe distance', { unit: phrase('frames'), min: 1, step: 1 })
      choice('hardwareEncoding', 'Hardware encoding', [option('off', phrase('Off')), option('auto', phrase('When available'))])
    }
    check('sdr', 'Tone-map HDR to SDR')
    check('audio', 'Sound')
  }

  // The sound and the captions (media formats).
  if (MEDIA.has(format)) {
    number('loudness', 'Loudness', { unit: 'LUFS', min: -70, max: 0, step: 1 })
    if (PICTURES.has(format)) check('burnCaptions', 'Burn in captions')
    choice('captionSidecar', 'Caption file', [option('', phrase('None')), option('srt', 'SRT'), option('vtt', 'WebVTT')])
  }

  // A timeline for another editor's sound (AAF and OMF).
  if (format === 'aaf' || format === 'omf') {
    choice('audioMedia', 'Sound media', [option('embedded', phrase('Embedded')), option('separate', phrase('Separate files')), ...(format === 'aaf' ? [option('linked', phrase('Linked'))] : [])], 'embedded')
    if (value.audioMedia === 'separate') choice('audioFormat', 'Sound file type', [option('wav', 'WAV'), option('aiff', 'AIFF'), ...(format === 'aaf' ? [option('mxf', 'MXF')] : [])])
    number('sampleRate', 'Sample rate', { unit: 'Hz', min: 8000, step: 1000 })
    choice('bitDepth', 'Bit depth', [option('16', phrase('16-bit')), option('24', phrase('24-bit'))])
    check('trimAudio', 'Only the used ranges and handles')
    number('handles', 'Handles', { unit: phrase('frames'), min: 0, step: 1 })
    check('renderAudioEffects', 'Render clip effects')
    check('breakoutToMono', 'One mono file per channel')
    if (format === 'aaf') {
      check('mixdownVideo', 'Video mixdown')
      if (value.mixdownVideo === true) choice('mixdownFormat', 'Mixdown file type', [option('mov', 'MOV'), option('mxf', 'MXF')])
      check('smallSectors', '512-byte sectors')
    }
    if (format === 'omf') add('title', { kind: 'text', label: phrase('Composition name') } as Partial<ExportField> & { label: string })
  }
  return fields
}

/** The numbered picture formats: one file per frame of the time span. */
const NUMBERED = new Set(['png', 'tif', 'bmp'])

/**
 * How many frames `value`'s time span of the sequence `scope` holds, as the engine counts them
 * (frames `[floor(start × rate), ceil(end × rate))`), or undefined when the editor does not know
 * (another sequence than the active one, or the work area).
 */
/** A frame number of the sequence as seconds; not a number stays as it is (no count then). */
const framesToSeconds = (frame: unknown, fps: number) => (typeof frame === 'number' && fps > 0 ? frame / fps : frame)

export function exportFrameCount(context: Pick<FilmExportContext, 'active' | 'timing'>, value: ExportValue, scope: string | undefined): number | undefined {
  const active = context.active()
  if (scope !== undefined && scope !== String(active.id)) return undefined
  const timing = context.timing()
  const fps = typeof value.fps === 'number' && value.fps > 0 ? value.fps : timing.fps
  const span = value.timeSpan ?? (active.inOut ? 'inOut' : 'entire')
  const range: [unknown, unknown] | undefined =
    span === 'entire' ? [0, timing.duration] : span === 'inOut' ? [timing.in, timing.out] : span === 'custom' ? [framesToSeconds(value.startFrame, timing.fps), framesToSeconds(value.endFrame, timing.fps)] : undefined
  if (!range || !(fps > 0)) return undefined
  const [start, end] = range
  if (typeof start !== 'number' || typeof end !== 'number' || !Number.isFinite(start) || !Number.isFinite(end)) return undefined
  const epsilon = 1e-9
  return Math.max(0, Math.ceil(end * fps - epsilon) - Math.floor(start * fps + epsilon))
}

/** Film's options of the SDK's export dialog (`EditorFrame`'s `exportOptions`). */
export function filmExportOptions(context: FilmExportContext, scopes: readonly ExportScopeOption[] = []): ExportOptions {
  // The dialog asks for its fields with the values before it makes the parameters, so the last
  // values and fields asked for are those the export sends; the scope adds their bitrates.
  let last: { value: ExportValue; fields: readonly ExportField[] } = { value: { format: '' }, fields: [] }
  return {
    scopes: scopes.map((scope) => ({ ...scope, params: () => ({ ...scope.params?.(), ...bitrateParams(last.value, last.fields) }) })),
    fields: (value, scope, made) => {
      const fields = filmExportFields(context, value, scope, made)
      last = { value, fields }
      return fields
    },
    // A numbered picture export writes one file per frame, so Choose… asks for a folder unless
    // the span is a single frame; the other formats write one file.
    multipleFiles: (value, scope) => {
      if (!NUMBERED.has(value.format)) return false
      const frames = exportFrameCount(context, value, scope)
      return frames === undefined || frames > 1
    },
  }
}

/** The sequences as the dialog's scopes, the active one first (a sequence is what Film exports). */
export function sequenceScopes(context: Pick<FilmExportContext, 'sequences' | 'active' | 'activeLabel'>): ExportScopeOption[] {
  const active = context.active().id
  const sequences = [...context.sequences()].sort((a, b) => Number(b.id === active) - Number(a.id === active))
  return sequences.map((sequence) => ({
    id: String(sequence.id),
    label: sequence.id === active ? context.activeLabel(sequence.name) : sequence.name,
    formats: SEQUENCE_FORMATS,
    // The active sequence is the engine's own default; another is named.
    params: () => (sequence.id === context.active().id ? {} : { sequence: sequence.id }),
  }))
}
