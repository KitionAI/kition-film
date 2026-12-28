# The film file format

What a Film project file holds. The sections outside the generated part are written by hand; see
kition-base `docs/platform/kit-format-page.md` for what each holds.

## The file and its entries

A Film project is a `.kfilm` file (`kit.json`'s format `film`): the Kition document file of
kition-base's `KitModel` (M25 to M27), with the media type `application/vnd.kition.film+zip`. It is a
ZIP whose entries are, in this order:

| Entry | Content |
| --- | --- |
| `mimetype` | stored, first, without an extra field: `application/vnd.kition.film+zip` |
| `meta.json` | `format` `kition.film`, `formatVersion` 1, `kit` `kit.film`, `kdm` 1, `schemaVersion` and `docId` |
| `content.json` | the project's objects (the KDM content encoding): the types below |

A reader refuses a file that is not a Film project as `not-a-film`, one written by a newer format
version as `newer-version`, and a broken one, or one whose `content.json` holds a
`version` (a host's snapshot), as `damaged`. Any other entry with a safe name is kept
byte for byte and written back.

The file holds no media: a video, audio or picture file the project uses is a link to a workspace
file, by its path relative to the project. It holds no history and no person's view (the open
sequences, zoom and scroll are the host's view state). A LUT's text is named by an asset reference
(`Lut.asset`, `kdm.AssetRef`) and kept in the host's asset store. A **package**, a copy for a process
that has no host to keep the assets (a conformance project, a case input, a file sent to someone),
adds one `assets/<sha256>` entry per LUT text it names, after `content.json`; opening a package
puts those bytes in the session's store, and a project opened from a package saves as one.

## The kit's own value types

Every value that is not a shared type is defined once under Definitions below; these examples show
their stored form.

A clip (`Clip`) holds its place in time as decimal strings of ticks, its gain and the rest of its
values in `props`:

```json
{ "$type": "Clip", "start": "0", "duration": "508032000000", "sourceIn": "0", "speed": 1, "reverse": false,
  "gain": 0,
  "props": { "name": "Color Matte", "label": "iris", "enabled": true, "scaleToFrame": false,
             "timeInterpolation": "frameSampling", "holdFilters": false, "sourceChannels": [], "audioStream": 0 } }
```

An effect parameter (`Param`) holds a value whose shape `kind` names and, when it is animated, its
keyframes, each at a clip time in ticks:

```json
{ "$type": "Param", "value": { "kind": "float", "value": 0.25 },
  "keyframes": [ { "time": 0, "value": { "kind": "float", "value": 0.25 }, "interp": "linear", "outInfluence": 0.3333333333333333, "inInfluence": 0.3333333333333333 } ] }
```

A media item's file is a stored link (`kdm.Link`) with the file's size and fingerprint beside it;
a generator is named by its `kind`:

```json
{ "media": { "kind": "media", "target": { "path": "../clips/a.mov" } }, "identity": { "size": 48213, "fingerprint": "9f3c000000000001" } }
{ "media": { "kind": "generator", "generator": { "kind": "colorMatte", "color": [0.12, 0.31, 0.55, 1] } } }
```

What the definitions do not say:

- A parameter's number is in the unit its effect's definition declares (`ParamDef`'s `unit`: `%`,
  `px`, `°`, `dB`, ...): the same number commands take and answer and Effect Controls shows. An
  `Effect`'s `def` and the keys of its `params` are the effect catalogue's ids (`crossDissolve`,
  `antiFlicker`), which commands, presets and the interchange formats use too. A `choice`
  parameter holds the index of its entry in the definition's list.
- An item's `props` follow its `Item.kind`: a media item holds `media`, a subclip `range`, an
  adjustment layer its frame and `duration`, a graphic item its canvas, a sequence `common` alone
  (its tracks are its `Sequence` object).
- A text parameter named `text` keeps its text in its `Param` object's `text` field, character by
  character, and its `value` is then `{"kind": "text"}`.
- A point parameter's coordinate left out is automatic (the frame's centre).
- `MixerStrip.output` and `TrackSend.target` name a submix track by its engine id (`Track.trackId`);
  `Camera`, `SeqSettings.merged` and a subclip's `parent` name tracks and items by object id.
- A comment thread's anchor (`kdm.CommentAnchor`) is on clips of one sequence (`ids`: the clips, `page`:
  their sequence) or at a time of a sequence (`page`: the sequence, `time`: ticks on it).

## Units

| Value | Unit |
| --- | --- |
| A time or a duration: `Clip.start`, `duration`, `sourceIn`, a transition's, a marker's and a caption's, `Sequence.duration`, and every `Tick` inside a `json` value (a keyframe's `time`, `markIn`, `markOut`, `frameHold`, a media item's `duration`, a transcript word's times, a graphic's timing) | ticks, 254,016,000,000 per second (`kition_media_time::TICKS_PER_SECOND`), exact for every frame and sample rate. The registers are decimal strings (`"508032000000"`); a tick inside a `json` value is a whole number up to ±2^53 (about 9.85 hours) and its decimal string beyond |
| A frame rate | a fraction `{"numerator": 24000, "denominator": 1001}` |
| A frame's, an item's or a video stream's size, a mask's vertices, feather and expansion, a point parameter, a graphic's font size, baseline shift and pin offsets | pixels of the frame (of the clip, for a mask) |
| A caption's font size and outline | pixels of a 1080-line frame, scaled with the frame height |
| A pixel aspect ratio | a fraction `{"numerator": 10, "denominator": 11}` |
| A sample rate, a tone, a hum filter | hertz |
| Clip gain, track and master volume (`gain`, `volume`, `masterVolume`), send levels, Audio Mixing levels | decibels |
| Track and send pan, Audio Mixing pan | −100 (left) to 100 (right) |
| Clip speed (`speed`) | a fraction of normal speed, 1 being 100% |
| A colour of a matte, a colour parameter, a graphic's fill (`rgba`, `color`, `fill`) | `[r, g, b, a]`, channels as fractions 0 to 1 |
| A caption style's colours | `[r, g, b, a]` in 8-bit channel values 0 to 255 |
| A mask's opacity, a keyframe's influence, a transcript word's confidence, a caption's margin | a fraction, 1 being 100% |
| An effect's or a transition's parameter, an automation lane | the unit the parameter's definition declares (`%`, `px`, `°`, `dB`, ...) |
| Title and action safe areas | a fraction of the frame, 0 to 0.5, horizontal and vertical (`{"horizontal": 0.2, "vertical": 0.2}`) |
| Audio Mixing ducking's fade (`fadeS`) | seconds |
| Audio Mixing amounts, ducking sensitivity | the panel's scale, 0 to 10 |
| A graphic's tracking | thousandths of an em |
| A media identity's and a LUT's `size`, a media file's `fileSize` | bytes |
| A video stream's `bitrate` | bits per second |
| A start timecode (`startTimecode`) | frames |

