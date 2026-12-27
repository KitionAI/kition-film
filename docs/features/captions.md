# Captions

Kition Film keeps captions on **caption tracks** in the sequence, shown in their own area above the
video tracks. Caption tracks are saved in the `.kfilm`.

## Model

- **Caption track** (`CaptionTrack`, `crates/engine/project/src/caption.rs`): name, format (`subtitle`,
  `cea608`, `cea708`, `teletext`), language, output eye (shown in the Program monitor and
  burned in on export), lock, sync lock, and a **track style**:
  font size (pixels at 1080 lines, scaled to the frame), text colour, background box and its colour,
  outline width and colour, alignment (left/centre/right), position (top/middle/bottom) and
  margin (a fraction of the frame height, default 0.08; `caption.setStyle` clamps it to 0–0.45),
  line spacing.
- **Caption**: in/out in exact `Tick`s, text (lines separated by `\n`; `<i>`, `<b>`, `<u>` kept
  as written), optional speaker, and the WebVTT cue id and cue settings, kept for round trips.
  Captions on a track never overlap.

## Files

| Format | Import | Export | Notes |
|---|---|---|---|
| SubRip `.srt` | ✓ | ✓ | Forgiving reader (BOM, UTF-16, Windows-1252, CRLF, missing indexes, `,`/`.` ms, missing hours). |
| WebVTT `.vtt` | ✓ | ✓ | Keeps cue ids, cue settings, `<v Speaker>`, STYLE/REGION/NOTE blocks. `line:N%` and `align:` are honoured when drawing. |
| Scenarist SCC `.scc` | ✓ | ✓ | CEA-608 at 29.97 fps. Reads pop-on, roll-up and paint-on; writes pop-on with drop-frame (default) or non-drop timecode. |

`File ▸ Import` (or dropping a file) recognises caption files by extension and content and adds a
new caption track to the open sequence (a sequence is created when none is open). Cue times are
snapped to the sequence's frames. `File ▸ Export ▸ Captions…` writes the chosen caption track in
the format given by the file extension (`.srt`, `.vtt`, `.scc`).

Details of each format and the SCC encoder are in [`crates/engine/captions/README.md`](../../crates/engine/captions/README.md).

## Editing

| Command | Menu / shortcut | Params |
|---|---|---|
| `caption.newTrack` | Sequence ▸ Captions ▸ Add New Caption Track… (⌥⌘A) | `format`, `name`, `language` |
| `caption.add` | Sequence ▸ Captions ▸ Add Caption at Playhead (⌥⌘C) | `track`, `text`, `time`, `duration` (3 seconds) |
| `caption.next` / `caption.previous` | Sequence ▸ Captions ▸ Go to Next/Previous Caption Segment (⌥⌘↓/↑) | |
| `caption.showAll` / `caption.hideAll` | Sequence ▸ Captions | |
| `caption.split` | Text panel ✂ | `caption`, `time` (default: every caption under the playhead) |
| `caption.merge` | Text panel | `captions` (consecutive, one track) |
| `caption.setText` | Text panel text field | `caption`, `text`, `speaker` |
| `caption.setTimes` | Text panel in/out fields | `caption`, `start`/`end` (ticks), or `startFrame`/`endFrame`, `startTimecode`/`endTimecode` |
| `caption.trim` | drag a caption edge in the timeline | `caption`, `edge` (`in`/`out`), `delta` |
| `caption.move` | drag a caption in the timeline | `captions`, `delta` |
| `caption.delete` | Edit ▸ Clear / Ripple Delete with captions selected | `captions`, `ripple` |
| `caption.select`, `caption.goTo` | click / number button | `captions`, `add` / `caption` |
| `caption.setTrack` | caption track header (eye, lock) | `track`, `name`, `format`, `language`, `enabled`, `locked`, `syncLock` |
| `caption.setStyle` | Text panel style strip | `track`, `size`, `color`, `background`, `backgroundColor`, `outline`, `outlineColor`, `align`, `anchor`, `margin`, `lineSpacing`, `reset` |
| `caption.deleteTrack` | | `track` |
| `caption.import` / `caption.export` | File ▸ Export ▸ Captions… | `path`, `format`, `track`, `dropFrame` |
| `caption.list` | (query) | `track` — tracks, styles and captions with timecodes |

Tracks are addressed by id or `"C1"`, `"C2"`… (top first). Edits are limited by neighbouring
captions and a one-frame minimum. Unlocked, sync-locked caption tracks follow insert and extract
edits on the media tracks (a caption across an insert point is split). Ripple Delete, Close Gap
and ripple trims also move later captions. If a caption occupies time that would close, the
ripple edit is refused. `Add Edit to All Tracks` (⇧⌘K) also splits captions.

## Timeline and Text panel

- Caption rows: header with `C1…` badge, lock, output eye, name and format; caption blocks in
  violet showing their text. Click selects (⌘/⇧ adds), drag moves, edge drag trims, double-click
  opens the Text panel.
- **Text panel ▸ Captions**: search, track picker (also creates tracks of each format), add /
  split / merge / delete / export buttons, the list of segments with editable in/out timecodes
  and text (committed when the field loses focus), and the track style strip (size, colour, box,
  alignment, position).

## Burn-in

The Program monitor shows the visible caption tracks. On export, `file.export`
`{"burnCaptions": true}` (Export mode: **Burn Captions Into Video**) draws them into every frame.
Captions are set in Inter SemiBold (OFL, bundled) by the text engine (`crates/support/text`: shaping,
kerning, bidi); italics/bold markup is not yet drawn differently. The captions of a nested sequence
are part of the nest's picture: they are drawn wherever the nest is shown, in the Program monitor
and in every export, whether or not the outer sequence shows or burns in its own.
