/**
 * Importing several files in one go, pure so
 * `node --test` runs it: what one `file.import` of many paths did, as one status message in the
 * person's language, with each file that did not come in named with why.
 *
 * The engine imports every path it can and answers `{ items, documents, errors }`, each error
 * `<path>: <reason>`; when none comes in it refuses with the errors joined by `; `.
 */

type Strings = (key: string, values?: Record<string, string | number>) => string

/** Why a file did not come in, as a person can act on it. */
export type ImportFailure = { name: string; reason: 'missing' | 'format' | 'damaged' | 'unwritten' | 'sounds' | 'changed' | 'large' }
/** `losses`: what the files that came in held and the project does not, in the engine's words; left out when there is nothing. */
export type ImportReport = { imported: number; items: number[]; losses?: string[]; failures: ImportFailure[] }
/** `file.import`'s answer: the media items it made, and what it did with each captions or interchange document. */
export type ImportAnswer = { items?: number[]; documents?: Array<{ warnings?: string[] }>; errors?: string[] }

/** A path's last segment (`../clips/a.mp4` → `a.mp4`). */
export const fileName = (path: string) => path.replace(/\\/g, '/').split('/').filter(Boolean).pop() ?? path

/**
 * The largest file a drop brings in, in bytes. A dropped file has no path: the host is handed its
 * bytes in one message, so the page holds it whole. File ▸ Import reads the file where it is.
 */
export const DROP_LIMIT = 1024 ** 3

/** Why a dropped file is not even read, `types` being the extensions File ▸ Import takes; null when it is. */
export function dropRefusal(file: { name: string; size: number }, types: readonly string[]): 'format' | 'large' | null {
  const extension = file.name.includes('.') ? file.name.slice(file.name.lastIndexOf('.') + 1).toLowerCase() : ''
  if (!types.includes(extension)) return 'format'
  return file.size > DROP_LIMIT ? 'large' : null
}

/** The engine's reason, as one of those a person meets (`unwritten`: the host would not keep a dropped file; `sounds`: nor those a document carries; `changed`: it is not the file those were taken out of). */
export function failureReason(text: string): Exclude<ImportFailure['reason'], 'unwritten' | 'large'> {
  if (/changed while it was imported/i.test(text)) return 'changed'
  if (/sound file\(s\) it carries/i.test(text)) return 'sounds'
  if (/offline|not found|no such file|missing|not-allowed|not allowed|404|could not read the file|cannot be read from the host/i.test(text)) return 'missing'
  if (/unsupported|not supported|unknown (?:format|container|file)|not a (?:media|supported|recognized)|unrecognized|cannot import|no importable|no video or audio/i.test(text)) return 'format'
  return 'damaged'
}

/**
 * Each requested path's failure in `text` (the errors, `<path>: <reason>`, joined by `; `, maybe
 * behind words of the engine's), named by the file; a path the text does not name has none.
 */
function failuresOf(paths: readonly string[], text: string): ImportFailure[] {
  const found = paths
    .map((path) => ({ path, at: text.indexOf(`${path}: `) }))
    .filter((each) => each.at >= 0)
    .sort((a, b) => a.at - b.at)
  return found.map((each, index) => {
    const end = index + 1 < found.length ? found[index + 1].at : text.length
    return { name: fileName(each.path), reason: failureReason(text.slice(each.at + each.path.length + 2, end)) }
  })
}

/** What `file.import` of `paths` did: its answer, or the text of its refusal. */
export function importReport(paths: readonly string[], answer: ImportAnswer | null, refusal: string | null): ImportReport {
  if (refusal != null) {
    // A refusal naming no file is every file's.
    const failures = failuresOf(paths, refusal)
    return { imported: 0, items: [], failures: failures.length ? failures : paths.map((path) => ({ name: fileName(path), reason: failureReason(refusal) })) }
  }
  const items = answer?.items ?? []
  const documents = answer?.documents ?? []
  const losses = documents.flatMap((document) => document.warnings ?? [])
  return { imported: items.length + documents.length, items, ...(losses.length ? { losses } : {}), failures: failuresOf(paths, (answer?.errors ?? []).join('; ')) }
}

/** How many of the losses the status bar names; the rest are counted. */
const LOSSES_NAMED = 2

/**
 * The status bar's one message: "Imported 3 files", what those files held that was left out, and
 * the files that did not come in, each with its reason. `error` is whether it is shown as an error
 * (some file, or something of one, did not come in).
 */
export function importMessage(report: ImportReport, t: Strings): { text: string; error: boolean } {
  const failed = report.failures.map((failure) => t('import.failure', { name: failure.name, reason: t(`import.reason.${failure.reason}`) })).join(t('import.separator'))
  if (!report.imported && report.failures.length) return { text: t('import.none', { failures: failed }), error: true }
  const said = report.failures.length ? t('import.some', { count: report.imported, failures: failed }) : t('import.done', { count: report.imported })
  if (!report.losses?.length) return { text: said, error: report.failures.length > 0 }
  const more = report.losses.length - LOSSES_NAMED
  const losses = [...report.losses.slice(0, LOSSES_NAMED), ...(more > 0 ? [t('import.moreLosses', { count: more })] : [])].join(t('import.separator'))
  return { text: t('import.lost', { said, losses }), error: true }
}

/** The parts writing a document's sounds needs, each a call to the engine or the host. */
export type CarriedSounds = {
  /** The sounds the AAF or OMF document at `path` carries; none for any other file. */
  carried(path: string): Promise<Array<{ id: string; suggestedName: string }>>
  /** One of them, whole. */
  take(id: string): Promise<Uint8Array>
  /** Writes it beside the project; answers the project's name of the file. */
  write(name: string, bytes: Uint8Array): Promise<string>
  /** Tells the engine the files that were written, in the order it named the sounds. */
  written(path: string, files: string[]): Promise<unknown>
}

/**
 * Writes the sounds the documents in `paths` carry beside the project, before `file.import` takes
 * the documents: the clips then play files the project can open again. Answers the paths to import,
 * without a document whose sounds the host would not write.
 */
export async function writeCarriedSounds(paths: readonly string[], parts: CarriedSounds): Promise<{ paths: string[]; failures: ImportFailure[] }> {
  const ready: string[] = []
  const failures: ImportFailure[] = []
  for (const path of paths) {
    // A document that cannot be read is imported all the same: the engine says why it is not.
    const sounds = /\.(aaf|omfi?)$/i.test(path) ? await parts.carried(path).catch(() => []) : []
    const files: string[] = []
    let refused = false
    for (const sound of sounds) {
      // Taken even when it is not written any more: the engine keeps a sound until then.
      const bytes = await parts.take(sound.id)
      if (refused) continue
      try {
        files.push(await parts.write(sound.suggestedName, bytes))
      } catch {
        refused = true
      }
    }
    if (refused) {
      failures.push({ name: fileName(path), reason: 'sounds' })
      continue
    }
    if (files.length) await parts.written(path, files)
    ready.push(path)
  }
  return { paths: ready, failures }
}