## Kept members

Film keeps nothing it does not read: every member is the project's own. A caption track's
`vttBlocks` are the `STYLE` and `REGION` blocks of the WebVTT file it was imported from, written
back when it is exported as WebVTT. A media item's `info` is what the file held when it was
imported or last linked (its codec, pixel format and container by the names the file and the
decoder give); the kit rereads the file to play it.

## What can be linked to

A link to a `.kfilm` opens the project; Film names no `view` members yet. A project's own outgoing
links are its media and proxy files (`kdm.Link` of kind `media`, `target.path` relative to the
project), which it reports to the host (`linksOf`).

## Round trip

The `.kfilm` is Film's own format; it is read and written whole. Film also imports and exports an
edit as CMX 3600 EDL, Final Cut Pro 7 XML, FCPXML, OpenTimelineIO, AAF and OMF: these are read into
the project model and written from it, not from the stored JSON, and nothing of them is kept in the
`.kfilm` beyond what the model holds.

<!-- kition-format:begin (generated by kition-base tools/format-page.mjs from the schema; edit the schema, not this text) -->

## Object types

Generated from the kit's `model/schema.json` (`kit.film`, schema version 1). The root type is `Project`. A field left out of an object is empty (KitModel M5); a value's kinds are KitModel's field kinds, and a described value has the shape given here (KitModel M31).

### `Project`

