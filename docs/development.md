# Development

## Repository layout

| Path | Contents |
|---|---|
| `crates/` | The engine, in groups: `media/` (time base, frames, media sources, the container and codec crates, and `codecs`, which joins them), `engine/` (`project`, `edit`, `engine`, `audio-dsp`, `captions`, `speech`, `scopes`), `render/` (the compositor, effects, transitions and audio mix), `formats/` (`format`, the `.kfilm` file; `export`, `interchange`, `cfb`), `support/` (`geom`, `color`, `text`, `testkit`) and `kdm/` (`kdm-model`) |
| `bindings/` | `wasm`: `kition-film-kit`, the engine behind the Kition SDK's `KitDocument`, compiled to WebAssembly for the editor; `headless`: `kition-film`, the headless executable that Kition's agent drives |
| `web/` | The editor (React, on `@kition/sdk/editor`); a host shows it in an iframe, and `web/dev.html` is a host for development |
| `kit.json` | The kit manifest |
| `agent/` | The agent guide (`guide.md`) and checks |
| `conformance/` | The agent conformance fixtures (`.kfilm` projects) that cases and tests refer to |
| `features.yaml`, `cases/` | The feature catalogue and its cases ([quality.md](quality.md)) |
| `docs/` | These documents: the entry documents, `features/` (one document per feature), `parity/` (the comparison with the target application) and `testing/` (how the engine and the editor are tested, and the regression scenarios) |
| `assets/` | The bundled Latin fonts (`assets/fonts/`) and the README's pictures (`assets/readme/`), each with its `.attribution` sidecar |
| `tools/` | `tools/xtask`: `cargo xtask layers`, `assets`, `wasm`, `fixtures`, `ci` and `ai` |

Crates are named `kition-film-<dir>` (`crates/media/time` is `kition-film-time`); the exception is
`crates/kdm/kdm-model`, which is `kdm-model`. Layers and what each crate does are in
[architecture.md](architecture.md) §1.

