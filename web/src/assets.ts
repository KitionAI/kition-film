/**
 * The project's assets in the host's asset store (Kit UI protocol section 7k, `asset.put` and
 * `asset.get`; the kit asset standard). The text of a LUT imported into the project is named
 * `kition-asset:<sha256>` in the KDM state, and a change carries only that reference, never the
 * bytes: the host keeps the bytes (on the person's machine in the workspace's `.kition/objects/`, on
 * Kition One in its object store). Media files are workspace files the project references by path,
 * not assets.
 *
 * - Every asset the project names is kept in the host's store once ([`FilmAssets.sync`]): a LUT
 *   imported here, and those a `.kfilm` brought when it was opened.
 * - The engine renders with a LUT's text itself, so it is handed the bytes of those it lacks (a
 *   collaborator's LUT, a project opened from its KDM state), read from the host (`wantedAssets`,
 *   then `addAsset`; not an edit).
 * - Importing a LUT is refused with the person's notice where the host keeps no assets
 *   ([`refusesAsset`]): its text could reach nobody else.
 *
 * The host and the engine come in as plain functions, so this module runs without a browser.
 */

/** The host's asset services, as the SDK offers them (`hostKeepsAssets`, `putAsset`, `getAsset`). */
export type AssetStore = {
  keeps(): boolean
  put(bytes: Uint8Array, mime: string, name?: string): Promise<string | null>
  get(ref: string): Promise<{ bytes: ArrayBuffer; mime: string } | null>
}

/** The engine's asset members. */
export type AssetEngine = {
  /** `[{asset, mime}]`: every asset the project names. */
  assets(): Promise<Array<{ asset: string; mime: string }>>
  /** The bytes of one, when the project holds them (else empty). */
  bytes(ref: string): Promise<Uint8Array>
  /** The references of the assets it names and lacks. */
  wanted(): Promise<string[]>
  /** Hands it an asset's bytes; answers whether the project changed. */
  give(ref: string, bytes: Uint8Array): Promise<boolean>
}

/** The commands that bring bytes into the project as an asset (a LUT's text). */
export const ASSET_COMMANDS: ReadonlySet<string> = new Set(['lut.import'])

/** Whether `command` must be refused because the host keeps no assets. */
export function refusesAsset(command: string, store: Pick<AssetStore, 'keeps'>): boolean {
  return ASSET_COMMANDS.has(command) && !store.keeps()
}

/**
 * Keeps the project's assets in the host's store and hands the engine the ones it lacks. One
 * `sync` runs at a time; a call made meanwhile runs once more after it.
 */
export class FilmAssets {
  private readonly kept = new Set<string>()
  private running: Promise<boolean> | null = null
  private again = false
  private readonly store: AssetStore
  private readonly engine: AssetEngine

  constructor(store: AssetStore, engine: AssetEngine) {
    this.store = store
    this.engine = engine
  }

  /** Answers whether the engine took bytes (the project changed). */
  sync(): Promise<boolean> {
    if (this.running) {
      this.again = true
      return this.running
    }
    const run = async () => {
      let took = false
      do {
        this.again = false
        took = (await this.once()) || took
      } while (this.again)
      return took
    }
    this.running = run().finally(() => {
      this.running = null
    })
    return this.running
  }

  private async once(): Promise<boolean> {
    if (!this.store.keeps()) return false
    for (const { asset: ref, mime } of await this.engine.assets().catch(() => [])) {
      if (this.kept.has(ref)) continue
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      if (!bytes.byteLength) continue
      if ((await this.store.put(bytes, mime).catch(() => null)) === ref) this.kept.add(ref)
    }
    let took = false
    for (const ref of await this.engine.wanted().catch(() => [] as string[])) {
      const asset = await this.store.get(ref).catch(() => null)
      if (!asset) continue
      this.kept.add(ref)
      if (await this.engine.give(ref, new Uint8Array(asset.bytes)).catch(() => false)) took = true
    }
    return took
  }
}
