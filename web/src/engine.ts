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
    // The engine has no font of its own: it asks for the files a project's text is drawn with
    // (build-engine.sh puts all of them here), so a project in English loads no Chinese font.
    packageFonts: new URL('./fonts/', document.baseURI).href,
  }
}