Setup, the check every change passes and the pull-request rules are in
[CONTRIBUTING.md](../.github/CONTRIBUTING.md). Three rules must never be broken and override everything
else: [Never crash](architecture.md#never-crash), [Assets](#assets) and
[Other vendors' products and code](#other-vendors-products-and-code). This document holds what is
specific to working inside this repository. Read
[architecture.md](architecture.md) and the README of the crate you will change first.

## Build and test

```sh
cargo build -p kition-film                                    # the headless executable
cargo build --release -p kition-film                          # the same, optimized
cd web && pnpm install && pnpm engine && pnpm dev             # the editor, served at web/dev.html
cd web && pnpm test:flow                                      # the editor's flow tests
cargo test --workspace                                        # the engine
cargo xtask ci                                                # the full checks, which the kit's CI run runs (below)
```

On a developer machine run only the fast checks: `cargo fmt --all -- --check`, `cargo check -p
<touched crates> --all-targets`, `cargo xtask wasm` and `pnpm typecheck` in `web/`. The full checks
run on GitHub in the kit's CI run: `.github/workflows/ci.yml` calls Kition's reusable kit CI, which
runs clippy, `cargo test --workspace`, `cargo xtask ci` and every `test:*` script of `web/`. A
change is done when the CI run of its commit is green and the commit is on `origin/main` (Kition's
`scripts/kit-ci.sh` `push`, `wait`, `land`).

The Rust engine pins its SDK dependencies in `Cargo.toml`. The shared `kition-media-*` codecs and
containers use a separate revision of the same repository.

Dev builds compile dependencies at `opt-level = 2` and workspace crates at `opt-level = 1` (the
codec crates listed in `Cargo.toml` at 3). For codec speed, use `--release`.

By default `pnpm install` in `web/` installs the published `@kition/sdk` and `@kition/tessera`
packages from npm, at the versions the committed `web/pnpm-lock.yaml` pins, so the editor needs no
other checkout. To work against local checkouts instead, run `KITION_LINK=1 pnpm install` in
`web/`: `web/.pnpmfile.cjs` then links `@kition/sdk` to the kition-sdk checkout's `packages/sdk`
and `@kition/tessera` to the kition-tessera checkout's `packages/tessera` next to this repository
(or the ones `KITION_SDK` and `KITION_TESSERA` name), each one whose package is there. Both
packages' `exports` point at their built `dist/`, so build them in the checkouts first. The linked
install rewrites `web/pnpm-lock.yaml`; do not commit that lockfile.

ffmpeg and ffprobe are optional: they are the test oracle and fixture generator only, and oracle
tests skip without them ([testing/README.md](testing/README.md) §2). H.264 and HEVC fixtures need an ffmpeg
built with libx264 and libx265.

`cargo xtask` is an alias in `.cargo/config.toml` for `cargo run -p xtask --`. Besides `ci`:
`cargo xtask layers` checks the dependency layering ([architecture.md](architecture.md) §1),
`cargo xtask assets` checks asset attribution, and `cargo xtask wasm` checks every L0–L4 crate and
`kition-film-kit` for `wasm32-unknown-unknown`.

The workspace takes its members by glob (`crates/*/*`, `bindings/*`, `tools/xtask`), so one broken
`Cargo.toml` breaks every build: keep every manifest valid, including half-finished crates. A
private `CARGO_TARGET_DIR` is fine: test fixtures always go to `<repo>/target/fixtures/`.

### Rewrite the committed projects

Every committed `.kfilm` is written by the kit's own code, so a change to what a project file holds
is followed by writing them again (from the repository root). Set `KITION_REPRODUCIBLE_IDS` (a
number, the seed; for example `KITION_REPRODUCIBLE_IDS=1794182400`) for each command: the writers
then count the document id, actors and object ids from it, and two runs write the same bytes:

1. `cargo run -p kition-film-kit --example checks -- conformance`: the conformance projects and
   their expected previews (`conformance/`);
2. `cargo run -p kition-film-kit --example inputs -- .`: the case inputs (`cases/*/*/input/*.kfilm`)
   and the model's fixture (`crates/kdm/kdm-model/tests/fixtures/edit.kfilm`);
3. `cargo run -p kition-film-kit --example sample -- web/public/sample/films/Sample.kfilm`: the
   editor's sample, natively (`bindings/wasm/examples/sample.rs` mirrors `web/scripts/sample.mjs`,
   which writes the same project with the WebAssembly engine; change the two together).

`bindings/wasm/tests/inputs.rs` and `crates/kdm/kdm-model/tests/fixtures.rs` check that each file is
what its writer writes.

### Take the README pictures

The README's editor pictures (`assets/readme/hero.png`, `see-1.png` … `see-4.png`) are taken by
[`web/scripts/readme-shots.mjs`](../web/scripts/readme-shots.mjs) on kition-sdk's shared runner
(`tools/readme-shots/shots.mjs`). It starts the development host and opens the showcase samples
`film/six-places-beat-montage` and `film/aurora-title-card` from a kition-showcase checkout next to
this repository (or the one `KITION_SHOWCASE` names); both use the kit's procedural demo footage.
Each picture is taken at 1440 × 900, device scale 2, in the Classic display mode, light theme and
English. It needs the built engine in `web/public/` and a kition-sdk checkout next to this
repository (or `KITION_SDK`); it is a tool, not a test.

```sh
cd web
node scripts/readme-shots.mjs              # every picture, or name some: hero see-3
pngquant --quality 70-90 --force --ext .png ../assets/readme/hero.png ../assets/readme/see-*.png
```

Look at every picture before committing it, and keep each one under 400 KB. `made-1.png` …
`made-4.png` are the `thumb.png` of four showcase samples (`product-launch-title`,
`four-up-video-wall`, `neon-glitch-stream-intro`, `matchday-versus-split`), copied as they are.
Every picture has its `.attribution` sidecar and a row in [attribution.md](attribution.md)
(`cargo xtask assets`).

### Publish

Kition Film is published on npm, as `@kition/film` (the editor, the engine and its fonts: the
`film-ui/` folder) and `@kition/film-<platform>` (`kit.json` and the headless executable
`kition-film` for one platform). They are built on GitHub, never on a developer machine: the Package
workflow (`.github/workflows/package.yml`, which calls Kition's reusable `kit-package.yml`) builds
the commit it is started on, with `gh workflow run package.yml -R KitionAI/kition-film`, and
publishes what npm lacks of the version in `kit.json`. A version on npm is never replaced: bump
`version` in `kit.json` to publish a change. Releasing is the maintainers' step: agents do not start
the Package workflow and do not change the version.

### Building with kition-fonts

Font assets live in [KitionAI/kition-fonts](https://github.com/KitionAI/kition-fonts), never in this
repo. It is an optional build input, not a Cargo dependency:

```sh
git clone https://github.com/KitionAI/kition-fonts ../kition-fonts
KITION_FONTS_DIR="$PWD/../kition-fonts" cargo build -p kition-film-kit
```

Use an absolute path: `build.rs` runs in `crates/support/text`, so a relative `KITION_FONTS_DIR` would
resolve from there. `crates/support/text/build.rs` reads its `fonts/manifest.txt` and embeds the fonts as
`kition_film_text::fonts::KITION_FONTS`. Without `KITION_FONTS_DIR`, `KITION_FONTS` is empty and the
kit uses its bundled fonts and those the host adds. A `KITION_FONTS_DIR` that is not a checkout is a
build warning, or an error with `KITION_FONTS_REQUIRED=1`. Tests on these fonts' glyphs skip when
it is empty; when you touch fonts, run the gates both with and without it.

## How to add…

### A command

1. Add a `cmd!` (action) or `query!` (read-only) entry to `build()` in
   `crates/engine/engine/src/commands.rs`. This is the real entry for `sequence.lift`:
   ```rust
   cmd!("sequence.lift", "Lift", ["Sequence"], Some(";"), "{}", has_in_out, |s, _| {
       let r = in_out_range(s)?;
       let tg = s.targeting().targeted;
       s.edit_sequence("Lift", |q, ctx, _| Ok(edit::lift(q, &tg, r, ctx)))?;
       Ok(Value::Null)
   }),
   ```
   - Id: `area.camelCase`, following the menu it appears in.
   - `enabled`: reuse a predicate (`always`, `has_seq`, `has_selection`, `has_in_out`, …) or write
     one that returns `Err("human reason")`.
   - Read time with `time_p` so `time`, `frame`, `seconds` and `timecode` all work.
   - Mutate only through `s.edit(…)` or `s.edit_sequence(…)`, so the change is undoable and
     validated.
   - Put pure timeline logic in `kition-film-edit` as a function on `&mut Sequence`, with unit or
     property tests there.
2. Add tests to `crates/engine/engine/src/tests.rs`: execute, assert, undo, redo, and check the disabled
   case.
3. The kit describes every command to agents in `bindings/wasm/src`: `descriptions.rs` says what it
   does and `reads.json` which editor state it reads (see `sequence.lift` in both);
   `bindings/wasm/tests/commands_described.rs` and `tests/acts.rs` check them. A new feature also
   gets an entry in `features.yaml` and a case ([quality.md](quality.md)).

### A video effect

1. Define it in `build_effects()` in `crates/engine/project/src/effect.rs` with the `video(id, name,
   CATEGORY, params)` helper. Parameter helpers cover floats with slider ranges, choices, bools,
   angles, points, colours, curves and wheels.
2. Implement it as a match arm in `render::effects::apply` (`crates/render/render/src/effects.rs`). It
   works on a linear-light premultiplied f32 `Image`. Scale pixel-size parameters by `cx.px_scale`
   so reduced-resolution playback matches full resolution. Unknown ids are a no-op.
3. Add a test in `crates/render/render/src/tests.rs`. This repository has no GPU compositor: every
   effect runs on the CPU.

Audio effects implement `AudioEffect` in `crates/engine/audio-dsp` and register in its `effects()`
registry. Then add an `audio(…)` definition in `effect.rs` and a `Mapping` from project parameters
to DSP parameters in `crates/render/render/src/audio_fx.rs`. The DSP must give the same output however the
stream is cut into blocks (there are tests for this).

### A transition

1. Define video transitions with `tr(id, name, FOLDER, badges, params)` in
   `crates/engine/project/src/vtransition.rs` (ten `Video Transitions/*`
   folders plus `Legacy/Video Transitions`). Parameters are not animatable. Never rename an id:
   projects store it. Audio transitions are `EffectKind::AudioTransition` defs in `effect.rs`.
2. Implement it in the matching module of `crates/render/render/src/transitions/` (`wipe`, `motion`,
   `dissolve`, `lights`, `grunge`, `special`, `legacy`): read params through `Tx`, build pixels with
   `paint`, shape wipes with `wipe::field_wipe` (feather/border/anti-aliasing for free) and 3D moves
   with `cards`. Audio crossfade curves go in `transitions::audio_gains`. The property tests run over
   every transition automatically; re-bless `expected_fingerprints.txt` (see [testing/README.md](testing/README.md) §3).
3. It can then be applied with `sequence.applyVideoTransition {"effect": "<id or name>", "params":
   {...}, "reverse": bool}` and edited with `sequence.setTransition`; `effect.list {"folder":
   "Video Transitions/Wipe", "detail": true}` lists it with its parameters.

### A codec or container crate

1. **Spec first.** Work only from the public specification (ITU-T, ISO/IEC, IETF RFCs, SMPTE,
   published container specs). Never copy GPL/LGPL code, and follow
   [Other vendors' products and code](#other-vendors-products-and-code) on reading other
   implementations. Name the spec edition in the crate README.
2. Create `crates/media/<name>` as an L0 crate that depends only on `kition-media-bitstream` (plus
   `thiserror` and optional `rayon` behind a `threads` feature). Add `[lints] workspace = true`, add
   it to `[workspace.dependencies]`, and add it to `LAYERS` in `tools/xtask/src/main.rs`. It must build
   for wasm32.
3. Test it against ffmpeg as an oracle (see [testing/README.md](testing/README.md)):
   - generate fixtures with ffmpeg on first use into `target/fixtures/<crate>/`;
   - skip with a message when ffmpeg is missing;
   - never commit media.
4. Wire it in:
   - decoders: a `VideoDecoderFactory` in `crates/media/codecs` (`video.rs`, default list in `lib.rs`);
   - containers: an `Opener` in `codecs::openers()`;
   - encoders: an `export::VideoEncoder` / audio encoder plus a `Format` in `crates/formats/export`.
5. Write the README: features, API, test matrix, accuracy and speed numbers, limitations. Use
   `crates/media/prores/README.md` as the model.

### An editor panel or widget

- The editor's panels live in `web/src/` (React, on `@kition/sdk/editor`). Project changes go through
  the engine's commands, never by mutating the document directly.
- Ribbon labels and command titles are the editor's English text, translated by its catalogs in
  `web/src/i18n/` and, where those lack a label, by `PHRASES` in `web/src/strings.ts` (with
  the editor's own `en-US` and `zh-CN` strings). Chinese has its own catalog,
  `web/src/i18n/zh-hans.tsv`: every label the editor draws gets an entry there (or in
  `zh-CN` for its own strings) in the same change, which `pnpm --dir web test:parity` and the flow
  test check.
- A new table or const of labels drawn through a variable (`phrase(TABLE[key])`, a message passed
  to `status`) is registered in `LABEL_TABLES` in `web/parity/i18n.mjs`, so the check reads it.
- Engine and error text goes to the status bar through `errorStatus`, not `status`.
- Look at the result: `cd web && pnpm dev` and drive it in `web/dev.html`.

## Assets

No Adobe artwork, and every asset licensed and attributed. This rule has no exceptions.

**What counts as an asset:** any image, icon, cursor, logo, illustration, screenshot, font, colour
LUT, preset, template, sound, music, video, 3D model, or other non-code media. This covers files in
the repository, bytes embedded in code (`include_bytes!`, base64, data URIs), and data hard-coded to
reproduce an image (for example, point lists traced from someone else's icon).

1. **No Adobe iconography, images or other Adobe assets**, in any form:
   - no icons, cursors, logos, splash screens, UI artwork or screenshots from any Adobe product;
   - no Adobe fonts, LUTs, presets, templates, sound effects, stock media or sample projects;
   - no traced, redrawn, recoloured or "inspired-by" copies of Adobe icons. Icons may follow generic
     conventions (a play triangle, a razor blade, a stopwatch), but each is drawn from scratch
     without reference to Adobe's artwork.
2. **Every asset is open**: open-source licensed (MIT, Apache-2.0, BSD, ISC, zlib, SIL OFL…), public
   domain / CC0, or Creative Commons (CC BY or CC BY-SA; no NC or ND licenses), **or** created by a
   contributor who owns it and licenses it to the project under the project license (Apache-2.0).
   If the license is unknown or unclear, the asset does not go in.
3. **Every asset has an attribution sidecar.** Next to each asset file `X`, add `X.attribution`:
   ```text
   asset:        <file name>
   title:        <what it is>
   author:       <creator / copyright holder>
   source:       <URL, or "original work" for contributor-made assets>
   license:      <SPDX id or license name>
   license-file: <path to the license text, if the license requires shipping it>
   added:        <YYYY-MM-DD> by <contributor>
   notes:        <how it was made or modified; for screenshots, what is shown>
   ```
   Then add a row for the asset, with its path in backticks, to [attribution.md](attribution.md).
   `cargo xtask assets` (part of `cargo xtask ci`) fails if an asset lacks a sidecar or a row.
4. **Screenshots** show only this kit (or other open projects), with media we generated or media
   that is itself openly licensed. Screenshots of Adobe products are never committed.
5. **Code-drawn assets** (procedural demo media, generators) are original work under the project
   license and are listed in [attribution.md](attribution.md).
6. **When in doubt, leave it out**, and draw or generate it yourself. Third-party marks (Adobe,
   GitHub and other logos) stay out: draw a generic icon instead.

In this kit the code-drawn assets are the procedural demo footage in `crates/media/media` and the
procedural looks in `crates/render/render`.

**Fonts live in [KitionAI/kition-fonts](https://github.com/KitionAI/kition-fonts), not here.** Don't
commit new font files to this repository (the Latin UI fonts already in `assets/fonts/` stay): add the
font to kition-fonts and use it through `kition_film_text::fonts::KITION_FONTS`, which is empty when
`KITION_FONTS_DIR` is unset; code using it must work then. See
[Building with kition-fonts](#building-with-kition-fonts).

`assets/fonts/Inter-Regular.ttf.attribution` is an example sidecar. For your own work, use
`source: original work` and the project license (`Apache-2.0`). `cargo xtask assets` checks every
tracked file with a media extension (images, fonts, LUTs, audio, video, PDF, project files…):

- the sidecar exists;
- `asset`, `title`, `author`, `source`, `license` and `added` are filled in;
- the license is not NC, ND, Adobe or proprietary;
- the path appears in `docs/attribution.md`;
- the path does not mention Adobe or Premiere;
- no sidecar is orphaned.

## Other vendors' products and code

- Nothing is read, disassembled or copied from Adobe's or any other vendor's product.
- No GPL, LGPL or AGPL code is copied (FFmpeg, x264, x265, LAME, MLT, Kdenlive, Shotcut, Olive,
  Natron, Blender, Glaxnimate, Synfig, Friction, frei0r, G'MIC…).
- Adobe's expression and scripting implementations, `.ffx` presets and effect plug-ins are never
  read or copied; the public expression and scripting references describe behaviour only.
- Codecs and formats are implemented from public specifications (ITU-T/ISO/IEC standards, IETF
  RFCs, the VP9 and AV1 bitstream specifications, SMPTE documents, published container
  specifications). The source of reference or third-party decoders and encoders is not read while a
  format is implemented, even when it is permissively licensed (libvpx, libopus, libaom, dav1d,
  openh264…): specification text and conformance vectors only. The crate README records the
  specification edition used.
- ffmpeg and ffprobe are used only as external test oracles and fixture generators. They are never
  linked, bundled or shipped.
- Dependencies use permissive licenses: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, BSL-1.0, or
  MPL-2.0 used unmodified.
