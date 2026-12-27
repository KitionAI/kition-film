# Architecture

Kition Film is a Cargo workspace of small crates with strictly enforced layering. The engine is
headless: every feature is a command with a stable id, which both of its hosts run: the kit's
editor (`web/`, with `bindings/wasm` compiled to WebAssembly) and the headless `kition-film` that
Kition's agent drives.

Design principles:

1. **Engine-first.** Project-changing actions go through `Session::execute(id, params)`.
2. **Everything is a command.** Stable id, label, menu path, shortcut, parameter doc, `enabled()`
   predicate with a human-readable reason, and `run()`.
3. **Exact time.** Integer ticks, rational frame rates. No `f64` seconds in edit math.
4. **Copy-on-write snapshots.** The project is an `Arc<Project>`. Undo is a stack of snapshots, and
   background readers (playback, export) hold a snapshot without locking.
5. **CPU compositor.** `render` draws every frame on the CPU, for the monitors and for export.
   There is no GPU path.
6. **Pure Rust, from public specifications.** Codecs and containers are written from public
   specifications, and no code is copied from another product or from GPL, LGPL or AGPL code
   ([development.md](development.md#other-vendors-products-and-code)).

## The kit and its host

- The kit draws **its own editor**: `web/` is a React app on `@kition/sdk/editor` (kition-sdk's
  shared kit UI library) with the menu bar, the program monitor, the transport and the track
  timeline. A host (Kition, or `web/dev.html` for development) shows it in an iframe and talks to it
  over the Kit UI protocol (`kition-kit-ui/1`, kition-sdk `docs/platform/reference/ui-protocol.md`).
  The editor is styled only with the host's theme tokens and the kit-editor components, and files go
  only through the host.
- `bindings/wasm` compiles the engine to WebAssembly on the public `KitionAI/kition-sdk` crate; the
  editor runs it in a Web Worker. The kit contract and the Kition platform rules live in kition-sdk
  (`docs/platform/kits/engine.md`, `docs/platform/reference/ui-protocol.md`), the agent protocol in
  KHP ([kitharness/kitharness](https://github.com/kitharness/kitharness)); they are changed there,
  not here. `kition-film-kit` keeps passing `kition_kit::testing::check_contract`.
- Media are read only through `kition_kit::host` (lent files): synchronous ranged reads the host
  serves from the workspace. The engine never reads the filesystem directly, never loads a whole
  video, and treats a missing file as an ordinary error ("media offline").

## Never crash

People trust Kition Film with hours of work. A malformed file, a bad command parameter, a corrupt
preset or project, an odd keystroke or a full disk must give an error the user (or agent) can act on,
never a crash and never lost work. This rule outranks feature work: a feature does not ship by adding
a panic path, and a crash is fixed before anything is built on top of it.

1. **Fail with `Result<T, E>`.** Return the crate's error type and propagate with `?`; add context
   (`map_err`, an error variant) instead of discarding it. The editor reports the error (status bar,
   error dialog) and carries on.
2. **No panicking shortcuts outside tests:** no `unwrap()`, `expect()`, `panic!`, `unreachable!`,
   `todo!` or `unimplemented!`. Use `?`, `ok_or(..)?`, `let Some(x) = .. else { return Err(..) }`,
   `if let`, or a fallback that is truly correct (never one that silently corrupts a project). An
   unfinished feature returns an "unsupported" error. The only exception is a call that is provably
   infallible from local code alone (a literal that always parses): a single-item
   `#[allow(clippy::expect_used)]` with the reason.
3. **No `unsafe`** (`unsafe_code = "forbid"` for the whole workspace, with no exception).
4. **Every input-derived number is hostile.** Media files, project and interchange files, presets,
   fonts, command parameters (from the editor or an agent) and UI state are untrusted. Index and slice
   with `get()` (or validate bounds once, up front, for a hot loop); slice strings only at char
   boundaries; use `checked_*` / `saturating_*` for lengths, offsets and counts; never divide by a
   value that can be zero (frame rates, timescales, sample rates, sizes); don't cast negative or NaN
   values to integers; don't call `clamp` with bounds that can cross; cap allocations sized by input.
5. **Bound recursion and loops.** Projects can be cyclic (nested sequences) or deeply nested: walk
   them with seen-sets or depth limits.
6. **Don't cascade.** Lock poisoning is not fatal: `lock().unwrap_or_else(PoisonError::into_inner)`.
   Every thread or job (export, previews, proxies, decoding workers…) runs under `catch_unwind` and
   reports a failure as an error: a dead worker leaves monitors blank or jobs "running" forever.
7. **The last-resort guard is not a defense.** The kit has no panic hook and no crash log. Each
   command and each background job runs under `catch_unwind`, so a panic that escaped rules 1–6
   reaches the caller as an "internal error" instead of ending the session; rules 1–6 are the defense.
8. **Prove it.** Every crash fix comes with a small synthetic regression test that panicked before
   the fix. Parsers and decoders get mutation-fuzz tests (truncation, bit flips, corrupt sizes) run
   under `catch_unwind`; new commands get hostile-parameter tests. Fuzzer findings become tests.
9. **Enforced:** clean crates carry `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
   clippy::unimplemented, clippy::todo, clippy::unreachable)]` in their crate root (most as
   `cfg_attr(not(test), deny(..))`), until every crate is clean and the lints move to
   `[workspace.lints.clippy]`. `.clippy.toml` allows them in tests: a failing test fails loudly.

## 1. Layers

```text
 L6  bindings/headless
 L5  kition-film-kit
 L4  engine · kdm-model
 L3  render · export
 L2  edit · interchange · captions · speech · codecs (integration tests)
 L1  project · text
 L0  geom · testkit (dev-dependency only)
```

Crates are named `kition-film-<dir>` (`crates/engine/project` is `kition-film-project`), except
`crates/kdm/kdm-model`, which is `kdm-model`. The kit's headless executable is `kition-film`; the
kit's editor runs `bindings/wasm` compiled to WebAssembly.

| Crate | Layer | Purpose |
|---|---|---|
| `geom` | L0 | `Vec2`, `Rect`, `Affine`, Motion-transform composition |
| `testkit` | L0 | test-only helpers, used only as a dev-dependency: ffmpeg/ffprobe discovery, fixture dirs, expected images ([testing/README.md](testing/README.md)) |
| `project` | L1 | document model, effect definitions, keyframes |
| `text` | L1 | text engine: font database (the kit's OFL fonts, those the host lends; see [Fonts](#fonts)), shaping (harfrust), bidi, line breaking, paragraph layout, glyph/path rasteriser, strokes ([crates/support/text/README.md](../crates/support/text/README.md)) |
| `codecs` | L2 | Integration tests for concurrent requests to the SDK’s decoder cache |
| `edit` | L2 | pure edit algebra (insert, overwrite, razor, ripple, roll, slip, slide, rate stretch…; text-based editing: `edit::transcript`) |
| `speech` | L2 | speech-to-text: `Transcriber` trait, Whisper model catalogue + verified downloader (feature `download`), pure-Rust Whisper inference on candle with word timestamps (feature `whisper`), speaker labelling ([features/transcripts.md](features/transcripts.md)) |
| `interchange` | L2 | Film's side of timeline interchange: a project as the Kition SDK's neutral timeline and back (every id kept), film's effect catalogue and producer for the SDK's EDL, FCP7 XML, FCPXML, OTIO, AAF and OMF readers and writers (`kition-media-interchange`); ALE; merging an imported fragment into the open project (no file I/O; the engine supplies rendered audio essence) ([README](../crates/formats/interchange/README.md)) |
| `render` | L3 | sequence evaluation, CPU compositor, video effects (`effects`, `vfx`; effects needing other frames or tracks read them through `vfx::FxEnv`), transitions, audio mix |
| `scopes` | L3 | video scope maths: waveform, parade, histogram, YUV / HLS vectorscopes, numeric summaries ([crates/engine/scopes/README.md](../crates/engine/scopes/README.md)) |
| `export` | L3 | render → encode → mux pipeline, progress/cancel |
| `engine` | L4 | `Session`, command registry, undo history, media pool, jobs, interchange glue |
| `kdm-model` | L4 | Kition's `kit.film` KDM bridge: `FilmModel` (a `kition_kit::session::KitModel`) maps `kition-film-project`'s `Project` to a replicated document — bins, items, sequences, tracks, clips, transitions and effects as KDM objects that merge finely, everything else through an opaque `json` register next to it. `cargo xtask layers` gives it `engine`'s own layer (nothing between `format`'s L3 and `engine`'s L4) with `engine -> kdm-model` as the listed same-layer edge |
| `kition-film-kit` | L5 | Kition's in-page Film engine: the engine headless behind the Kition SDK's `KitDocument`, compiled to WebAssembly; media through the SDK's lent files |
| `kition-film` | L6 | the kit's headless executable, on the Kition SDK's `kition-headless`; Kition's agent drives it, there is no desktop window |

The engine uses [Kition SDK’s media crates](https://github.com/KitionAI/kition-sdk/tree/main/crates/media)
at the same revision as the kit protocol. `kition-media-codecs` selects the decoder and manages the
frame cache. It uses `kition-media-source`, `kition-media-frame`, `kition-media-color` and
`kition-media-time`. The mixer uses `kition-media-audio-dsp`. Export uses individual encoders
and container writers from the same directory.

The editor (`web/`) and `kition-film` are the engine's only hosts: this repository has no desktop
app, no GPU compositor and no OS media layer.

### What `cargo xtask layers` enforces

The table of layers lives in `tools/xtask/src/main.rs` (`LAYERS`). It also reserves names for planned
crates. The check reads `cargo metadata` and looks at normal and build dependencies (dev-dependencies
are exempt):

| Rule | Detail |
|---|---|
| Every crate has a layer | A new crate fails the check until it is added to `LAYERS`. |
| Only downward edges | A crate may not depend on a crate in a higher layer. |
| Same-layer edges are listed | From L1 up, a same-layer edge must be in `SAME_LAYER`: `export→render`, `engine→kdm-model`. |
| L0 codecs stay standalone | L0 crates other than `geom`, `testkit` may depend on no workspace crate (kition-sdk's `kition-media-bitstream` is allowed). External crates such as `thiserror` and `rayon` are allowed. |

`cargo xtask wasm` runs `cargo check --target wasm32-unknown-unknown` on every L0–L4 crate and
`kition-film-kit`, so everything up to the engine stays portable to the in-page WebAssembly
build. `unsafe_code = "forbid"` applies workspace-wide, with no exception.

## 2. Time base

All time is `kition_media_time::Tick(i64)` at `TICKS_PER_SECOND = 254_016_000_000`.

That number divides evenly into the frame duration of every broadcast rate (23.976, 24, 25, 29.97,
30, 48, 50, 59.94, 60, 120…) and the sample duration of every common audio rate (8 kHz to 192 kHz,
including the 44.1 kHz family). So frame and sample positions are exact integers, edits never drift
at 29.97, and audio and video line up to the sample.

| Type | Use |
|---|---|
| `Tick` | timeline and media positions and durations |
| `FrameRate { num, den }` (stored as `{numerator, denominator}`) | `frame_duration()`, `tick_of(frame)`, `frame_at(tick)`, `snap(tick)` |
| `TimeRange` | half-open `start + duration` |
| Timecode | display only (SMPTE NDF/DF, frames, feet+frames, samples); `parse_timecode` and `format_time` |

Commands take time as `time` (ticks), `frame`, `seconds` or `timecode`; the engine converts once at
the boundary.

## 3. Data model (`kition-film-project`)

```text
Project
├─ root: Bin                         tree of bins
├─ items: map ItemId → ProjectItem   flat
│    kind: Media(MediaClip) | Sequence(Sequence) | Subclip{..} | AdjustmentLayer{..} | Graphic{..}
└─ next_id

Sequence
├─ settings: frame rate, size, sample rate, …
├─ video_tracks / audio_tracks: Vec<Track>
├─ markers, mark_in / mark_out
Track
├─ locked, sync lock, targeting, mute/solo/visibility
├─ items: Vec<TrackItem>             sorted, never overlapping
├─ transitions: Vec<Transition>
└─ audio: volume, pan, effects (mixer inserts), mixer: MixerStrip
     (automation mode + lanes, sends, output, record arm, solo safe, input map)
Sequence (audio) ─ submix_tracks: Vec<Track>, master_volume / master_effects / master_mixer
TrackItem (a clip instance)
├─ item: ItemId, start (timeline ticks), source_in (media ticks), duration, speed
├─ link group, label, enabled
└─ effects: Vec<EffectInstance>      intrinsic Motion/Opacity/Volume… first, then standard effects
EffectInstance
├─ effect id, enabled, params: id → constant value or keyframe track
└─ masks: Vec<Mask>                  path (keyframable Bézier), feather, opacity, expansion, inverted, mode
```

- **Graphic clips** ([features/graphics.md](features/graphics.md)) reference a `Graphic` canvas item; their text and
  shape layers are hidden `graphicText` / `graphicShape` effect instances on the track item.
- Everything is plain serde data. `Sequence::check()` validates the invariants (no overlaps, unique
  ids), and the engine runs it after every sequence edit.
- Timeline positions are sequence ticks; `source_in` and keyframes are in media time, so trims and
  splits never move keyframes.
- **Effect definitions are data.** `project::effect::effect_defs()` lists every video effect,
  audio effect and transition with its parameter schema. The Effects panel tree, the Effect
  Controls rows and the parameter docs agents see are all generated from it.
- **Project files** (`.kfilm`) are a ZIP container: `mimetype`, `meta.json` (the format, the
  versions and the project's `docId`) and `content.json`, the project's KDM content (the
  `kit.film` KDM state's state with its document id and object ids, no history); the file holds
  no bytes (the text of an imported LUT is an asset the host keeps; a package carries it as an
  `assets/<sha256>` entry), and entries this build does not know are written back. Opening a file opens its KDM state, so the document id and the ids survive a save; media
  stay workspace-relative path references. The container is kition-sdk's `kition-container` (the
  Kition document file, `KitModel` M25 to M27); `kition-film-format` declares Film's format for it
  (`FILM`: media type, `not-a-film`, `newer-version`) and refuses the earlier JSON layout on top,
  `kdm_model::file` the content (`docs/features/project-files.md`). Saves are atomic: write a
  temporary sibling file, then rename it over the target.

### 3.1 Stored values

What a `.kfilm`'s `content.json` holds follows kition-sdk's `KitModel` M28 to M30 and `KitLinks`
LR-S1, and it is the same JSON that commands take and answer, `inspect` reports and the editor
reads (one value, one JSON form). The engine's Rust types carry it in their serde attributes;
`kition_film_project::stored` holds the values whose JSON differs from their Rust shape. The
interchange formats (EDL, FCP 7 XML, FCPXML, AAF, OMF, OTIO's own members) are written from the
Kition SDK's timeline, which film's interchange crate maps from the Rust values, so their output
does not follow from this JSON; what OTIO's `kition-film` metadata member holds under `ext`,
beyond the timeline's typed members (the sequence settings the timeline does not type, master
volume and effects, track effects, clip and transition effects without the parameters the timeline
types), is this JSON.

- **Form.** Member names are lower camelCase (`frameRate`, `markIn`, `gain`, `sourceChannels`);
  words are lower camelCase (`"chapter"`, `"webLink"`, `"lavender"`, `"frameSampling"`; the
  primaries BT.601 625-line and 525-line are `"bt601Line625"` and `"bt601Line525"`). A value of
  several shapes names its shape by `kind`: a parameter value (`{"kind":"float","value":0.5}`,
  `{"kind":"point","x":960,"y":540}`, `{"kind":"color","value":{"rgb":"#FF0000"}}`, `{"kind":"bool",…}`,
  `{"kind":"choice","value":"screen"}` (the option's word, by the effect's definition), `{"kind":"text","text":"…"}`, `{"kind":"curve","points":[…]}`,
  `{"kind":"path","path":{…}}`), a generator (`{"kind":"colorMatte","color":[…]}`,
  `{"kind":"demo","scene":"oceanSunset"}`), an item kind (`{"kind":"subclip","parent":7,…}`), a
  bin entry and a pin target. No `null` is written: an unset member is left out, an unset
  register is not in the content, and a reader takes a missing member as unset. A point
  parameter's "auto" coordinate (NaN in the engine) is a coordinate left out. A text parameter
  named `text` keeps its text in its `Param` object's `text` field, and its `value` is then
  `{"kind":"text"}`.
- **Media links.** A media item's file and its proxy are files of the workspace, stored as links
  (`{"kind":"media","target":{"path":"../clips/a.mov"}}`, kition-sdk's `kdm.Link`), the path
  relative to the project; the item's `identity` (`size` in bytes, `fingerprint`, 16 hexadecimal
  digits) sits beside the link. The links the project reports to the host (`linksOf`, KitLinks
  LK1) are these.
- **Assets.** A LUT's text is an asset reference (`Lut.asset`, a `blob` field:
  `{"asset":"kition-asset:<sha256>","mime":"text/plain","size":n}`, `KitModel` M30); `name`,
  `format` and `sourcePath` are the LUT's own registers beside it.

Units:

| Value | Unit |
| --- | --- |
| A time or a duration (`Clip.start`, `duration`, `sourceIn`, a transition's, a marker's, a caption's, `Sequence.duration`, a keyframe's `time`, `markIn`, `markOut`, `frameHold`, a media item's `duration`, a transcript word's times) | ticks, 254 016 000 000 per second (`kition_media_time::TICKS_PER_SECOND`), exact for every frame and sample rate. The registers above are decimal strings (`"508540032000"`) and a tick inside a `json` value is a JSON integer up to ±2^53 and its decimal string beyond: 2^53 ticks is about 9.85 hours, past which a JSON number is not exact in every reader |
| A frame rate | a rational `{"numerator":24000,"denominator":1001}` |
| A frame or an item's size, a mask's vertices, feather and expansion, a motion position | pixels of the frame (or the clip, for a mask) |
| A pixel aspect ratio | a rational `{"numerator":10,"denominator":11}` |
| A sample rate | hertz |
| Clip gain (`Clip.gain`), track and master volume (`volume`, `masterVolume`), send levels, Audio Mixing levels | decibels |
| Track and send pan | −100 (left) … 100 (right), the mixer's pan lane unit |
| Clip speed (`speed`) | a fraction of normal speed, 1 being 100%, negative for reverse |
| A colour of a matte or a colour parameter (`rgba`) | channels as fractions 0 … 1 |
| A caption style's colours (`color`, `backgroundColor`, `outlineColor`, `highlightColor`) | `[r, g, b, a]` in 8-bit channel values 0 … 255, the precision the caption formats carry |
| A mask's opacity | a fraction 0 … 1, 1 being opaque, as `mask.set` takes it and `mask.list` and `inspect` answer it |
| An effect's or a transition's parameter, an automation lane | the unit the parameter's definition declares (`ParamDef`'s `unit`: `%`, `px`, `°`, `dB`, …), the unit commands take and answer, Effect Controls shows, presets keep and the interchange formats map |
| Title and action safe areas | a fraction of the frame, 0 … 0.5, horizontal and vertical (`{"horizontal":0.1,"vertical":0.1}`), as `file.projectSettings.general` takes them |
| A media identity's `size`, a LUT's `size` | bytes |

## 4. Command system (`kition-film-engine`)

```rust
pub struct CommandSpec {
    pub id: &'static str,                 // "sequence.addEdit"
    pub label: &'static str,              // "Add Edit"
    pub menu: &'static [&'static str],    // ["Sequence"]; empty = not in menus
    pub shortcut: Option<&'static str>,   // "Cmd+K" (Cmd = ⌘ on macOS, Ctrl elsewhere)
    pub params: &'static str,             // r#"{"time":ticks?}"#, shown to agents
    pub enabled: fn(&Session) -> Result<(), String>,  // Err carries the reason
    pub run: fn(&mut Session, &Value) -> Result<Value>,
    pub journal: bool,                    // false for read-only queries
}
```

- All commands are in `crates/engine/engine/src/commands.rs` (`cmd!` for actions, `query!` for read-only
  queries such as `file.inspect`, `sequence.inspect`, `effect.list`, `job.list`). An id names
  the object the command acts on, in the singular, then the action: `file.*`, `edit.*`, `clip.*`,
  `sequence.*`, `marker.*`, `timeline.*`, `effect.*`… Where the menus show a command is its
  spec's menu path, not its id (`sequence.new` is File ▸ New ▸ Sequence…).
- `Session::execute(id, params)` finds the spec, checks `enabled`, runs it and appends it to the
  journal. A command that would write the effects of a clip on a locked track (values, keyframes,
  masks, colour, volume, Audio Mixing) is refused there before it runs: `effect_locks.rs` says whose
  effects each command writes.
- **Undo.** Edits go through `Session::edit(label, |project, state| …)` or
  `Session::edit_sequence(label, |seq, ctx, state| …)`. These clone the project, apply the closure,
  and on success push the old `Arc<Project>` with the label onto the undo stack (200 entries).
  On error nothing changes. `edit.undo` and `edit.redo` swap snapshots. Thanks to structural sharing
  a snapshot costs little.
- **Editor state** (`EditorState`: active sequence, playheads, selection, targeting, edit points…)
  is serde, so agents can read it with `state.inspect`.
- **Events** (`ProjectChanged`, `Toast`, `OpenSequence`, `OpenSource`, `RevealInProject`) are
  drained by the editor through `kition-film-kit` (`takeEvents`).
- **Event log** (`Session::log`, `engine::panels`): every failed top-level command (an error; a
  disabled one is a warning), messages and error toasts, auto-save errors, and background jobs
  starting, finishing, failing or being cancelled. Repeats of the newest entry bump its count. The
  Events panel shows it; `event.list {level?, since?}` and `event.clear` reach it headless.
- **UI-only commands** (tools, playback, zoom, panels, workspaces) belong to the editor:
  `web/src/session/invoke.ts` sends each of them to the part of the editor that owns it and every
  other id to the engine session, for menus and shortcuts alike. The editor's menu bar
  (`web/src/menus/catalog.ts`) is built from the parity manifest `web/parity/film-upstream.json`,
  which lists the engine's commands and these UI commands.

## 5. Media, render and playback pipeline

```text
file ──► codecs (MP4/MOV, MKV, audio)        demux + decode, GOP-aware seek
          │   decoder registry: h264, hevc, vp9, av1, apv, prores, dnx, mjpeg, mpeg2
          ▼
        media::MediaSource ──► frame cache (byte-budgeted LRU, shared)
          ▼
        render::render_sequence(project, seq, t, scale)        CPU compositor
          per track bottom→top: map timeline t → media t (speed), fetch frame,
          standard effects → Motion → Opacity/blend, transitions, composite
          in linear-light premultiplied f32
          ▼
        kition-film-kit ──► the editor's monitors and thumbnails; export
```

- **Sources.** `media::MediaSource` yields `video_frame(FrameRequest)` and
  `audio(start, frames, rate)` in media time. Sources are `Send + Sync` and shared by monitors,
  thumbnails, playback and export. The engine's `MediaPool` creates one per project item, lazily,
  through registered openers (`codecs::openers()`: MP4/MOV, MKV/WebM, audio files).
- **Offline media and proxies.** The pool caches each item's source per reference (path, offline
  flag), so relinking and undo take effect at once. Media that can't be opened renders the offline
  slate (`render::offline`) instead of failing. With proxies enabled, an item with a proxy reads
  it through `ProxySource`, which reports the original's size. Export always uses
  `MediaPool::full_res_provider`. See [features/project-files.md](features/project-files.md#media-offline-relinking-proxies-ingest).
- **Seeking.** `codecs::Mp4Source` seeks to the preceding sync sample and decodes forward, caching
  every frame of the GOP. Sequential playback reuses the decoder. Decoders implement
  `codecs::VideoDecoder`. `register_video_decoder` puts a factory in front of the built-in ones, so a
  hardware decoder can take precedence. The GOP cache never holds its lock while decoding.
  Decoders run slices on rayon, so an export worker waiting inside a decode can pick up another
  frame of the same source. A request that finds the shared decoder busy decodes with a private
  decoder.
- **Hardware decoding.** `register_video_decoder` and `codecs::hw` (Settings ▸ Playback ▸
  Hardware decoding, the `decode.hardware` counters of `perf.stats`) let a host put an OS hardware
  decoder in front of ours. This kit registers none, so every picture comes from our own decoders.
- **Hardware encoding.** `kition_film_export::register_encoder`, `register_format_probe` and
  `register_hdr_probe` let a host add encoders in front of the software ones. This kit registers
  none, so H.265, which has no built-in encoder, is not available (`kition_film_export::available`).
- **Compositor.** `render` is the compositor for the monitors, thumbnails and export, and it runs on
  the CPU. `render::plan` (frame plans of layers) is used only by tests, which check it against
  `render_sequence`.
- **CPU compositor shortcuts.** The CPU compositor, which is what export runs, works on
  premultiplied linear `f32` images, 33 MB at 1080p, so what it does not allocate, convert or mix
  is time saved. Three shortcuts, each of which gives the general path's bits (compared bit for
  bit, with every blend mode, in `render/src/region_tests.rs`): the canvas stays unallocated
  until a layer needs it, and an opaque bottom layer (an 8-bit or 16-bit Y'CbCr frame without an
  alpha plane, opacity 100 %, Normal) simply becomes the canvas; a plain media frame with an alpha
  plane (a ProRes 4444 banner) is converted and mixed only inside the rectangle where its alpha is
  not zero (`VideoFrame::alpha_region`, `to_linear_f32_region`, `blend::composite_at`), the rest
  being transparent anyway; and working images are recycled through `kition_media_frame::pool`
  (`take_f32_overwritten` / `recycle_f32`: the buffer comes back with its old contents, so there is
  no zero-fill) by the export pipeline once a frame is converted to 8 bits; a standalone export's
  pipeline frees the idle float images (`pool::trim_f32`) when it goes away, so a finished export
  leaves none behind (parts of a batch, such as render-preview segments, keep them for the next part). A clip
  with effects, opacity masks, frame blending, colour management, or a picture that is not placed
  one to one on the output takes the general path.
- **Late and draft frames.** A frame request made inside
  `kition_media_source::cancel::with_catch_up` tells its sources which frames are already late, and
  the GOP cache then skips non-reference pictures of late frames on the way
  (`VideoDecoder::is_disposable`, H.264 `nal_ref_idc` 0 and HEVC sub-layer non-reference pictures;
  the wanted frame decodes exactly as before). Inside `kition_media_source::cancel::with_draft`, meant
  for reduced-resolution playback, the H.264 decoder skips deblocking of non-reference pictures
  (`VideoDecoder::set_draft`), and the GOP cache serves those draft frames to draft requests only.
  The kit (`bindings/`) uses neither today.
- **Audio clock.** The editor plays sound through a Web Audio `AudioContext` (`web/src/audio.ts`),
  in chunks it asks the engine for (`audio` and `audioRate` in `kit.json`'s extras for the
  sequence mix, `itemAudio` for the Source monitor). Once the context's clock moves, it leads the
  playhead and video follows; without working audio output, playback follows wall time.
  Sequence audio goes through the mixer graph (`render::mixer`, §5.1); clip audio effects run on
  `audio-dsp` via `render::audio_fx`.

### 5.1 Audio mixer

```text
clip: gain → clip effects → Volume / Channel Volume / Panner (clip keyframes, media time)
      → audio transitions → summed per track                           render::audio::track_input
track / submix strip:  input map, mono fold → pre-fader inserts → pre-fader sends → mute
      → fader (volume) → meter → post-fader inserts → post-fader sends → pan / balance → output
Mix:  bus sum → pre-fader inserts → fader → meter → post-fader inserts → out    render::mixer
```

- **Model** (`project::mixer`). Every audio track, submix and the Mix has a `MixerStrip`. Static
  values stay in `Track::volume`, `pan`, `muted` and the send/effect parameters; automation is
  keyframes in sequence ticks: lanes `volume`, `pan`, `mute` (hold), `send.<i>.level` in
  `MixerStrip::lanes`, and insert parameters (`fx.<slot>.<param>`) in the effect's own keyframes.
  Up to 5 inserts (`EffectInstance::post_fader` picks the side) and 5 sends per strip. Submixes feed
  the Mix or a submix after them (no feedback).
- **Graph** (`render::mixer::mix_graph`). Lanes are evaluated per sample; effect parameters update
  on an absolute 64-sample grid, so the output does not depend on how callers cut the timeline into
  requests (export batches and device callbacks give identical samples). Inserts that report
  latency delay their strip; each route into a bus gets a compensation delay and the graph is read
  ahead by its total latency. Graph state (DSP, delay lines) is cached per structure and continued by
  sequential readers; other requests start fresh with a pre-roll (effect tails, ≤ 3 s). Tracks run
  in parallel (rayon), buses in order. Mono tracks pan with the −3 dB constant-power law; stereo
  tracks and sends use balance. Solo keeps soloed and solo-safe strips plus everything feeding them
  or fed by them. 24 tracks × (EQ + Dynamics + Studio Reverb) + a compressed submix renders at
  ~6× realtime on one core (release).
- **Automation modes**. Off ignores lanes; Read plays them; Latch records from
  the first touch and holds the last value until playback stops; Touch records while held and ramps
  back to the existing automation over the **automatch time** (Preferences ▸ Audio, 1 s); Write
  records every control from playback start (then switches to Touch unless "Switch to Touch after
  Write" is off).
- **Recording** (`engine::mixer`). Playback start runs `mixer.recordStart`, stop runs
  `mixer.recordStop`. Fader and knob drags send `mixer.touch` (value, playhead) while held and
  `mixer.release` when let go. Held values go to `render::mixer::LiveMix`, which the playing mix
  reads, so moves are heard at once. At stop each gesture stream is thinned (linear keyframe
  thinning, optional minimum time interval) and written over its time range as one undo step,
  with boundary keyframes that keep the automation outside the range unchanged.
- **Live state.** `PreviewStore::live` (`LiveMix`) also carries per-strip meter peaks posted by the
  mix (one per channel; Track Mixer and Audio Meters read them), the voice-over input level (Meter
  Input(s) Only) and the newest project snapshot, which the audio callback uses, so edits made
  during playback are heard.
- **Audio Clip Mixer automation.** Each audio track has a Clip Mixer mode (`clipMixer.setMode`,
  session state `EditorState::clip_mixer_modes`, Read by default). During a pass the Clip Mixer's
  fader and pan knob are gestures on the track's `clip.volume` / `clip.pan` lanes
  (`clipMixer.touch` / `clipMixer.release`): the clip under the playhead plays the held value at
  once (`render::audio::track_input_live`), and Latch / Touch / Write follow the track rules. At
  `mixer.recordStop` each stream is thinned and written as **clip keyframes** (Volume `level`,
  Panner `balance`, in media time) into every clip it covers, with boundary keyframes that keep the
  clip's values outside the range; one undo step for the whole pass.

### 5.1.1 Multichannel and 5.1

```text
5.1 track (6 ch: L R C LFE Ls Rs) ─┐                         ┌─► 5.1 Mix ─► 6-ch export / 5.1 device
stereo / mono track ──5.1 panner───┼─► 5.1 submix / 5.1 Mix ─┤
5.1 strip ──BS.775 downmix─────────┴─► stereo bus            └─► stereo device: 5.1 Mixdown Type fold
```

- **Model.** `Track::channels` (Standard = Stereo, Mono, 5.1, Adaptive) and
  `SequenceSettings::audio_master` (the Mix: Stereo, Mono, 5.1, Adaptive) are the model;
  `sequence.new {mix, trackType}` and `sequence.settings {mix}` set them, `mixer.setStrip
  {channels}` / `mixer.addSubmix {channels}` per strip. The 5.1 panner is four lanes in
  `MixerStrip::lanes` (`pan51.x`, `pan51.y` −100…100, `pan51.center` 0…100 %, `pan51.lfe` dB): a
  lane without keyframes stores the static value, so the panner needs no project fields of its own
  and the puck is automatable like any lane.
- **Maths** (`audio_dsp::channels`). 5.1 order is L, R, C, LFE, Ls, Rs everywhere inside Kition Film.
  Downmix is ITU-R BS.775 (`Lo = L + k·C + k·Ls`, `Ro = R + k·C + k·Rs`, mono
  `M = k·L + k·R + C + ½·Ls + ½·Rs`, `k = 1/√2`, LFE omitted); upmix puts mono on C and stereo on
  L/R. The panner splits a point source front/rear and left/right with the sine/cosine
  constant-power law and gives the centre speaker `center·(1 − |x|)` of the front power (Σg² = 1).
  Stereo sources sit at the puck ± 1 in x; 5.1 sources keep their layout moved by the puck's offset
  from front-centre (the default puck is the identity). LFE gets the source LFE (5.1) or the mean of
  the source channels (mono/stereo, default −∞) times the LFE level.
- **Graph.** Buses are 2 or 6 channels wide (`render::mixer::width_of`); inserts are built for the
  strip's width; routes convert between widths (5.1 panner into 5.1 buses, BS.775 into stereo
  buses); meters have one value per channel. `mix_graph` returns the Mix's width;
  `audio::mix_sequence` always returns stereo, `mix_sequence_layout` any layout and mixdown. Clips
  on 5.1 tracks play the source's first six channels (or the six picked with Modify ▸ Audio
  Channels), mono/stereo sources upmixed; clip effects run on all six channels.
- **Playback.** The editor plays the Mix as stereo (`audio` in `kit.json`'s extras, from
  `PreviewStore::mix`): a 5.1 Mix is folded with the BS.775 downmix. `PreviewStore::mix_layout`
  can also fold with Preferences ▸ Audio ▸ 5.1 Mixdown Type (Front Only, Front + Rear Surround =
  BS.775, Front + LFE, Front + Rear Surround + LFE) or play six channels; the kit does not use it.
- **Export.** Audio Channels Mono / Stereo / 5.1: WAV writes `WAVE_FORMAT_EXTENSIBLE` with channel
  mask `0x3F`; QuickTime PCM (ProRes, DNxHR, MJPEG) adds a `chan` atom
  (`kAudioChannelLayoutTag_MPEG_5_1_A`); AAC uses channel configuration 6 (our encoder already
  supported 1–8 channels; the exporter reorders to AAC's C, L, R, Ls, Rs, LFE). A stereo export of a
  5.1 Mix is the BS.775 downmix.

### 5.1.2 Voice-over recording

**Voice-over recording** (`engine::voiceover`, `audio.voiceover.*`). The record point R is the playhead, or the In point when In/Out are set (punch-in; punch-out at Out). Playback starts the pre-roll before it (C = max(0, R − pre-roll)) and the input is captured from C. When the UI's audio clock really starts, `audio.voiceover.sync` restarts the capture there. `audio.voiceover.stop` keeps the audio from R to min(stop, Out), writes a mono 32-bit float WAV `<Name> <n>.wav` (Scratch Disks ▸ Captured, else next to the project, else the data or temporary directory), imports it and overwrites it onto the record track at R as one undo step. The record track is the given one, else the record-armed one, else the first targeted one. Input goes through the `AudioInput` trait, which a host implements and installs; none does yet, and without an input `audio.voiceover.start` is refused. The tests install `SyntheticInput`, which produces exactly the samples the timeline asks for so recordings land sample-accurately. Voice-Over Record Settings (Source, Input channel, Name, Countdown Sound Cues, Pre-/Post-roll) are preferences (`voiceOver`). The editor does not draw the track header's microphone, its settings dialog or the countdown overlay yet. Countdown beeps (1 kHz, 100 ms, each whole second of pre-roll and at R) are mixed into playback, and playback stops at Out + post-roll.

### 5.1.3 Remix

```text
clip media (source In … +duration) ─► audio_dsp::remix::analyze: spectral-flux onsets → tempo (autocorrelation, 50–200 BPM)
  → DP beat tracker → per-beat chroma + mel cepstra → beat self-similarity
  ─► plan(target, Segments, Variations): intro … joints at beat boundaries … outro, length within one beat
  ─► hidden clip effect `remix` (target, sliders, original duration, plan in ticks) ─► render::remix::read (20 ms equal-power crossfades)
```

Clip ▸ Remix ▸ Enable Remix / Remix Properties… / Revert Remix (`clip.remix.*`; agents can use `clip.remix {duration|seconds…}`) and the Remix tool in the Rate Stretch group (drag a music clip's Out edge) retime a music clip to a target duration. The analysis finds the beat and compares every pair of beats by harmony (chroma) and timbre (cepstra). Each joint leaves the music at one beat boundary and continues at the beat boundary whose four beats on either side sound most alike. The intro and outro are kept, and the result lands within one beat of the target. Segments (0–100) sets the number of joints (1–3, more for long extensions). Variations (0–100) sets how far a joint may move from its evenly spaced position (±1–8 beats). The state is a hidden effect instance with no definition, so panels, the effect chain and Paste Attributes ignore it. The plan is stored in ticks, so playback and export read it without re-analysing. A remix never moves other clips: one that would overlap the next clip is refused, and Revert restores the original duration. Results are deterministic and the analysis is cached per media range.

### 5.2 Audio Mixing

```text
clip.audio_mixing (type + settings)  ──apply()──►  clip effects marked `audio_mixing`, clip gain, Volume, Panner
audioMixing.autoMatch   BS.1770 integrated loudness of render::audio::clip_signal (mono clips as one channel) → match gain (clip gain)
audioMixing.generateDucking   trigger clips' summed level (10 ms hops) → activity regions → Volume keyframes
```

- **Model** (`project::audio_mixing`). A clip's `audio_mixing: Option<AudioMixing>` holds its audio type
  (Dialogue / Music / SFX / Ambience) and per-type sections: Loudness (match gain, measured and target
  LUFS), Repair (Reduce Noise, Reduce Rumble, DeHum 50/60 Hz, DeEss, Reduce Reverb), Clarity
  (Dynamics, EQ preset + amount, Enhance Speech), Creative (Reverb preset + amount, Stereo Width for
  Ambience), Ducking (against types, sensitivity, reduce by, fades), Pan, Clip Volume and Mute.
- **Effects under the hood.** `audio_mixing::apply(item, old, t)` turns the settings into ordinary clip
  effects (Highpass, DeNoise, DeHummer, DeEsser, DeReverb, Dynamics Processing, Parametric Equalizer,
  Enhance Speech, Stereo Width, Studio Reverb) flagged `EffectInstance::audio_mixing`, in that order, ahead
  of the user's own effects. Only parameters whose derived value changed are written (at the playhead),
  so keyframes added in Effect Controls survive. A section switch bypasses its effects, a slot switch
  removes its effect, clearing the type removes them all. Auto-match gain, Clip Volume (an offset on
  the Volume level or on all its keyframes) and Pan are applied as deltas, so clearing restores the
  clip. Because these are normal effects, playback, the mixer and export need nothing special.
- **Loudness.** The clip signal (clip gain + effects, before Volume) is measured with the BS.1770
  meter; the gain is linear after the effects, so one measurement hits the target exactly. Targets are
  preferences, in LUFS (`audio.dialogueTarget` −23, `musicTarget` −25, `sfxTarget` −21,
  `ambienceTarget` −30).
- **Ducking.** Sensitivity 0…10 maps to a threshold −20 − 4·s dBFS on the summed trigger signal (50 ms
  window); regions shorter than 100 ms are dropped and pauses under 250 ms bridged; each region gets a
  fade-down before it and a fade-up after it (`audio_dsp::ducking::duck_keyframes`), written as Volume
  level keyframes that replace earlier ones. A clip with no region keeps its keyframes: nothing is
  written to it, and the answer gives it as `skipped`.
- **Presets** (our own names and values) per type; user presets are saved in preferences
  (`audioMixing.userPresets`). Music remixing to a duration is Clip ▸ Remix (§5.1.3).
- **Enhance Speech** is a DSP chain (high-pass, de-mud, presence and air EQ, expander, compressor), not a
  model: no speech-enhancement model with an open license that we could ship and verify is bundled.
  DeepFilterNet (MIT/Apache-2.0, Rust inference via tract) is the candidate for a future optional
  integration behind a trait.

### 5.3 Masks

Every video effect and the intrinsic Opacity carry `EffectInstance::masks` (`project::mask`).
A mask is a closed cubic Bézier `MaskPath` in clip pixels (ellipse = four smooth vertices with
circular tangents, 4-point polygon = corner vertices, the pen draws arbitrary vertices), stored as a
`ParamValue::Path` so the ordinary keyframe engine animates it (vertex-wise interpolation; paths
with different vertex counts hold). Feather, Opacity and Expansion are ordinary float parameters.

- **Coverage** (`render::mask`): the path is flattened (≤ 0.05 working px chord error); the
  signed distance to the polygon (nonzero winding) plus Expansion goes through a falloff of width
  max(Feather, 1) centred on the edge (linear = exact box-filtered antialiasing at Feather 0,
  blending into smoothstep as Feather grows). Masks combine top to bottom with Add / Subtract /
  Intersect / Lighten / Darken / Difference; Inverted and Opacity apply per mask.
- **Semantics.** A masked effect is `lerp(original, effected, coverage)` per premultiplied channel
  (the effect only applies inside); Opacity masks scale the clip's layer before Motion, so they
  follow the clip's transform. Adjustment-layer masks are in sequence pixels.
- **Editing.** `mask.*` commands (add / remove / set / moveVertex / translate / addVertex /
  removeVertex / toggleVertexSmooth / select / list); keyframe commands take `"mask": n`. The
  Program monitor overlay drags vertices, Bézier handles, the whole mask and the feather /
  expansion handles; drags merge into one undo step.
- **Tracking** (`render::track`, `mask.track`): Shi–Tomasi features inside the mask, pyramidal
  Lucas–Kanade (4 levels, 15×15 window) with a forward–backward check, then RANSAC + least squares
  for Position / Position & Rotation / Position, Scale & Rotation (2D Procrustes). Each frame's
  transform moves the path, written as Mask Path keyframes while the background job runs (one undo
  step per run; `job.cancel` stops and keeps what was tracked). Frames are tracked at ≤ 960 px
  wide. On synthetic footage with known similarity motion the path stays within 0.3 px over 20 frames.

### 5.4 Colour management

```text
frame (Y'CbCr/RGB + metadata) ─► source colour space: Interpret Footage override, else VUI/colr/MKV Colour
  ─► decode table (sRGB/BT.709, PQ, HLG scene light, camera log) ─► HLG OOTF ─► 3×3 to working gamut
  ─► BT.2390 tone map (HDR/log into an SDR sequence, Auto Tone Map Media) ─► gamut compression
  ─► effects + compositing in working linear (1.0 = reference white = SDR white = 203 cd/m²)
  ─► monitors: working → SDR BT.709 (tone map from HDR, gamut map from BT.2020)
  ─► HDR export: working → PQ/HLG BT.2020 R'G'B' → Y'CbCr (BT.2020 NCL) + VUI/colr/mdcv/clli/SEI
```

- **Model.** `SequenceSettings::color` (`ColorPipeline`: working space Rec. 709 / Rec. 2100 PQ /
  Rec. 2100 HLG, wide gamut, auto tone map) and `Interpretation::color_space` (per media item;
  `None` = from metadata). Commands: `sequence.colorSettings`, `clip.interpretFootage`,
  `color.spaces`, `media.colorInfo`.
- **Maths** in `kition-media-color` (`transform`, `log`, `spaces`; formulas and sources in
  [SDK colour science](https://github.com/KitionAI/kition-sdk/blob/main/crates/media/color/README.md)); the renderer side is `render::colorman`.
- **Fast path.** A Rec. 709 sequence without wide gamut and media whose metadata says Rec. 709 /
  sRGB decodes exactly as before; log, HDR or wide-gamut media, and every layer of an
  HDR/wide-gamut sequence, go through the conversions above.
- **Outputs.** `RenderOptions::working_output` returns working-space pixels (HDR exports,
  scopes); otherwise the top-level render is converted for an SDR monitor. The other colour
  effects work on display-encoded values clamped to 0..1 (they clip HDR highlights above
  reference white).
- **HDR grading (the Color effect).** `FxCtx::working` carries the sequence's working space. In a PQ or HLG
  sequence the Color effect grades the working space's own signal normalised to **HDR White** (cd/m²,
  Basic Correction; the curves, wheels, looks and HSL Secondary use the Curves section's **HDR
  Range**): `kition_media_color::GradeSpace` (PQ: `PQ⁻¹(nits/10000) / PQ⁻¹(white/10000)`; HLG: the
  BT.2100 inverse OOTF of a display with that peak, then the OETF). So the sliders and curves span
  0 … HDR White like black … white in SDR, exposure is stops of light, and highlights above HDR
  White pass through (contrast leaves them alone; **HDR Specular** scales them). Rec. 709
  sequences grade exactly as before. HSL Secondary ▸ Refine: **Denoise** (median of the key,
  radius 1–3 px) and **Blur** (Gaussian of the key, σ ≤ 20 px), both scaled with the playback
  resolution.
- **HDR metadata.** `VideoStreamInfo::hdr` (`HdrMetadata`: ST 2086 mastering luminance, MaxCLL,
  MaxFALL) is read from `mdcv` / `clli` (MP4 / MOV) and Matroska `MasteringMetadata` / `MaxCLL` /
  `MaxFALL`. PQ media tone mapped into an SDR working space uses it as the BT.2390 source peak
  (MaxCLL, else the mastering peak; 1000 cd/m² without metadata), so a 4000-nit master keeps its
  highlight detail instead of clipping at 1000. `media.colorInfo` reports it (`hdrMetadata`,
  `toneMapPeakNits`). The field is optional and serde-defaulted (no schema change).
- **HDR export.** H.264 and ProRes exports of a PQ/HLG sequence encode BT.2020 PQ/HLG (ProRes
  10-bit; our H.264 encoder is 8-bit, so H.264 HDR is 8-bit) and signal it in the VUI / ProRes
  frame header, `colr`, and for PQ `mdcv` (BT.2020 / D65, 1000 / 0.0001 cd/m²) and `clli`
  (MaxCLL/MaxFALL 0 = unknown, they are not measured) plus the matching H.264 SEI. `sdr: true`
  exports the tone-mapped SDR picture instead; render previews always do.
- **Monitors / display colour management.** The monitors show SDR pictures: HDR sequences are
  shown tone mapped, and HDR values above SDR white never reach the display. The scopes of an HDR
  sequence show the working-space values (waveform in cd/m² on a PQ scale, BT.2020 vectorscope).
- **LUTs.** The Color effect's Input LUT and Creative Look reference `lib:<id>` (the project's LUT library,
  `Project::luts`, the `.cube`/`.3dl` text) or `builtin:<id>` (code-generated camera
  conversions and looks). In the KDM state a LUT's text is an asset the host keeps (`Lut.asset`,
  an asset reference `{"asset":"kition-asset:<sha256>","mime":"text/plain","size":n}`, `KitModel`
  M30): a change carries the reference, never the
  bytes, and the blob bundles (`blobs`, `addBlobs`) are empty. The engine answers `assets`,
  `assetBytes`, `wantedAssets` and `addAsset`; the editor keeps each asset in the host's store and
  hands the engine the text it lacks (`web/src/assets.ts`; until then the LUT reads as empty text
  and its reference is kept), and refuses importing a LUT where the host keeps no assets. The
  `.kfilm` holds no bytes; a package (`kdm_model::file::save_package`) carries the text as
  `assets/<sha256>` for a process without the host's store, such as the headless kit opening a
  fixture.
- **Media files are links.** A clip's media and proxy files stay workspace files, referenced by the
  path relative to the project (`../clips/a.mov`) with their size and fingerprint. The engine's
  extra `linksOf` answers them (KitLinks LK1: `{ id: "item:<id>", kind: "media", target: { path } }`,
  reading no file), and the editor reports them to a host that lists `links` (`links/changed`, LK4,
  `createLinkReporter`), so Kition packs them with a copy sent to someone else.

### 5.4 Multi-camera and synchronisation

```text
clips ──sync (in | out | timecode[±hours] | marker | audio)──► anchors (media time ↔ common instant)
  ├─ clip.synchronize        lines selected timeline clips (link groups together) up with the reference;
  │                          one that would cover it on its own track is refused
  ├─ clip.mergeClips         video + ≤16 audio clips → a merged-clip sequence
  └─ clip.addMulticam     cameras → a multi-camera source sequence (one video track per angle)
multi-camera clip = nested source + TrackItem::multicam {enabled, angle}
  render: only the angle's video track · audio: camera 1 | all | the angle (Switch Audio)
```

- **Model** (`project::multicam`). `Sequence::multicam` (`MulticamSource`: cameras with their video
  track, audio tracks, name, shown flag and source item; audio mode) marks a multi-camera source;
  `Sequence::merged` a merged clip. `TrackItem::multicam` (`MulticamSel`) makes a nested clip a
  multi-camera clip; any nest can be one (its video tracks are then the angles,
  `Sequence::cameras()`). Editing a multi-camera source into a sequence gives an enabled clip on the
  first angle (`Project::make_track_item`).
- **Sync** (`engine::sync`). Each method reduces a clip to an *anchor* (the media time that lines up
  with the common instant). Audio uses `audio_dsp::sync::find_offset`: DC removal, windowed-sinc
  decimation to ≤ 8 kHz, GCC-PHAT-β (β = 0.75) via one packed complex FFT for the coarse lag, then
  the same at the full rate on the loudest common window (≤ 2.7 s) and parabolic interpolation.
  Recordings with different gains, microphones (filtered), 0 dB SNR noise or a strong echo are
  aligned to the sample; two 10-minute recordings take ~2.4 s (release). Clips are placed on frame
  boundaries with the sub-frame remainder taken from their source In, so video stays on frames
  while audio keeps sample accuracy.
- **Render.** `render::item_layer` renders a multi-camera clip's angle track only
  (`render_seq_tracks`); `render::audio` mixes the nested source with only the audible tracks
  (`Sequence::with_angle_audio`). Nested audio plays, also when the nest has no media source, and
  is limited to the clip's range. `render::multicam::render_grid_page` renders
  one page of the shown angles at the cell scale in parallel (rayon) and tiles them. Only the
  page's angles are decoded.
- **Multi-Camera view settings** (`EditorState::multicam_view`, Program ▸ wrench menu): grid
  layout (automatic = smallest square up to 4×4, or fixed 2×2 / 3×3 / 4×4) with pages when the
  angles don't fit (`render::multicam::page_layout`; `multicam.gridLayout`, `multicam.page`,
  page arrows; keys 1–9 pick cameras on the shown page, `multicam.cut {camera}` stays absolute);
  Multi-Camera Selection Top Down (stacked multi-camera clips: topmost instead of lowest);
  Show Multi-Camera Preview Monitor (off: the grid fills the monitor); Auto-Adjust Multi-Camera
  Playback Quality (`grid_cell_scale`: ½ / ¼ of the cell scale while playing); Transmit
  Multi-Camera View (stored; there is no transmit device yet). `multicam.grid` returns the page.
  Edit Cameras… shows a thumbnail per angle.
- **Editing** (`edit::multicam`, `engine::multicam`). `multicam.switchAngle` (click an angle,
  Ctrl/⌘-click for video only), `multicam.selectCamera1…9` (keys 1–9) and `cutToCamera1…9`
  (Ctrl+1–9), Enable/Flatten, Edit Cameras, Audio Follows Video (`EditorState`). Live switching:
  playback in the Multi-Camera view runs `multicam.recordStart`; each key/click is a
  `multicam.cut` that is applied at once (the program shows it) by re-applying the whole pass to
  the project from before the pass (`edit_merged`), so a pass is one undo step; Stop runs
  `multicam.recordStop`, which ends the last angle at the stop point. Through edits inside the
  recorded range are healed, so pressing the angle already showing adds no edit. Flatten replaces
  a clip by the clip(s) its angle shows (outer effects carried over; linked pairs stay linked).

### Fonts

A title, a caption and what an effect burns in get their faces from two sources: a font the host lends (engine
contract E9b: `font_families`, `command_fonts`, `add_fonts`) and the kit's own. A lent font comes before one of the
same name the kit has, and draws only the text that names it: a frame does not depend on the projects opened before it.
Neither the page's engine nor `kition-film` reads the computer's font folders.

The kit has nine font files of kition-resources: five Inter, JetBrains Mono, Noto Serif, Droid Sans Fallback and
NanumGothic. The page's engine and `kition-film` hold none of them: they are files `resources.lock.json` lists, read
when a project needs them (E9c), so both draw a project alike.

- `text::shipped` describes each file (names, style, weight, characters), written by kition-sdk's `catalogue` example and
  held to the files by its tests. From that a face is there before its file is: `resolve` and `fallback_for` find it as
  they would the font itself, and ask for nothing. It keeps its id when the file comes.
- What needs the file (shaping, metrics, an outline) notes it as wanted; `package_resources()` of the kit answers what was
  noted. When fonts came, `fonts::revision` moves: layouts, title pictures, slates and the Program picture drawn before
  are made again.
- Before the first frame, and once after each change, the project is looked through (`font_needs::want_fonts`): every
  title and its styles, the captions, the effects that burn text in, and the slates of the media known to be offline. So
  a frame is not drawn twice, and playing or exporting a sequence finds its fonts here and asks for none.
- A command that makes a title, the names an export burns over its picture, a preset's thumbnail and a contact sheet's
  labels say so before they run (`command_fonts`): a step after them can align the title, and where it goes is measured
  with the fonts themselves.
- Until a file came, a text takes its room and draws nothing: no box flashes up. A file that cannot be read leaves its
  text to the next font that would do.

## 6. Export jobs (`kition-film-export`)

```text
file.export {format, path?, sequence?, preset?, codec?, settings?, timeSpan?, …}
  → engine::export_tools: preset ⊕ settings JSON ⊕ flat overrides → ExportSettings; time span resolved
  → a Job {id, label, progress, result} on a background thread (export.queue.* runs them in order)
  → export: per output frame render (output rate) → fit into the output frame → overlays → limiter
            → encode in order → mux; audio mixed at the output rate, folded to mono/stereo,
            loudness-normalized (measuring pass + gain + true-peak limiter) per batch
  → job.list shows progress; job.cancel sets the shared cancel flag
```

`file.export`'s `format` is the file type (`mp4`, `mov`, `mxf`, `png`, `tif`, `bmp`, `gif`, `wav`,
`aif`); `codec` picks the encoder inside a movie container (`mp4`: `h264` or `hevc`; `mov`: `prores`,
`dnxhr`, `apv`, `mjpeg`, `h264` or `hevc`; `mxf`: `dnxhr`, `prores` or `h264`, and `opAtom` for
OP-Atom). The encoders, as `ExportSettings.format` (presets, `export.queue.*`) names them:

| Format | Encoder | Container |
|---|---|---|
| `h264` | `kition-media-h264enc` (profile, level, CBR / VBR 1-pass / VBR 2-pass, keyframe distance) + `kition-media-aac` | MP4 or QuickTime (`isobmff`, the Multiplexer setting) |
| `prores` | `kition-media-prores` (Proxy / LT / 422 / HQ) | MOV |
| `dnxhr` | `kition-media-dnx` (LB / SQ / HQ / HQX) | MOV (`AVdh`) |
| `mjpeg` | built in | MOV |
| `mxf-op1a` | DNxHR (default), ProRes or H.264 (Annex B, long GOP), `mxfVideoCodec`; PCM 16/24-bit | MXF OP1a (`kition-media-mxf` writer: frame-wrapped, index with temporal offsets, start timecode) |
| `mxf-opatom` | as `mxf-op1a` | Avid-style MXF OP-Atom: clip-wrapped picture at `path`, one mono PCM file per channel (`<stem>_A1.mxf` …, `Report::extra_files`) |
| `png`, `tiff`, `bmp` | `image` | numbered stills `<name>000.<ext>`, `<name>001.<ext>` … |
| `gif`, `wav`, `aiff` | built in / `image` | GIF / RIFF WAVE (`WAVE_FORMAT_EXTENSIBLE` for 5.1) / AIFF (16- or 24-bit PCM) |

- **Reproducible.** The same project and settings give the same file on every machine. Frames render
  in batches of one per core, but the muxer gets them in fixed groups of 16 output frames
  (`INTERLEAVE` in `crates/formats/export/src/job.rs`), each followed by its audio, and H.264 uses one slice
  per four macroblock rows instead of one per core. MXF files are the exception: their UMIDs and
  modification date come from the clock, as SMPTE ST 330 / ST 377 expect.
- **Settings.** `ExportSettings` (serde, camelCase; a command's partial `settings` is merged over the preset's whole
  settings, and a stored preset holds every member) holds Video (frame size or
  Match Source, frame rate, Scale to Fit / Fill / Stretch, pixel aspect, field order — progressive
  only, profile / level, bitrate encoding, target / maximum / adaptive bitrate, keyframe distance,
  maximum render quality), Audio (codec, sample rate, channels, AAC bitrate, PCM sample size),
  Multiplexer (audio channels: mono, stereo or 5.1, §5.1.1), Captions (burn-in or SRT / WebVTT sidecar), Effects (image / name / timecode
  overlays, video limiter, loudness normalization), Metadata (`udta` `©nam`, `©ART`, `©cpy`, `©des`,
  `©cmt`). `settings.summary()` / `estimate_bytes()` feed Export mode's Summary.
- **Presets.** `export::presets::builtin_presets()` are our own definitions (Match Source adaptive
  H.264 at 0.2 / 0.1 / 0.05 bits per pixel, 1080p / 2160p delivery, vertical 1080×1920, ProRes,
  DNxHR, MXF OP1a (DNxHR HQ / ProRes 422 HQ / H.264) and OP-Atom (DNxHR, Avid), image sequences, GIF, WAV / AIFF). User presets and favourites persist in
  `<data dir>/export-presets.json` (`export.presets.*`).
- **Queue.** `export.queue.add` snapshots the project and the resolved settings (several sequences
  or ranges add several items); `export.queue.start` encodes ready items one after another as
  ordinary jobs, advanced by `Session::poll_persistence` / `pump_jobs` (or synchronously with
  `wait`). Cancel, retry, reorder, remove and clear work per item. The queue is session state, not
  part of the project file.

Video encoders implement `export::VideoEncoder`. Codec crates plug in with `register_encoder` and
`register_audio_encoder`.

Timelines can be exchanged as EDL, FCP7 XML, FCPXML, OTIO, AAF or OMF. `file.import` detects these
formats and merges the result into the project as one undoable step (AAF / OMF embedded audio is
written next to the document first), and `file.export` writes them: its `format` is `edl`, `xml`,
`fcpxml`, `otio`, `aaf` or `omf` here, beside the media formats (`mp4`, `mov`, `mxf`, `png`, `tif`,
`bmp`, `gif`, `wav`, `aif`) and `ale` (a log of media). `format` is required; any other value, and
a parameter that belongs to another format, is a parameter error and nothing is written; each
parameter's description names its formats (`Formats: mp4, mov, mxf.`, KitCommon 1.0 CM-F3). In the
web kit (`bindings/wasm`) the files come back as outputs (engine contract E16): a call without `path`
is named after the document, and numbered images carry a suffix such as `-000.png`. A media export
answers its `job`, which `exportStep(job, ms)` advances and `exportCancel(job)` stops. The last step
returns the files under `result.outputs`. The editor takes each file with `takeOutput` and the host
writes it. The native document's `execute` writes a supplied export or copy path before returning.
The frame takes the project bytes from Save a Copy and writes them at the host destination. For AAF and
OMF the engine (`engine::aaf_omf`) first prepares the audio the document references: it lists the
used ranges (`interchange::essence::audio_needs`), decodes or renders them (clip effects through the
export audio pipeline), embeds them or writes WAV / AIFF files, and optionally renders a video
mixdown. A nested sequence is exported as a composition of its own in
AAF (the media of the clips inside it is prepared with the rest), its sound mixed into the document
in OMF, a nested sequence in FCP7 XML, FCPXML and OTIO, and one `AX` event in an EDL (table in the
[interchange README](../crates/formats/interchange/README.md)).

## 7. Automation surfaces

Both run the engine's commands by the same ids.

| Surface | Where | Scope |
|---|---|---|
| Editor | `web/`: menus, shortcuts, panels | engine commands through `kition-film-kit`; the editor's own commands (tools, playback, monitor view, workspaces) through `web/src/session/invoke.ts` |
| Agent | `kition-film` (`bindings/headless`), on kition-sdk's `kition-headless` | the engine's commands and the object model, offered to Kition's agent as the kit's `film_*` tools ([agent/guide.md](../agent/guide.md)) |

- **Control ids.** The editor declares its controls to the host with stable ids
  (`web/src/filmUi.ts`, for example `control:source.drag.video`).
- **UI state** that is not project data (tool, workspace, zoom, scroll, monitor settings) belongs
  to the editor (for example `web/src/monitors/monitorView.ts`), not to the engine.
- **View state** (Kit UI protocol 7n): the person's view of the project, `{ v: 1, page, view }`,
  is kept by the host, never in the `.kfilm` (`web/src/session/viewState.ts`,
  `bindings/wasm/src/view_state.rs`). `page` is the sequence shown (`sequence:<id>`); `view` holds
  the open sequence tabs, the nest toggle and each sequence's zoom, scroll and track heights. It
  is written at once when another sequence is shown, a second after the view rests, when the page
  goes away and after each save, and put back (`restoreView`, no edit) when the project opens.
- **Panels with engine data**: Scopes (`scope.read` returns the same
  scopes as numbers), Metadata (`metadata.get` / `metadata.set`, one undo step per edit, stored in
  `ProjectItem::metadata`), Events (`event.list` / `event.clear`), Progress (`job.list` /
  `job.cancel`).
- **Project panel and Media Browser**. View settings (List / Icon / Freeform, thumbnail
  and font size, Preview Area, Hover Scrub), the List view's columns, widths and sort, and ten view
  presets are preferences (`Preferences::project_panel`; `project.view.*`, `project.columns.*`,
  `project.sort`, `project.viewPreset.*`). Freeform positions, Clip Size, stacks and saved
  arrangements are item metadata (`Freeform Position`, `Freeform Stack`,
  `Freeform Arrangement: <name>`; `project.freeform.*`), so they are undoable and saved with the
  project without a schema change. The Media Browser lists directories through
  `Services::list_entries` / `volumes` / `home_dir` (native: `std::fs`; web: the virtual file
  table; tests: a fake filesystem): `engine::media_browser` keeps navigation history and the
  selection in `Session::browser`, Favorites / recent directories / file types / columns in
  `Preferences::media_browser` (`mediaBrowser.*`). The search text, the open bins, the bin tabs,
  the inline rename and the hover-scrubbed card are the editor's state
  (`web/src/panels/projectModel.ts`).

Agent guide: [agent/guide.md](../agent/guide.md).

### 7.0 Comments

People discuss a project in comment threads (KitCommon CM-C): the shared `CommentThread` and
`Comment` objects of the KDM, beside the project's content, never markers (a marker's comment is
part of the edit). A thread is on clips (`{ ids: [clip, ...], page: sequence, point?: { x: seconds
into the clip } }`, one or more clips of one sequence, following them) or at a time of a sequence
(`{ page: sequence, point: { x: seconds } }`), stored by the KDM state's object ids; a caller may name
them by the engine's (`clip:<id>`, `sequence:<id>`). A thread on clips shows at the earliest start of
those still there (`comment.list` `clips`, `clip`, `time`) and loses its place (`orphaned`) only when
all of them are gone; a moment stays at its time whatever happens to the clips around it. The
binding runs `comment.list`, `comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`,
`comment.move` and `comment.delete` beside the engine's command table
(`crates/engine/engine/src/comments.rs`, `bindings/wasm/src/comments.rs`): each write is one
transaction of its caller and one undo step that takes back only the thread; a comment is written as
its caller and only its author edits its text. Deleting and moving follow the one permission rule by
the person's role (KitCommon CM-C12; the editor sets it, `setCommentRole`): one who may edit deletes
and moves any comment or thread, one who may only comment only their own comments and a thread
whose every comment is theirs, one who may only view changes nothing (`read-only`). `comment.add`,
`comment.reply` and `comment.edit` keep the people the text mentions (`mentions`,
`kdm.CommentMentions`, CM-C13), checked against the body; `comment.list` gives them back. A new thread takes no lease; a thread's commands hold
`thread:<id>` with the comment permission (`kit.json` `collaboration`); they are the
`commentCommands` a person who may only comment runs on a read-only project (`web/src/engine.ts`).

The editor shows the frame's comments button and panel. New Comment is in the panel, on the frame's
Cmd/Ctrl+Alt+M (Clear Selected Marker is Alt+M), and last in the clip's, the ruler's and
empty track space's menus and the Program monitor's picture menu; a person who may only comment gets
those menus with New Comment alone. It starts a thread on every selected clip (a linked audio clip
selected with its video goes with the video), else at the playhead, or at the time the ruler's or the tracks' menu was opened on (`web/src/comments.ts` `anchorFor`);
the clip or the moment is marked (dashed) while the comment is written. The open sequence's threads
show as pins on the Timeline's ruler, on their clips, and on the Program monitor while the playhead
is inside their clips or within half a second of their moment; a resolved thread's pins only while
it is selected in the panel. Pressing a pin shows the thread beside it, above the Timeline or beside
the Program monitor, selects it in the panel and goes to its place; selecting a thread in the panel
goes to its place (`web/src/CommentMark.tsx`, `timeline/Ruler.tsx`, `timeline/ClipView.tsx`,
`monitors/ProgramComments.tsx`). `web/tests/comments-by-hand.mjs` walks it with the mouse and the
keyboard. Threads are kept in the `.kfilm` with the content.

### 7.1 Co-editing

Several people edit one project at once when the host offers live editing (Kit UI protocol
`live-editing`, leases and presence). The engine takes the host's ordered batches through the SDK's
live ports (`kdm_state/liveStart`, `liveExport`, `liveReceive`, `liveAccept`, `touchedObjects`), and
the editor announces `live-editing` when its engine has them. Joining from the saved checkpoint
changes nothing: a start or acknowledgement that damages nothing leaves the project alone
(`kdm_bridge.rs`). Each person's Undo takes back only their own changes; what a host writes (origin
`system`) is no undo step.

Text merges: a title's text (the `text` field of its `Param` object), a caption's text and a
marker's comment are KDM text, and an edit writes only the characters that differ, so two people
typing in one of them both keep their characters. Typing takes no lease. The Program monitor's
field puts another person's typing that arrives while it composes onto its own change
(`web/src/collab/textField.ts`).

Everything else is leased before its first write, by durable id, as One's JSON scopes. The engine
names a command's scopes (`leaseScopes`: it runs the command on a scratch copy, so linked partners,
displaced clips and selection-based targets are the real command's) and what contains what
(`leaseParents`); the editor takes them all through `withObjectLease` and holds a drag's leases from
its first step to its end (`web/src/collab/leases.ts`); before each later step of a drag writes, a
held lease the host no longer lists (it expired while the connection was down) is asked for again.
A refused edit changes nothing and says who holds it, in their colour, or that the others cannot be
reached. An edit whose scopes the engine cannot name (its trial run on the scratch copy fails) is
refused with a notice and writes nothing; an agent's such step takes the whole document (`*`).

| Edit | Scope |
|---|---|
| Move, trim, rename, enable, restyle, apply effects to, or delete a clip | the clip, `{"type":"object","page":"track:T","id":"clip:C"}` and the same under `sequence:S` |
| Insert, ripple, extract, close a gap, or place clips over existing ones | the track, `{"type":"page","page":"track:T"}`, and the track under its sequence |
| Add, delete or reorder tracks; delete a sequence | the sequence, `{"type":"page","page":"sequence:S"}` |
| A track's own settings (name, lock, mute, volume) | the track under its sequence |
| A transition, caption, marker | its id under its track or owner (`clip:C`, `item:I`, `sequence:S`) |
| A project item's settings, its deletion | the item under its bin (`bin:root` for the root) |
| Move or delete a bin; rename a bin | the bin as a container; the bin under its parent |
| Sequence settings; the project's own settings | `sequence:S`, `project` under `project` |
| Typing in a title, caption or marker comment; adding objects; selection, playhead, zoom, scroll | nothing |

A container's lease collides with every lease inside it, in either order: a sequence with its
tracks and their clips, a track with its clips, a bin with what it holds. Two object leases collide
only when they are the same object. Undo and Redo take no lease. A duplicated sequence keeps its
clips' ids, so a clip's scope may also cover its copy: that refuses more, never less.

The editor shares the person's selected clips (`clip:C`) and the text range in an open title
(object `clip:C`, field `text:<layer>`, offsets in Unicode scalar values) as presence, and draws
the others' selected and held clips, carets and text ranges through the SDK's
`CollaborationOverlay` over the workspace (`web/src/collab/Collaboration.tsx`). Exports, renders,
the monitors' pictures, thumbnails and prints never show them. A received change never moves the
person's drag, focus, field text, selection, playhead, zoom or scroll; a title deleted by another
while its field is open closes the field and says so.

## 8. Not built yet

Keyframes and effect definitions live in `project`, effects and the audio mix in `render`, and
playback in the editor (`web/src/session/playback.ts`, `web/src/audio.ts`). Open work is in [roadmap.md](roadmap.md).
