// The command ids of 2026-11-25 and later renames. `film-upstream.json` and `film-status.json` keep
// the ids the manifest was extracted with (upstream's menus, keys, dialogs and elements name them,
// and the status file's keys are built from them); the engine's commands and the editor's own UI
// commands follow the command naming standard since then. `renames.json` is the table between the
// two: the id the manifest has -> the kit's id. `removed.json` names the manifest's commands the kit
// has none for, with why; `labels.json` the labels and menu names Film words otherwise. Everything
// that joins the manifest or the status file with the kit's own commands goes through this file.
//
// Several of the manifest's ids may name one command: upstream's File ▸ Export rows are all
// `file.export` (KitCommon CM-F1), and `upstreamCommand` answers the last of them in the table,
// `file.exportMedia`, the row the editor draws.
//
// Element ids (`project.newItem.file.newBarsAndTone`) are interface ids, not command ids: they stay
// as the manifest has them, and a control that builds one from its command uses `upstreamCommand`.
import renames from './renames.json' with { type: 'json' }
import labels from './labels.json' with { type: 'json' }
import removed from './removed.json' with { type: 'json' }

const TO_KIT: ReadonlyMap<string, string> = new Map(Object.entries(renames))
const TO_UPSTREAM: ReadonlyMap<string, string> = new Map(Object.entries(renames).map(([was, now]) => [now, was]))

/** The engine's id of the command the manifest calls `id` (ids the rename left alone are returned as they are). */
export const kitCommand = (id: string): string => TO_KIT.get(id) ?? id

/** The id the manifest and the status file have for the engine's command `id`. */
export const upstreamCommand = (id: string): string => TO_UPSTREAM.get(id) ?? id

const LABELS: ReadonlyMap<string, string> = new Map(Object.entries(labels))
const REMOVED: ReadonlyMap<string, string> = new Map(Object.entries(removed))

/**
 * The words Film draws for upstream's label, menu name or panel title `text` (`labels.json`: where
 * Film names a thing otherwise, `text` -> Film's words), or `text` as it is.
 */
export const filmLabel = (text: string): string => LABELS.get(text) ?? text

/** Why the kit has no command for the manifest's command `id` (`removed.json`), or null when it has one. */
export const removedReason = (id: string): string | null => REMOVED.get(id) ?? null

type Commanded = { command?: string; label?: string; path?: readonly string[] }
type Manifest = { menus?: readonly Commanded[]; keys?: readonly Commanded[]; elements?: readonly Commanded[]; dialogs?: readonly string[] }

/**
 * `manifest` with every command under the engine's id: the `command` of its menus, keys and
 * elements, and its dialogs; the labels and menu names of its menus and keys are Film's
 * (`filmLabel`). Element ids, element labels and everything else are untouched. A status key of
 * one of its rows is built with `upstreamCommand(row.command)` and the manifest's own path.
 */
export function kitManifest<M extends Manifest>(manifest: M): M {
  const rows = <R extends Commanded>(list: readonly R[]): R[] => list.map((row) => (row.command == null ? row : { ...row, command: kitCommand(row.command) }))
  const named = <R extends Commanded>(list: readonly R[]): R[] =>
    rows(list).map((row) => ({ ...row, ...(row.label == null ? {} : { label: filmLabel(row.label) }), ...(row.path == null ? {} : { path: row.path.map(filmLabel) }) }))
  return {
    ...manifest,
    ...(manifest.menus ? { menus: named(manifest.menus) } : {}),
    ...(manifest.keys ? { keys: named(manifest.keys) } : {}),
    ...(manifest.elements ? { elements: rows(manifest.elements) } : {}),
    ...(manifest.dialogs ? { dialogs: manifest.dialogs.map(kitCommand) } : {}),
  }
}
