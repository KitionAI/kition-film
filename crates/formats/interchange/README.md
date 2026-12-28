# kition-film-interchange

Kition Film's side of timeline interchange. The formats themselves (CMX 3600 EDL, Final Cut Pro 7
XML, FCPXML, OpenTimelineIO, AAF and OMF, with their specifications, layouts and what each carries)
are the Kition SDK's [`kition-media-interchange`](https://github.com/KitionPkg/kition-base/tree/main/crates/media/interchange),
which reads and writes the SDK's neutral timeline (`kition-media-timeline`). Layer L2: no file
I/O; media references are strings and audio essence is supplied by the engine.

## What this crate does

- **A project as a timeline, and back** (`src/map.rs`). Every id is kept: an export gives the SDK
  the project's own item, bin, track, clip, transition and marker ids (OTIO writes them, AAF derives
  its identifiers from them, the audio an AAF or OMF export needs comes back by them), and a
  timeline read from a document becomes a project fragment with the ids the reader counted from 1.
  Subclips play their media. The fixed effects (Motion, Opacity, Time Remapping, Volume, Channel
  Volume, Panner) are the timeline's typed clip properties; other effects are described from their
  definitions. What only film has travels as the timeline's extension values, which OTIO keeps
  under `ext` in the `kition-film` metadata key: the sequence settings the timeline does not type
  (preset, preview codec, colour pipeline…), master volume and effects, track mixer state, and
  every effect instance with its masks, without the parameters the timeline already carries (the
  fixed effects' members are the clip's typed properties, the other effects' parameters are in
  their descriptions); an import puts those back from the timeline.
- **Film's catalogue and producer** for the readers and writers: effects and transitions a document
  names are looked up among film's definitions; documents name Kition Film, the `kition-film` key and
  this crate's version.
- **The API the engine uses**, as film types: `import`, `import_with`, `export`,
  `export_edl_per_track`, `aaf`, `omf`, `essence` (audio needs and essence by film ids), `Imported`,
  `ExtractedMedia`. `Format`, `detect`, the options, `Report` and `wav` are the SDK's.
- **Film-only operations**: `merge_into` (an imported fragment into the open project, every id
  reallocated), `rebase_source_timecode` (EDL source timecode once media is probed) and ALE
  (`ale`).

## Tests

`tests/` (EDL, FCP7 XML, FCPXML, OTIO, AAF and OMF round trips, nested sequences, graphics and
adjustment layers, the API), `src/aaf/tests.rs` and `src/omf/tests.rs` (written files against the
AAF and OMF specifications) run film projects through this crate and the SDK's formats;
`src/ale.rs` tests ALE.
