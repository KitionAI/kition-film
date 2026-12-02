import { useEngineQuery, useKitEditor, type ExportValue } from '@kition/sdk/editor'

/** The same resolved picture settings the engine uses when it writes a movie. */
export function ExportSummary({ value, sequence, label, preset }: { value: ExportValue; sequence: number; label: string; preset?: string }) {
  const { host, t } = useKitEditor()
  const { width, height, fps, scale } = value
  const resolved = useEngineQuery<{ output: { width: number; height: number; fps: string } }>(
    'export.resolve', preset ? { sequence, preset } : { sequence, width, height, fps, scale },
  )
  const output = resolved?.output
  const name = host.init.document.path.split('/').pop()?.replace(/\.[^.]+$/, '') || 'Untitled'
  return (
    <div>
      <p>{label}</p>
      <p>{t('export.defaultName', { name: `${name}.${value.format}` })}</p>
      {output && <p>{t('export.picture', output)}</p>}
      {output && !preset && width == null && height == null && (scale == null || scale === 1) && <p>{t('export.size.sequence', output)}</p>}
    </div>
  )
}
