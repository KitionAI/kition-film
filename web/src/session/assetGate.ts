import { useCallback, useMemo, useRef } from 'react'
import type { HostConnection } from '@kition/base/editor'
import { refusesAsset, type AssetStore } from '../assets'

type Run = (command: string, params?: Record<string, unknown>, ...rest: never[]) => Promise<string | null>

/**
 * Refuses, with the person's notice, a command that would bring bytes into the project as an asset
 * (importing a LUT) where the host keeps no assets (`assets.ts`): the bytes could reach nobody
 * else. Every other command runs as it would.
 */
export function useAssetGate<S extends { run: unknown }>(host: HostConnection, store: Pick<AssetStore, 'keeps'>, session: S, refused: () => string): S {
  const plainRun = session.run as Run
  const refusedNow = useRef(refused)
  refusedNow.current = refused
  const run = useCallback<Run>(
    async (command, params = {}, ...rest) => {
      if (refusesAsset(command, store)) {
        host.notify({ level: 'warning', title: refusedNow.current() })
        return null
      }
      return plainRun(command, params, ...rest)
    },
    [host, plainRun, store],
  )
  return useMemo(() => ({ ...session, run }), [session, run])
}
