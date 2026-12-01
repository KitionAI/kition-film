import { exportedFiles, type ExportField, type ExportOptions, type ExportScopeOption, type ExportValue, type ExportedFile, type KitEngine, type Phrases } from '@kition/sdk/editor'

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

/** Each movie container's codecs, the first its default (the engine's `media_codec`). */
const CODECS: Readonly<Record<string, readonly string[]>> = {
  mp4: ['h264', 'hevc'],
  mov: ['prores', 'dnxhr', 'apv', 'mjpeg', 'h264', 'hevc'],
  mxf: ['dnxhr', 'prores', 'h264'],
}
const CODEC_LABELS: Readonly<Record<string, string>> = { h264: 'H.264', hevc: 'HEVC', prores: 'ProRes', dnxhr: 'DNxHR', apv: 'APV', mjpeg: 'Motion JPEG' }

/** How long one `exportStep` may work before it answers, ms. */
const STEP_MS = 150

/** What the export options read of the editor when the dialog asks. */
export type FilmExportContext = {
  /** The project's sequences, in the project's order. */
  sequences: () => ReadonlyArray<{ id: number; name: string }>
  /** The active sequence, and whether it has In and Out (the default time span is then In to Out). */
  active: () => { id: number | null; inOut: boolean }
  /** The export presets (`export.presets.list`): each one's name and the extension it writes. */
  presets: () => ReadonlyArray<{ name: string; extension: string }>
  /** The open engine, or null. */
  engine: () => KitEngine | null
  /** Runs `file.export` on the session (as the person); answers its result text. */
  run: (params: Record<string, unknown>) => Promise<string | null>
  /** Moves when the host's configuration changed: an export begun before it does not write. */
  intent: () => number
  phrase: Phrases
  /** "{name} (active)". */
  activeLabel: (name: string) => string
  /** The engine job the dialog's export runs, while it runs (null after): the status bar leaves it to the dialog. */
  onJob?: (job: number | null) => void
}

