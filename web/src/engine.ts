import type { KitModuleManifest } from '@kition/sdk/editor'
import kit from '../../kit.json'

/** The engine, from this package's own folder. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.film',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_film_kit',
    documentClass: 'FilmDocument',
    // The commands that write only comment threads (kit.json `collaboration.comments.commands`): a
    // person who may only comment runs them on a read-only project.
    commentCommands: kit.collaboration.comments.commands,
    // The web build embeds no CJK face, so such titles drew as boxes: the engine is given these
    // (`addFont`) before a document opens (build-engine.sh copies them from kition-fonts), Droid Sans
    // Fallback for Chinese and Japanese, then NanumGothic for Korean, which it has no face for. A
    // missing file is skipped, and those characters stay boxes.
    fonts: ['DroidSansFallbackFull.ttf', 'NanumGothic-Regular.ttf'].map((file) => new URL(`./fonts/${file}`, document.baseURI).href),
  }
}
