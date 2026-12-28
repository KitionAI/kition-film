import { useEngineQuery, useKitEditor, type ExportValue } from '@kition/base/editor'

/** The same resolved picture settings the engine uses when it writes a movie. */
export function ExportSummary({ value, sequence, label, preset }: { value: ExportValue; sequence: number; label: string; preset?: string }) {
  const { t } = useKitEditor()
  const { width, height, fps, scale } = value
  const resolved = useEngineQuery<{ output: { width: number; height: number; fps: string } }>(
    'export.resolve', preset ? { sequence, preset } : { sequence, width, height, fps, scale },
  )
  const output = resolved?.output
  return (
    <div>
      <p>{label}</p>
      {output && <p>{t('export.picture', output)}</p>}
      {output && !preset && width == null && height == null && (scale == null || scale === 1) && <p>{t('export.size.sequence', output)}</p>}
    </div>
  )
}
