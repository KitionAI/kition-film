import { useId } from 'react'
import { useKitEditor } from '@kition/base/editor'
import { Tabs, tabIdOf } from '@kition/tessera/ui'
import kit from '../../../kit.json' with { type: 'json' }
import { ABOUT_TABS, type AboutTab } from '../dialogs/help'

/**
 * About's body (upstream `dialogs.rs` `about`): its three tabs. About shows the kit's version and
 * the licences (upstream's own wordmark, blurb, and links name its former product and sites, and
 * are not drawn). Contributors and Models show the credits upstream compiles in from its
 * contributors file (`credits.rs`); this copy carries none, so each shows upstream's own line for
 * that (and the credits' Show, Sort, and view switches, which act on that data, are not drawn).
 */
export function AboutTabs({ draft, set }: { draft: Record<string, unknown>; set: (field: string, value: unknown) => void }) {
  const { t, phrase } = useKitEditor()
  const tab = (draft.tab as AboutTab | undefined) ?? 'about'
  const panel = useId()
  return (
    <div className="film-about" data-testid="film-about">
      <Tabs
        className="film-about-tabs"
        size="2xs"
        items={ABOUT_TABS.map(([id, label]) => ({ key: id, label: phrase(label), uiId: `control:dialog.about.tab.${id}`, testId: `film-about-tab-${id}` }))}
        activeKey={tab}
        onChange={(id) => set('tab', id)}
        panelId={panel}
      />
      <div className="film-about-body" id={panel} role="tabpanel" aria-labelledby={tabIdOf(panel, tab)} data-testid={`film-about-${tab}`}>
        {tab === 'about' ? (
          <>
            <p>
              <strong>Kition Film</strong>
            </p>
            <p>{t('help.version', { version: kit.version })}</p>
            <p className="kui-muted film-about-licence">{t('help.licence')}</p>
          </>
        ) : (
          <p className="kui-muted">{phrase(tab === 'contributors' ? 'No contributor data was built into this copy.' : 'No model credits were built into this copy.')}</p>
        )}
      </div>
    </div>
  )
}