tool id `` + `projectId`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `bins` | tree | `Bin` |  |
| `luts` | list | `Lut` |  |
| `name` | string |  |  |
| `projectId` | string |  | read-only |
| `searchBins` | list | `SearchBin` |  |
| `settings` | json | [`ProjectSettings`](#projectsettings) |  |

### `Bin`

tool id `` + `binId`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `binId` | integer |  | optional, read-only |
| `entries` | list | `Item` |  |
| `name` | string |  |  |

### `Caption`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `cueId` | string |  | optional |
| `duration` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `id` | integer |  | optional, read-only |
| `settings` | string |  |  |
| `speaker` | string |  | optional |
| `start` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `text` | text | plain text |  |
| `track` | integer |  |  |

### `CaptionTrack`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `enabled` | boolean |  |  |
| `format` | enum | one of `subtitle`, `cea608`, `cea708`, `teletext` |  |
| `id` | integer |  | optional, read-only |
| `language` | string |  |  |
| `locked` | boolean |  |  |
| `name` | string |  |  |
| `style` | json | [`CaptionStyle`](#captionstyle) |  |
| `syncLock` | boolean |  |  |
| `vttBlocks` | json | array of string | optional |

### `Clip`

tool id `clip:` + `clipId`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `clipId` | integer |  | optional, read-only, position |
| `duration` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `effects` | list | `Effect` |  |
| `gain` | number | [`dB`](#domain-units) | optional, Clip gain. |
| `group` | string |  | optional |
| `item` | ref | `Item` | optional |
| `link` | string |  | optional |
| `markers` | list | `Marker` |  |
| `missingItem` | integer |  | optional, read-only |
| `props` | json | [`ClipProps`](#clipprops) | optional |
| `reverse` | boolean |  |  |
| `sourceIn` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `speed` | number |  | ≥ 0 |
| `start` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |

### `Comment`

tool id `comment:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `author` | string |  |  |
| `body` | text | plain text |  |
| `created` | string |  |  |
| `mentions` | json | [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions) | optional, The people the comment's text mentions, each where its body says `@` and their name; left out: none. |
| `name` | string |  | optional |

### `CommentThread`

tool id `thread:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `anchor` | json | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor) | A Film anchor is on clips of one sequence (`ids`; `page`: the sequence) or at a time of a sequence (`page`; `time`, in ticks). |
| `comments` | list | `Comment` |  |
| `resolved` | boolean |  | optional |

### `EditorPremises`

read-only (kept as read); computed by the kit, never stored.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `selection` | json | array of integer (≥ 0) | The clips selected in the timeline, by engine id (computed, never stored). |

### `Effect`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `audioMixing` | boolean |  | optional |
| `def` | string |  | read-only |
| `enabled` | boolean |  | optional |
| `layer` | json | [`LayerExtra`](#layerextra) | optional |
| `masks` | json | array of [`Mask`](#mask) | optional |
| `params` | map | entries `*`; entries name `Param` objects | owns, The effect’s parameters by parameter id, as the effect’s definition names them (`opacity`, `antiFlicker`). |
| `postFader` | boolean |  | optional |

`Effect.params` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | string |  | required | The `Param` object’s id. |

### `Item`

tool id `item:` + `itemId`; `sequence:` where `kind` is `sequence`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `itemId` | integer |  | optional, read-only |
| `kind` | enum | one of `media`, `sequence`, `subclip`, `adjustment`, `graphic` |  |
| `markers` | list | `Marker` |  |
| `name` | string |  |  |
| `props` | json | [`ItemProps`](#itemprops) | optional |
| `sequence` | ref | `Sequence` | optional, owns |
| `sourceGraphic` | ref | `SourceGraphic` | optional, owns |
| `transcript` | ref | `Transcript` | optional, owns |

### `ItemPremises`

read-only (kept as read); computed by the kit, never stored.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `items` | json | object: `i…` | Per item (`i<item id>`), its freeform arrangements by name (`a<the name’s UTF-8 bytes in hexadecimal>`), each the arrangement as its metadata holds it (computed, never stored). |

`ItemPremises.items` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `i…` | object: `arrangements` |  | required |  |

`ItemPremises.items.i…` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `arrangements` | object: `a…` |  | required |  |

### `Lut`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `asset` | blob | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) | read-only |
| `format` | string |  | read-only |
| `id` | string |  | read-only |
| `name` | string |  |  |
| `sourcePath` | string |  | optional |

### `Marker`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `color` | enum | one of `violet`, `iris`, `caribbean`, `lavender`, `cerulean`, `forest`, `rose`, `mango`, `purple`, `blue`, `teal`, `magenta` and 4 more |  |
| `comment` | text | plain text |  |
| `duration` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |
| `id` | integer |  | optional, read-only |
| `kind` | enum | one of `comment`, `chapter`, `segmentation`, `webLink`, `flashCue` |  |
| `name` | string |  |  |
| `start` | integer | `tick` | ≥ -9007199254740992, ≤ 9007199254740992 |

### `Param`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `keyframes` | json | array of [`Keyframe`](#keyframe) | optional |
| `text` | text | plain text | optional |
| `value` | json | [`ParamValue`](#paramvalue) | With a parameter named `text`, `{"kind": "text"}`: the text is the `text` field. |

### `PremiseFact`

read-only (kept as read); computed by the kit, never stored; tool id `` + `key`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `key` | string |  | read-only |
| `value` | json | any | optional, One fact a command’s premise compares, of any shape (computed, never stored). |

### `SearchBin`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `id` | integer |  | optional, read-only |
| `name` | string |  |  |
| `query` | json | [`FindQuery`](#findquery) |  |

### `SearchPremises`

read-only (kept as read); computed by the kit, never stored.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |

### `Sequence`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `audioTracks` | list | `Track` |  |
| `captionTracks` | list | `CaptionTrack` |  |
| `captions` | list | `Caption` |  |
| `duration` | integer | `tick` | optional, read-only, position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `markers` | list | `Marker` |  |
| `masterEffects` | list | `Effect` |  |
| `masterVolume` | number | [`dB`](#domain-units) | optional, ≥ -96, ≤ 15 |
| `mixer` | json | [`MixerStrip`](#mixerstrip) | optional, The master strip; left out while it holds the defaults. |
| `settings` | json | [`SeqSettings`](#seqsettings) |  |
| `submixTracks` | list | `Track` |  |
| `videoTracks` | list | `Track` |  |

### `SourceGraphic`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `layers` | list | `Effect` |  |
| `meta` | json | [`GraphicMeta`](#graphicmeta) | optional |

### `Track`

tool id `track:` + `trackId`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `clips` | list | `Clip` |  |
| `effects` | list | `Effect` |  |
| `pan` | number | fraction | optional, ≥ -1, ≤ 1, −1 (left) to 1 (right). |
| `props` | json | [`TrackProps`](#trackprops) | optional |
| `trackId` | integer |  | optional, read-only |
| `transitions` | list | `Transition` |  |
| `volume` | number | [`dB`](#domain-units) | optional, ≥ -96, ≤ 15 |

### `Transcript`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `language` | string |  |  |
| `source` | string |  |  |
| `speakers` | json | array of object: `name` | The speakers, which a word names by index. |
| `words` | json | array of [`Word`](#word) | The words in time order. |

`Transcript.speakers[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |

### `Transition`

tool id `transition:` + `transitionId`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `align` | string |  |  |
| `duration` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `effect` | ref | `Effect` | owns |
| `from` | ref | `Clip` | optional |
| `reverse` | boolean |  |  |
| `start` | integer | `tick` | position, ≥ -9007199254740992, ≤ 9007199254740992 |
| `to` | ref | `Clip` | optional |
| `transitionId` | integer |  | optional, read-only |

## Definitions

The value shapes the schema defines once and names by `type` (KitModel M31):

### `AspectRatio`

A pixel aspect ratio, `numerator / denominator`: a pixel's width over its height (`{"numerator": 1, "denominator": 1}` for square pixels).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `numerator` | integer (≥ 0) |  | required |  |
| `denominator` | integer (≥ 0) |  | required |  |

### `AudioMixing`

A clip’s Audio Mixing settings: its audio type and each section’s controls.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `dialogue`, `music`, `sfx`, `ambience` |  | required | The audio type. |
| `preset` | string |  | required | The name of the preset last applied. |
| `loudness` | object: `enabled`, `measured`, `target`, `gain` |  | required |  |
| `repair` | object: `enabled`, `noise`, `rumble`, `dehum`, `humHz`, `deess`, `reverb` |  | required |  |
| `clarity` | object: `enabled`, `dynamics`, `eq`, `eqPreset`, `enhance`, `enhanceTone` |  | required |  |
| `creative` | object: `enabled`, `reverb`, `reverbPreset`, `width` |  | required |  |
| `ducking` | object: `enabled`, `against`, `againstUntyped`, `sensitivity`, `reduce`, `fade` |  | required |  |
| `pan` | object: `enabled`, `value` |  | required |  |
| `volume` | object: `on`, `level` |  | required |  |
| `mute` | boolean |  | required |  |

`AudioMixing.loudness` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `measured` | number | [`LUFS`](#domain-units) |  | Integrated loudness the last Auto-Match measured, before its gain. |
| `target` | number | [`LUFS`](#domain-units) |  | The target the last Auto-Match used. |
| `gain` | number | [`dB`](#domain-units) | required |  |

`AudioMixing.repair` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `noise` | [`Slot`](#slot) |  | required |  |
| `rumble` | [`Slot`](#slot) |  | required |  |
| `dehum` | [`Slot`](#slot) |  | required |  |
| `humHz` | integer |  | required | Hertz (50 or 60). |
| `deess` | [`Slot`](#slot) |  | required |  |
| `reverb` | [`Slot`](#slot) |  | required |  |

`AudioMixing.clarity` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `dynamics` | [`Slot`](#slot) |  | required |  |
| `eq` | [`Slot`](#slot) |  | required |  |
| `eqPreset` | string |  | required | The EQ preset’s name. |
| `enhance` | [`Slot`](#slot) |  | required |  |
| `enhanceTone` | integer (≥ 0) |  | required | The index of the speech tone. |

`AudioMixing.creative` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `reverb` | [`Slot`](#slot) |  | required |  |
| `reverbPreset` | string |  | required | The reverb preset’s name. |
| `width` | [`Slot`](#slot) |  | required |  |

`AudioMixing.ducking` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `against` | array of one of `dialogue`, `music`, `sfx`, `ambience` |  | required | The audio types that duck this clip. |
| `againstUntyped` | boolean |  | required |  |
| `sensitivity` | number (≥ 0, ≤ 10) |  | required | 0 to 10. |
| `reduce` | number | [`dB`](#domain-units) | required | How far the clip is turned down under the sounds it ducks against. |
| `fade` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The fade’s length, 0 to 5 seconds. |

`AudioMixing.pan` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `value` | number (≥ -1, ≤ 1) | fraction | required | −1 (left) to 1 (right). |

`AudioMixing.volume` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `on` | boolean |  | required |  |
| `level` | number | [`dB`](#domain-units) | required |  |

### `AudioStream`

What one of a media file’s audio streams is.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `sampleRate` | integer (≥ 0) |  | required | Hertz. |
| `channels` | integer (≥ 0) |  | required |  |
| `codec` | string |  | required | The codec’s name, as the file names it. |
| `bitsPerSample` | integer (≥ 0) |  |  |  |

### `Camera`

One camera angle of a multi-camera source sequence.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `videoTrack` | string |  |  | The video `Track` object's id. |
| `audioTracks` | array of string |  | required |  |
| `enabled` | boolean |  | required |  |
| `source` | string |  |  | The source `Item` object's id. |

### `CaptionStyle`

A caption track’s style.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  | required | The font family. |
| `fontSize` | number | pixels | required | The font size in pixels of a 1080-line frame, scaled with the frame height. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The text colour, an 8-bit colour with its opacity. |
| `background` | boolean |  | required | A box behind each line. |
| `backgroundColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The box’s colour, an 8-bit colour with its opacity. |
| `align` | one of `left`, `center`, `right` |  | required |  |
| `verticalAlign` | one of `top`, `center`, `bottom` |  | required | Where the caption block sits in the frame. |
| `margin` | number | fraction | required | The distance from the anchored edge, a fraction of the frame height. |
| `lineSpacing` | number |  | required | The line height, a multiple of the font size. |
| `outline` | number (≥ 0) | pixels | required | The outline width in pixels of a 1080-line frame (0 for none). |
| `outlineColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The outline colour, an 8-bit colour with its opacity. |
| `highlightColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The colour of the word being sung (karaoke), an 8-bit colour with its opacity. |
| `highlightScale` | number | fraction | required | The size of the word being sung relative to the others, 1 being the same. |

### `CharStyle`

Character formatting a style run sets over the layer’s own.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  |  | The font family. |
| `fontStyle` | string |  |  | The font style (`Bold`, `Italic`), as the font names it. |
| `fontSize` | number | pixels |  | The font size. |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | The fill colour. |
| `fauxBold` | boolean |  |  |  |
| `fauxItalic` | boolean |  |  |  |
| `underline` | boolean |  |  |  |
| `tracking` | number |  |  | Thousandths of an em. |
| `baselineShift` | number | pixels |  | Pixels; positive is up. |
| `caps` | one of `normal`, `allCaps`, `smallCaps` |  |  | Capitalisation. |

### `ClipProps`

A clip’s values without a field of their own.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `label` | one of `violet`, `iris`, `caribbean`, `lavender`, `cerulean`, `forest`, `rose`, `mango`, `purple`, `blue`, `teal`, `magenta` and 4 more |  | required | The label colour. |
| `enabled` | boolean |  | required |  |
| `frameHold` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  | The held frame, in source time. |
| `scaleToFrame` | boolean |  | required |  |
| `audioMixing` | [`AudioMixing`](#audiomixing) |  |  |  |
| `multicam` | object: `enabled`, `angle` |  |  | A multi-camera clip’s angle. |
| `timeInterpolation` | one of `frameSampling`, `frameBlending`, `opticalFlow` |  | required |  |
| `holdFilters` | boolean |  | required | A frame hold also holds the effects. |
| `fieldOptions` | object: `reverseFieldDominance`, `processing` |  |  |  |
| `sourceChannels` | array of integer (≥ 0) |  | required | An audio clip’s source channels (0-based); empty for the default. |
| `audioStream` | integer (≥ 0) |  | required | The source audio stream the clip plays (0-based). |
| `graphic` | [`GraphicMeta`](#graphicmeta) |  |  |  |

`ClipProps.multicam` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `angle` | integer (≥ 0) |  | required | The angle shown, from 1. |

`ClipProps.fieldOptions` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `reverseFieldDominance` | boolean |  | required |  |
| `processing` | one of `none`, `alwaysDeinterlace`, `flickerRemoval` |  | required |  |

### `ColorInfo`

A video stream’s colour description.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `matrix` | one of `bt601`, `bt709`, `bt2020Ncl` |  | required |  |
| `transfer` | one of `bt709`, `srgb`, `linear`, `pq`, `hlg` |  | required |  |
| `primaries` | one of `bt709`, `bt601Line625`, `bt601Line525`, `bt2020`, `p3D65` |  | required |  |
| `range` | one of `limited`, `full` |  | required |  |

### `ColorPipeline`

A sequence’s colour pipeline.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `working` | one of `rec709`, `rec2100Pq`, `rec2100Hlg` |  | required | The working colour space. |
| `wideGamut` | boolean |  | required | Wide-gamut compositing. |
| `autoToneMap` | boolean |  | required | Tone-map media to the working space. |

### `FindQuery`

A search bin’s query.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `rows` | array of object: `column`, `op`, `text` |  | required |  |
| `matchAll` | boolean |  | required | Every row must match (else any row). |
| `caseSensitive` | boolean |  | required |  |

`FindQuery.rows[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `column` | string |  | required | The metadata column searched (`Name`, `Label`, ...), or empty for every column. |
| `op` | one of `contains`, `matches`, `beginsWith`, `endsWith`, `doesNotContain` |  | required |  |
| `text` | string |  | required |  |

### `Generator`

A synthetic source.

Value: object tagged by `kind`: `barsAndTone`, `colorMatte`, `blackVideo`, `transparentVideo`, `countingLeader`, `demo`, `tone`.

Told apart by `kind`:

- `barsAndTone`: no further members
- `colorMatte`: `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `blackVideo`: no further members
- `transparentVideo`: no further members
- `countingLeader`: no further members
- `demo`: `scene`: one of `aurora`, `oceanSunset`, `cityNight`, `dunes`, `plasma`, `forest`
- `tone`: `hz`: number (≥ 0); `db`: number

### `GraphicControl`

One editable control of a graphics preset, bound to a layer’s parameter.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required |  |
| `name` | string |  | required |  |
| `kind` | one of `text`, `color`, `slider`, `checkbox`, `font`, `position` |  | required |  |
| `layer` | integer (≥ 0) |  | required | The layer’s `uid`. |
| `param` | string |  | required | The parameter’s id. |
| `min` | number |  |  | A slider’s lowest value, in the parameter’s unit. |
| `max` | number |  |  | A slider’s highest value, in the parameter’s unit. |

### `GraphicMeta`

A graphic’s timing and the graphics preset it came from.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `roll` | [`Roll`](#roll) |  |  | Left out when the graphic neither rolls nor crawls. |
| `intro` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The length of the protected intro. |
| `outro` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The length of the protected outro. |
| `designIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `designDuration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `graphicPreset` | object: `id`, `name`, `controls` |  |  | The graphics preset the graphic was made from. |

`GraphicMeta.graphicPreset` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required |  |
| `name` | string |  | required |  |
| `controls` | array of [`GraphicControl`](#graphiccontrol) |  | required |  |

### `Interpretation`

How the footage is interpreted (Interpret Footage).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  |  | The frame rate assumed instead of the file’s. |
| `par` | [`AspectRatio`](#aspectratio) |  |  | The pixel aspect ratio assumed instead of the file’s. |
| `ignoreAlpha` | boolean |  | required |  |
| `invertAlpha` | boolean |  | required |  |
| `colorSpace` | one of `rec709`, `srgb`, `rec2020`, `p3D65`, `rec2100Pq`, `rec2100Hlg`, `sLog3SGamut3Cine`, `sLog3SGamut3`, `vLogVGamut`, `cLog2CinemaGamut`, `cLog3CinemaGamut`, `logC3Awg3` and 4 more |  |  | The colour space assumed instead of the one the file’s metadata gives. |
| `audioChannels` | object: `format`, `clips` |  |  | How the source channels map to the audio clips made when the item is edited into a sequence. |

`Interpretation.audioChannels` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `format` | one of `mono`, `stereo`, `surround51`, `adaptive` |  | required | The clips’ channel format. |
| `clips` | array of array of integer (≥ 0) |  | required | Per audio clip, the source channels it plays (0-based). |

### `ItemCommon`

What every project item has beside its kind.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `label` | one of `violet`, `iris`, `caribbean`, `lavender`, `cerulean`, `forest`, `rose`, `mango`, `purple`, `blue`, `teal`, `magenta` and 4 more |  | required | The label colour. |
| `metadata` | object of string |  | required | Metadata fields, each a text: the built-in log fields by their column key (`description`, `scene`, `shot`, `logNote`, `comment`, `tapeName`, `client`, `cameraAngle`, `good`), a field a person adds by its own name. |
| `importOrder` | integer (≥ 0) |  | required | The import counter when the item was added, for ordering by date created; not a clock time. |
| `split` | [`SplitMarks`](#splitmarks) |  | required |  |

`ItemCommon.metadata` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | string |  | required |  |

### `ItemProps`

What an item holds beside its kind, name and markers; its members follow `Item.kind`. Object ids name other items.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `common` | [`ItemCommon`](#itemcommon) |  | required |  |

Told apart by the one member it holds:

- `media`: `media`: [`MediaClip`](#mediaclip)
- `range`: `parent`: string (optional); `range`: [`kdm.TimeRange`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtimerange); `restrictTrims`: boolean
- `duration`: `width`: integer (≥ 0); `height`: integer (≥ 0); `rate`: [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate); `duration`: [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick)
- none of them: `width`: integer (≥ 0) (optional); `height`: integer (≥ 0) (optional); `rate`: [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) (optional)

### `Keyframe`

One keyframe of a parameter.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `time` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | Clip time. |
| `value` | [`ParamValue`](#paramvalue) |  | required |  |
| `interp` | one of `linear`, `hold`, `bezier`, `autoBezier`, `continuousBezier`, `easeIn`, `easeOut` |  | required | The interpolation to the next keyframe. |
| `outInfluence` | number | fraction | `0.3333333333333333` | The speed handle’s influence out of the keyframe, a fraction. |
| `inInfluence` | number | fraction | `0.3333333333333333` | The speed handle’s influence into the keyframe, a fraction. |

### `LayerExtra`

What a graphic layer holds beside its parameters: its stable id, its text’s style runs and its pin.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `uid` | integer (≥ 1) |  |  | The layer’s stable id within its clip, which pins and preset controls name. |
| `runs` | array of [`CharStyle`](#charstyle) object: `start`, `end` with `start`, `end` |  |  | Per-character formatting of a text layer, each a range of characters `start..end`. |
| `pin` | object: `to`, `left`, `top`, `right`, `bottom`, `offsets` |  |  | Responsive Design – Position: the layer’s edges pinned to the frame or to another layer. |

`LayerExtra.runs[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | integer (≥ 0) |  | required | The first character. |
| `end` | integer (≥ 0) |  | required | The character after the last. |

`LayerExtra.pin` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `to` | object tagged by `kind`: `frame`, `layer` |  | required |  |
| `left` | boolean |  | required |  |
| `top` | boolean |  | required |  |
| `right` | boolean |  | required |  |
| `bottom` | boolean |  | required |  |
| `offsets` | object: `left`, `top`, `right`, `bottom` |  | required | The distance of each pinned edge from its target's edge, in pixels. |

### `Mask`

A mask on an effect.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `path` | [`ParamState`](#paramstate) |  | required | A `path` value. |
| `feather` | [`ParamState`](#paramstate) |  | required | The feather width in the clip’s pixels. |
| `opacity` | [`ParamState`](#paramstate) |  | required | A fraction, 1 being opaque. |
| `expansion` | [`ParamState`](#paramstate) |  | required | Pixels; negative shrinks. |
| `inverted` | boolean |  | required |  |
| `mode` | one of `none`, `add`, `subtract`, `intersect`, `lighten`, `darken`, `difference` |  | required |  |
| `trackMethod` | one of `position`, `positionRotation`, `positionScaleRotation` |  | required |  |

### `MaskPath`

A mask’s outline, in the clip’s pixels.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `vertices` | array of object: `p`, `tIn`, `tOut` |  | required |  |
| `closed` | boolean |  | required |  |

`MaskPath.vertices[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `p` | [`Vec2`](#vec2) |  | required |  |
| `tIn` | [`Vec2`](#vec2) |  |  | The incoming tangent, relative to `p`. |
| `tOut` | [`Vec2`](#vec2) |  |  | The outgoing tangent, relative to `p`. |

### `MediaClip`

A media item: its source, what the source is and how it is interpreted.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `media` | [`MediaRef`](#mediaref) |  | required |  |
| `info` | [`MediaInfo`](#mediainfo) |  | required |  |
| `interpret` | [`Interpretation`](#interpretation) |  | required |  |
| `markIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  | The source In mark, in media time. |
| `markOut` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  | The source Out mark, in media time. |
| `markers` | `[]` |  | required | Always empty: a media item’s markers are its `Item.markers` objects. |
| `offline` | boolean |  | required | Made offline on purpose: the offline slate shows even when the file exists. |
| `proxy` | [`MediaRef`](#mediaref) |  |  | The proxy media. |
| `identity` | object: `size`, `fingerprint` |  |  | The file’s size and content fingerprint when it was linked, which relinking checks a candidate against. |

`MediaClip.identity` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `size` | integer (≥ 0) |  | required | Bytes. |
| `fingerprint` | string |  | required | A 64-bit hash of the size and the first and last MiB, as 16 lower-case hexadecimal digits. |

### `MediaInfo`

What a media file is, as read when it was imported or last linked.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required | The file’s name. |
| `kind` | one of `movie`, `audioOnly`, `still`, `imageSequence`, `synthetic` |  | required |  |
| `duration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | The media’s duration; a still’s is the still-image default. |
| `video` | [`VideoStream`](#videostream) |  |  |  |
| `audioStreams` | array of [`AudioStream`](#audiostream) |  | required | Every audio stream, in file order. |
| `container` | string |  | required | The container format’s name. |
| `startTimecode` | integer |  |  | The timecode of the first frame, in frames at the video’s frame rate. |
| `fileSize` | integer (≥ 0) |  |  | Bytes. |

### `MediaRef`

Where a media item’s pictures and sound come from: a file of the workspace as a stored link, or a generator.

Value: object tagged by `kind`: `media`, `generator`.

Told apart by `kind`:

- `media`: [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)
- `generator`: `generator`: [`Generator`](#generator)

### `MixerStrip`

A track’s or the master’s channel strip in the Audio Track Mixer.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `mode` | one of `off`, `read`, `latch`, `touch`, `write` |  | required | The automation mode. |
| `lanes` | object of [`ParamState`](#paramstate) |  |  | Automation lanes by lane id (`volume`, `pan`, `mute`, an effect parameter’s lane), each a parameter in the lane’s unit. |
| `sends` | array of [`TrackSend`](#tracksend) |  |  |  |
| `output` | integer (≥ 0) |  |  | The engine id of the submix track the strip feeds; left out for the master. |
| `recordArm` | boolean |  | required |  |
| `soloSafe` | boolean |  | required |  |
| `inputMap` | one of `stereo`, `left`, `right`, `swap`, `mono` |  | required | How the input channels are routed. |

`MixerStrip.lanes` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`ParamState`](#paramstate) |  | required |  |

### `ParamState`

A parameter: its value and, when it is animated, its keyframes.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `value` | [`ParamValue`](#paramvalue) |  | required |  |
| `keyframes` | array of [`Keyframe`](#keyframe) |  |  |  |

### `ParamValue`

A parameter’s value, its shape named by `kind`, a number in the unit the parameter’s definition declares (`%`, `px`, `°`, `dB`, ...).

Value: object tagged by `kind`: `float`, `point`, `color`, `bool`, `choice`, `text`, `curve`, `path`.

Told apart by `kind`:

- `float`: `value`: number
- `point`: `x`: number (optional); `y`: number (optional)
- `color`: `value`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `bool`: `value`: boolean
- `choice`: `value`: string
- `text`: `text`: string (optional)
- `curve`: `points`: array of [number, number]
- `path`: `path`: [`MaskPath`](#maskpath)

### `ProjectSettings`

The project’s settings (Project Settings).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `renderer` | one of `gpu`, `software` |  | required | The renderer: GPU acceleration or software only. |
| `videoDisplay` | one of `timecode`, `frames`, `feet16`, `feet35`, `audioSamples`, `seconds` |  | required | How video time is shown. |
| `audioDisplaySamples` | boolean |  | required | Audio time is shown in samples (else in milliseconds). |
| `defaultStillDuration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `defaultTransitionDuration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | Put on the nearest frame of the sequence it is used in, at least one frame. |
| `defaultAudioTransitionDuration` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `ingest` | object: `enabled`, `action`, `destination`, `preset` |  | required | Ingest settings. |
| `titleSafe` | object: `horizontal`, `vertical` |  | required | The title-safe margin, horizontal and vertical, each a ratio of the frame. |
| `actionSafe` | object: `horizontal`, `vertical` |  | required | The action-safe margin, horizontal and vertical, each a ratio of the frame. |
| `captureFormat` | one of `dv`, `hdv` |  | required | The capture format (informational: there is no tape capture). |
| `scratch` | object: `captured`, `videoPreviews`, `audioPreviews`, `autoSave` |  | required | Scratch disks: each a folder path, left out for the folder of the project. |

`ProjectSettings.ingest` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required |  |
| `action` | one of `copy`, `transcode`, `createProxies`, `copyAndCreateProxies` |  | required |  |
| `destination` | string |  |  | A folder path. |
| `preset` | string |  | required | The name of the preset used to transcode or make proxies. |

`ProjectSettings.titleSafe` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `horizontal` | number (≥ 0, ≤ 0.5) | fraction | required | The horizontal margin, a ratio of the frame's width. |
| `vertical` | number (≥ 0, ≤ 0.5) | fraction | required | The vertical margin, a ratio of the frame's height. |

`ProjectSettings.actionSafe` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `horizontal` | number (≥ 0, ≤ 0.5) | fraction | required | The horizontal margin, a ratio of the frame's width. |
| `vertical` | number (≥ 0, ≤ 0.5) | fraction | required | The vertical margin, a ratio of the frame's height. |

`ProjectSettings.scratch` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `captured` | string |  |  |  |
| `videoPreviews` | string |  |  |  |
| `audioPreviews` | string |  |  |  |
| `autoSave` | string |  |  |  |

### `Roll`

A graphic’s roll or crawl.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `mode` | one of `off`, `roll`, `crawlLeft`, `crawlRight` |  | required |  |
| `startOffScreen` | boolean |  | required |  |
| `endOffScreen` | boolean |  | required |  |
| `preroll` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `easeIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `easeOut` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |
| `postroll` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required |  |

### `SeqSettings`

A sequence’s settings and every other sequence value without a field of its own. Object ids name tracks and items.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `settings` | [`SequenceSettings`](#sequencesettings) |  | required |  |
| `markIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |
| `markOut` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |
| `workArea` | [`kdm.TimeRange`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtimerange) |  |  |  |
| `startTimecode` | integer |  | required | The timecode of the sequence’s first frame, in frames. |
| `split` | [`SplitMarks`](#splitmarks) |  | required |  |
| `multicam` | object: `cameras`, `audio`, `sync` |  |  | A multi-camera source sequence: its camera angles. |
| `merged` | object: `video`, `audio`, `sync` |  |  | A merged clip: one video and up to 16 separately recorded audio sources. |

`SeqSettings.multicam` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `cameras` | array of [`Camera`](#camera) |  | required |  |
| `audio` | one of `camera1`, `allCameras`, `switchAudio` |  | required | Which audio the angles play. |
| `sync` | string |  | required | How the clips were synchronised (`in`, `out`, `timecode`, `marker`, `audio`). |

`SeqSettings.merged` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `video` | string |  |  | The video source `Item` object's id. |
| `audio` | array of string |  | required |  |
| `sync` | string |  | required | How the sources were synchronised. |

### `SequenceSettings`

A sequence’s video and audio settings.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | integer (≥ 0) | pixels | required | The frame width. |
| `height` | integer (≥ 0) | pixels | required | The frame height. |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  | required |  |
| `par` | [`AspectRatio`](#aspectratio) |  | required |  |
| `sampleRate` | integer (≥ 0) |  | required | Hertz. |
| `dropFrame` | boolean |  | required | Drop-frame timecode. |
| `preset` | string |  | required | The name of the preset the settings came from (`HD 1080p 23.976`), as the Sequence Settings dialog shows it. |
| `audioMaster` | one of `mono`, `stereo`, `surround51`, `adaptive` |  | required | The master track’s channel format. |
| `previewCodec` | string |  | required | The preview files’ codec, as the Sequence Settings dialog names it (`ProRes 422`). |
| `maxBitDepth` | boolean |  | required |  |
| `maxRenderQuality` | boolean |  | required |  |
| `workingSpace` | one of `rec709`, `rec2100Pq`, `rec2100Hlg` |  | required | The working colour space, the same as `color.working`. |
| `color` | [`ColorPipeline`](#colorpipeline) |  | required |  |

### `Slot`

One Audio Mixing control: whether it is on, and its amount on the panel’s 0 to 10 scale.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `on` | boolean |  | required |  |
| `amount` | number |  | required |  |

### `SplitMarks`

Split In and Out points (a J- or L-cut): each overrides the In or Out of one channel.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `videoIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |
| `videoOut` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |
| `audioIn` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |
| `audioOut` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  |  |  |

### `TrackProps`

A track’s values without a field of their own.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `video`, `audio` |  | required |  |
| `name` | string |  | required |  |
| `locked` | boolean |  | required |  |
| `syncLock` | boolean |  | required |  |
| `enabled` | boolean |  | required |  |
| `muted` | boolean |  | required |  |
| `solo` | boolean |  | required |  |
| `channels` | one of `mono`, `stereo`, `surround51`, `adaptive` |  | required | An audio track’s channel format. |
| `mixer` | [`MixerStrip`](#mixerstrip) |  | required |  |

### `TrackSend`

A send from a strip to a submix track.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `target` | integer (≥ 0) |  | required | The engine id of the submix track. |
| `level` | number | [`dB`](#domain-units) | required |  |
| `pan` | number (≥ -1, ≤ 1) | fraction | required | −1 (left) to 1 (right). |
| `preFader` | boolean |  | required |  |
| `muted` | boolean |  | required |  |

### `Vec2`

A point or an offset in pixels.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | pixels | required |  |
| `y` | number | pixels | required |  |

### `VideoStream`

What a media file’s video stream is, as read when it was imported.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | integer (≥ 0) | pixels | required | Pixels. |
| `height` | integer (≥ 0) | pixels | required | Pixels. |
| `frameRate` | [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate) |  | required |  |
| `par` | [`AspectRatio`](#aspectratio) |  | required |  |
| `codec` | string |  | required | The codec’s name, as the file names it. |
| `pixelFormat` | string |  | required | The pixel format’s name, as the decoder names it. |
| `color` | [`ColorInfo`](#colorinfo) |  | required |  |
| `hasAlpha` | boolean |  | required |  |
| `bitrate` | integer (≥ 0) |  |  | Bits per second. |
| `hdr` | object: `masteringMaxNits`, `masteringMinNits`, `maxCll`, `maxFall` |  |  | HDR static metadata, in nits (candela per square metre). |

`VideoStream.hdr` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `masteringMaxNits` | number |  |  |  |
| `masteringMinNits` | number |  |  |  |
| `maxCll` | number |  |  |  |
| `maxFall` | number |  |  |  |

### `Word`

One transcribed word.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  | required |  |
| `start` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | Media time. |
| `end` | [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick) |  | required | Media time. |
| `speaker` | integer (≥ 0) |  |  | The index of the speaker in `speakers`. |
| `confidence` | number (≥ 0, ≤ 1) | fraction | `1` | A fraction, 1 being certain. |

## Domain units

The units of the kit's domain the schema declares (`units`), beside KitModel M29's; a `unit` names one of them:

| Unit | What it is |
| --- | --- |
| `LUFS` | Loudness units relative to full scale: integrated programme loudness (EBU R 128, ITU-R BS.1770). |
| `dB` | Decibels: a level or gain relative to full scale (0 dB is unchanged). |

## Shared types

The shared types this format stores, defined in kition-base:

- [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor)
- [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions)
- [`kdm.FrameRate`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmframerate)
- [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)
- [`kdm.Tick`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtick)
- [`kdm.TimeRange`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmtimerange)

## Not yet described

The schema describes every value.

<!-- kition-format:end -->

## A minimal file

`content.json` of a new, empty project named "Minimal" (`kdm_model::file::encode(&Project::new("Minimal"))`),
as the kit stores it; the kit mints a new `docId` for every project (a test checks that this is
what it stores, its ids aside):

```json
{
  "docId": "01a249b5-6d6e-74dc-a448-f87842cc5d0e",
  "kdm": 1,
  "kit": "kit.film",
  "objects": {
    "project": {
      "$type": "Project",
      "bins": [[0, "rootBin"]],
      "name": "Minimal",
      "projectId": "project",
      "settings": {
        "actionSafe": {"horizontal": 0.1, "vertical": 0.1},
        "audioDisplaySamples": true,
        "captureFormat": "dv",
        "defaultAudioTransitionDuration": 254016000000,
        "defaultStillDuration": 1270080000000,
        "defaultTransitionDuration": 254016000000,
        "ingest": {"action": "createProxies", "enabled": false, "preset": ""},
        "renderer": "gpu",
        "scratch": {},
        "titleSafe": {"horizontal": 0.2, "vertical": 0.2},
        "videoDisplay": "timecode"
      }
    },
    "rootBin": {"$type": "Bin", "binId": 0, "name": "Minimal"}
  },
  "schemaVersion": 1
}
```

- `docId`, `kdm`, `kit`, `schemaVersion`: the document's id and what wrote it, as `meta.json` repeats them.
- `project`: the root object (`Project`, its id and tool id `project`): its name, its settings
  (`ProjectSettings`) and its bin tree, whose one node is the root bin.
- `rootBin`: the root bin, which a new project names after itself; its `entries` are left out while
  it holds no items, as the project's `luts` and `searchBins` are while they are empty.
