# Attribution

Every non-code asset in Kition Film, with its author, source and license. Each file listed here also has
a `<file>.attribution` sidecar with full details. The rules are in [development.md](development.md#assets): no Adobe
iconography, images or other Adobe assets; open licenses only; every asset attributed.
`cargo xtask assets` checks that this index and the sidecars cover every asset in the repository.

## Asset files

| Asset | Author | Source | License |
|---|---|---|---|
| `conformance/expected/basic.png` | Kition contributors | rendered by `bindings/wasm/examples/checks.rs` with this kit's engine | Apache-2.0 |
| `conformance/expected/basic-scale-2.png` | Kition contributors | rendered by `bindings/wasm/examples/checks.rs` with this kit's engine | Apache-2.0 |
| `web/public/sample/clips/bars.mp4` | the Kition authors | Original work: procedurally generated colour bars and tone, bundled as a sample clip | Apache-2.0 |
| `assets/readme/hero.png` | the Kition authors | Screenshot of Kition Film's editor on the showcase sample six-places-beat-montage (`web/scripts/readme-shots.mjs`) | Apache-2.0 |
| `assets/readme/see-1.png` | the Kition authors | Screenshot of Kition Film's editor: the Timeline and the Markers panel (six-places-beat-montage) | Apache-2.0 |
| `assets/readme/see-2.png` | the Kition authors | Screenshot of Kition Film's editor: a title selected in the Program monitor (aurora-title-card) | Apache-2.0 |
| `assets/readme/see-3.png` | the Kition authors | Screenshot of Kition Film's editor: Effect Controls with keyframes (aurora-title-card) | Apache-2.0 |
| `assets/readme/see-4.png` | the Kition authors | Screenshot of Kition Film's editor: video transitions and a music clip's audio (six-places-beat-montage) | Apache-2.0 |
| `assets/readme/made-1.png` | the Kition authors | Rendered by Kition Film from the showcase sample product-launch-title | Apache-2.0 |
| `assets/readme/made-2.png` | the Kition authors | Rendered by Kition Film from the showcase sample four-up-video-wall | Apache-2.0 |
| `assets/readme/made-3.png` | the Kition authors | Rendered by Kition Film from the showcase sample neon-glitch-stream-intro | Apache-2.0 |
| `assets/readme/made-4.png` | the Kition authors | Rendered by Kition Film from the showcase sample matchday-versus-split | Apache-2.0 |

## Assets drawn or generated in code

These are original work by upstream contributors (see NOTICE) under the MIT License (see NOTICE). None
is traced or derived from Adobe artwork.

| Asset | Where |
|---|---|
| Demo footage (ocean sunset, aurora, city night, dunes, forest, plasma), bars and tone, counting leader, colour matte | `kition-base/crates/media/source/src/generators.rs` |
| Built-in graphics presets (Lower Third – Slab / Rule, Ticker – Crawl, Title – Centered / Boxed, End Credits – Roll, Callout – Pointer / Tag) and their placeholder text | `crates/engine/project/src/graphic_preset.rs` (`builtin_presets`): original designs defined in code with Inter; thumbnails are rendered at runtime, no preset, image or font files |
| Color effect "Look" presets (Teal & Orange, Warm Film, …) | `crates/render/render/src/effects.rs` (`apply_look`): procedural colour transforms, not LUT files |
| Color Presets (Effects panel: Cinematic, Film Emulation, Monochrome, Technical) and their preview picture | `crates/render/render/src/color_presets.rs`: Color effect parameter values chosen by contributors, descriptive names, and a procedural preview picture (dusk sky, ridges, lake, grey ramp, colour chips) |

## Fonts (not in this repository)

The fonts the kit draws text with come from [KitionAI/kition-resources](https://github.com/KitionAI/kition-resources)
(per-file author, source and SHA-256 in its ATTRIBUTION.md). Neither the WebAssembly module nor the
`kition-film` executable has one compiled in, and neither package holds one: `resources.lock.json` lists
them, each with its SHA-256, its license file and the npm package it comes in, and the host lends the
ones a project's text needs. [NOTICE](../NOTICE) carries their copyright lines and the OFL text.

| Font | License | Use |
|---|---|---|
| Inter (`Inter-Regular.ttf`, `Inter-Medium.ttf`, `Inter-SemiBold.ttf`, `Inter-Bold.ttf`, `Inter-Italic.ttf`) | OFL-1.1 | New titles and captions, and any text whose font is missing |
| JetBrains Mono (`JetBrainsMono-Regular.ttf`), Noto Serif (`NotoSerif-Regular.ttf`) | OFL-1.1 | Text that names them, the Timecode effect, and the characters Inter lacks |
| Droid Sans Fallback (`DroidSansFallbackFull.ttf`) | Apache-2.0 | Chinese and Japanese text |
| NanumGothic (`NanumGothic-Regular.ttf`) | OFL-1.1 | Korean text |

## Interface translations

| Catalog | Author | Source | License |
|---|---|---|---|
| `web/src/i18n/es.tsv` | upstream contributors (see NOTICE) | Imported with the upstream project | MIT (see NOTICE) |
| `web/src/i18n/ja.tsv` | upstream contributors (see NOTICE) | Imported with the upstream project | MIT (see NOTICE) |
| `web/src/i18n/pt-br.tsv` | upstream contributors (see NOTICE; added upstream by vangel76) | Imported with the upstream project | MIT (see NOTICE) |
| `web/src/i18n/zh-hans.tsv` | the Kition authors | Written for Kition Film's web editor | Apache-2.0 |

## Downloaded at runtime

These files are never in the repository or the kit package. Kition Film downloads them into the
per-user data directory (`<data dir>/models/<id>/`) only after the user confirms a dialog that shows
the size, the source URL and the license. Every file is pinned to a revision and checked against its
SHA-256 (`crates/engine/speech/src/models.rs`, `docs/features/transcripts.md`).

| Asset | Author | Source | License |
|---|---|---|---|
| Whisper tiny / base / small speech-recognition weights (`model.safetensors`, `config.json`, `generation_config.json`, `tokenizer.json`) | OpenAI | `https://huggingface.co/openai/whisper-{tiny,base,small}` (revisions `169d4a43…`, `e37978b9…`, `973afd24…`); weights released with `https://github.com/openai/whisper` | MIT (weights and code, github.com/openai/whisper); the Hugging Face conversion is labelled Apache-2.0 |