const option = (value: string, label: string) => ({ value, label })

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
  const number = (name: string, label: string, extra: { unit?: string; min?: number; max?: number; step?: number } = {}) => add(name, { kind: 'number', label: phrase(label), ...extra } as Partial<ExportField> & { label: string })
  const check = (name: string, label: string) => add(name, { label: phrase(label) })

  // A preset of the format first: one chosen decides the codec, the picture and the rate, so only
  // the time span and the sequence are asked beside it.
  const presets = MEDIA.has(format) ? context.presets().filter((preset) => preset.extension === format) : []
  if (presets.length) choice('preset', 'Preset', [option('', phrase('None')), ...presets.map((preset) => option(preset.name, preset.name))])
  const preset = typeof value.preset === 'string' && value.preset !== '' && presets.some((each) => each.name === value.preset)

  // The codec and its profile (movies).
  const codecs = preset ? undefined : CODECS[format]
  const codec = codecs ? (typeof value.codec === 'string' && codecs.includes(value.codec) ? value.codec : codecs[0]) : null
  if (codecs) choice('codec', 'Video codec', codecs.map((id) => option(id, CODEC_LABELS[id] ?? id)), codecs[0])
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
      number('startSeconds', 'Start', { unit: 's', min: 0, step: 0.1 })
      number('endSeconds', 'End', { unit: 's', min: 0, step: 0.1 })
    }
  }

  if (preset) return fields

  // The picture.
  if (PICTURES.has(format)) {
    add('scale', { label: phrase('Scale') })
    number('width', 'Width', { unit: 'px', min: 16, step: 2 })
    number('height', 'Height', { unit: 'px', min: 16, step: 2 })
    number('fps', 'Frame rate', { unit: 'fps', min: 1, max: 240 })
    if (format === 'png' || format === 'tif') check('alpha', 'Keep transparency')
  }

  // The rate control (movies): H.264 and HEVC have bitrates; quality is constant quality for H.264 and Motion JPEG's.
  if (MOVIES.has(format)) {
    if (codec === 'h264' || codec === 'mjpeg') number('quality', 'Quality', { min: 0, max: 100, step: 1 })
    if (codec === 'h264' || codec === 'hevc') {
      choice('bitrateMode', 'Bitrate mode', [option('cbr', phrase('Constant bitrate')), option('vbr1Pass', phrase('Variable bitrate, 1 pass')), option('vbr2Pass', phrase('Variable bitrate, 2 passes')), option('quality', phrase('Constant quality'))])
      if (value.bitrateMode !== 'quality') {
        number('bitrateKbps', 'Bitrate', { unit: 'kb/s', min: 100, step: 100 })
        number('maxBitrateKbps', 'Maximum bitrate', { unit: 'kb/s', min: 100, step: 100 })
      }
      number('keyframeDistance', 'Keyframe distance', { unit: phrase('frames'), min: 1, step: 1 })
      choice('hardwareEncoding', 'Hardware encoding', [option('off', phrase('Off')), option('auto', phrase('When available'))])
    }
    check('sdr', 'Tone-map HDR to SDR')
    check('audio', 'Sound')
  }

  // The sound and the captions (media formats).
  if (MEDIA.has(format)) {
    number('loudnessLufs', 'Loudness', { unit: 'LUFS', min: -70, max: 0, step: 1 })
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

const abortError = () => new DOMException('The export was stopped', 'AbortError')

/**
 * Runs `file.export` in the engine as KitCommon 1.0 section 3.1 describes it: a short export
 * answers its files, a long one its `job`, which `exportStep` advances (the progress and the
 * engine's phrase for the step go to the dialog) and `exportCancel` stops. The export also stops
 * when the host's configuration changed while it ran (a permission taken back): what it made is
 * not written.
 */
async function runFilmExport(context: FilmExportContext, params: Record<string, unknown>, signal: AbortSignal, progress: (now: { fraction: number | null; phrase?: string }) => void): Promise<ExportedFile[]> {
  const engine = context.engine()
  if (!engine) throw new Error('the document is not open')
  const intent = context.intent()
  const stopped = () => signal.aborted || context.intent() !== intent || context.engine() !== engine
  const text = await context.run(params)
  if (text === null) throw new Error('the export did not run')
  let answer = JSON.parse(text) as Record<string, unknown>
  if (typeof answer.job === 'number' && answer.outputs === undefined) {
    const job = answer.job
    context.onJob?.(job)
    try {
      answer = await stepJob(context, engine, job, stopped, progress)
    } finally {
      context.onJob?.(null)
    }
  }
  const files = await exportedFiles(answer, { format: String(params.format), baseName: 'Export', takeOutput: (id) => engine.takeOutput(id) })
  // The files arrive after the person stopped, or after the host took the permission back: none is written.
  if (stopped()) throw abortError()
  return files
}

/** Asks `exportStep` until the job finishes (its progress to the dialog), or stops it with `exportCancel`; answers its result. */
async function stepJob(context: FilmExportContext, engine: KitEngine, job: number, stopped: () => boolean, progress: (now: { fraction: number | null; phrase?: string }) => void): Promise<Record<string, unknown>> {
  for (;;) {
    if (stopped()) {
      await engine.invoke('exportCancel', job).catch(() => undefined)
      throw abortError()
    }
    const step = JSON.parse(await engine.invoke<string>('exportStep', job, STEP_MS)) as { finished: boolean; progress?: number | null; phrase?: string; result?: unknown; error?: string | null }
    progress({ fraction: typeof step.progress === 'number' ? step.progress : null, ...(step.phrase ? { phrase: context.phrase(step.phrase) } : {}) })
    if (!step.finished) continue
    if (stopped()) throw abortError()
    if (step.error) throw new Error(step.error)
    return (step.result ?? {}) as Record<string, unknown>
  }
}

/** Film's options of the SDK's export dialog (`EditorFrame`'s `exportOptions`). */
export function filmExportOptions(context: FilmExportContext): ExportOptions {
  return {
    scopes: [],
    fields: (value, scope, made) => filmExportFields(context, value, scope, made),
    run: (params, { signal, progress }) => runFilmExport(context, params, signal, progress),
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
