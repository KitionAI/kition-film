import { createElement, type ReactNode } from 'react'
import type { Phrases, WorkspacePanel } from '@kition/base/editor'
import upstream from '../../parity/film-upstream.json' with { type: 'json' }
import { filmLabel } from '../../parity/renames.ts'
import { Placeholder } from '../panels/Placeholder'
import { hiddenPanelReason } from '../menus/hidden'

/** What an editor part adds to its panel: how it draws, and its own strip, menu rows, and close. */
export type PanelParts = Omit<WorkspacePanel, 'id' | 'label' | 'compact'>

/**
 * Upstream's 26 panels (`PanelKind::ALL`), without those the editor does not draw, for kit-editor's `WorkspaceLayout`: upstream titles through
 * `phrase`, Tools and Audio Meters compact. A panel the editor draws comes from `parts`; any other
 * draws a placeholder with `notAvailable`. Build it once per `phrase` and `parts`: the
 * layout redraws every frame when the array changes.
 */
export function filmPanels(phrase: Phrases, notAvailable: string, parts: Readonly<Record<string, PanelParts>>): WorkspacePanel[] {
  // A panel the editor does not draw is not offered at all (`hiddenPanelReason`).
  return upstream.panels.filter((panel) => hiddenPanelReason(panel.id) == null).map((panel) => {
    const label = phrase(filmLabel(panel.title))
    const own: PanelParts = parts[panel.id] ?? { render: (): ReactNode => createElement(Placeholder, { text: notAvailable, panel: panel.id, compact: panel.compact }) }
    return { ...own, id: panel.id, label, ...(panel.compact ? { compact: true } : {}) }
  })
}
