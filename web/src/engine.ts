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
    // The web build embeds no CJK face, so Chinese titles drew as boxes: the engine is given this
    // one (`addFont`) before a document opens (build-engine.sh copies it from kition-fonts). A
    // missing file is skipped, and those characters stay boxes.
    fonts: [new URL('./fonts/DroidSansFallbackFull.ttf', document.baseURI).href],
  }
}
