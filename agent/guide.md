# Film kit

<!-- agent-start -->
## Start here

**One rule: every object is named by the id `film_inspect` reads (`sequence:7`, `track:1`, `clip:9`,
`item:12`), and every time is a number of seconds on its sequence.** Nothing depends on a playhead,
a selection or an open sequence; a step takes no `on` and no `at`.

1. `film_create` a project (or use the person's), then `film_inspect`: `details.items` (media) and
   `details.sequences`, each with `tracks` top first (`label` V2, V1, A1 is for reading only).
2. `film_run` steps. A step that makes something can be named with `as`, and a later step of the
   same run writes `"$name"` for its id.
3. `film_check`, then `film_inspect` with `preview: true` and `target: {id, time}` to look.

Example, on a new project and a still `card.png` in the workspace:

```json
film_create {"path": "promo.kfilm"}
```

```json
film_run {"path": "promo.kfilm", "steps": [
  {"command": "file.import", "params": {"path": "card.png"}, "as": "card"},
  {"command": "timeline.place", "params": {"item": "$card", "track": "track:1", "start": 0, "duration": 4}},
  {"command": "graphics.add", "params": {"track": "track:2", "start": 0.5, "duration": 3, "layers": [{"kind": "text", "text": "Opening night", "fontSize": 96}]}},
  {"command": "marker.add", "params": {"sequence": "sequence:7", "start": 2, "name": "Beat", "color": "rose"}}
]}
```

```json
film_inspect {"path": "promo.kfilm", "preview": true, "target": {"id": "sequence:7", "time": 1}}
```

A new project's sequence is `sequence:7` with V1 `track:1`, V2 `track:2`, A1 `track:4`; read them
with `film_inspect` on any other project.

| Symptom | Do this |
|---|---|
| "is the editor's, not an agent's command" | Use the command the refusal names |
| `track` "is an id as film_inspect reads it" | Write `"track:1"`, not `"V1"` or a number |
| A time is refused | Seconds as a JSON number (`1.5`), not ticks, frames or `{seconds}` |
| A start moved a little | Times land on the nearest frame; the answer gives the time taken |
| "a film step takes no `at`" | Put the id and time in the command's own parameters |
| `$name` not found | `as` names only what a step of the same run made, earlier in it |

Deliver a movie with `film_export {"path":"Edit.kfilm","to":"Edit.mp4"}`. For several top-level sequences, set `options.sequence` to the id from `film_inspect`.
<!-- /agent-start -->

## Tools

`film_inspect` (the project; with `preview: true`, a picture), `film_query` (the object model by
id), `film_commands` (find commands and their parameters), `film_run` (command steps; it saves),
`film_check` (diagnostics), `film_create`, `film_draft_ready`, `film_draft_reopen`. Every tool takes
`path`; with `draft: true` your edits go to your draft and the file stays as it is.

Use `film_export` for a finished file. The extension of `to` chooses the format. MP4 exports
the complete sequence with its mixed audio regardless of the editor's In and Out marks.
For example, `options` can be `{"sequence":"sequence:7","width":1280,"height":720,"fps":30}`.
The default is the only sequence that no other sequence contains. A PNG, BMP or TIF gives
its opening frame. The host chooses a free name if the destination already exists.

A refused write's `conflicts` and a run's `changes` name objects by the same typed ids
(`clip:9`, `track:4`, `item:8`, `sequence:7`, `transition:30`); a change of a sequence itself (its
settings, markers, captions or duration) is named by the sequence, `sequence:<n>`.

## What film_inspect reads

- `project`: `{name, safeAreas: {title: {horizontal, vertical}, action: {horizontal, vertical}}}`
  (the safe areas in percent; read only).
- `items`: `{id: "item:<n>", name, kind, duration, video?, audio?}`: media and generators.
- `sequences`: `{id, name, width, height, frameRate: {numerator, denominator}, sampleRate, duration, tracks,
  captionTracks, markers}`. `tracks` are listed top first: video tracks from the highest, then audio
  tracks from A1. A track is `{id, label, kind, name, locked, enabled, clips, transitions}` (audio
  also `muted`, `solo`, `volume` dB, `pan` -1 to 1).
- A clip: `{id, item, name, start, duration, sourceIn, speed, reverse, enabled, label, effects}`; a
  title has `layers` instead of `item`. `sourceIn` is the item's own time shown at `start`.
- An effect: `{kind, enabled?, <parameter>: value}`, its parameters at their default left out (but a
  title's shape always has its `fillColor`). An animated parameter reads
  `{"keys": [{time, value, easing?}]}`; `effect.apply` takes values, and `effect.setParam {keys}`
  animates (a title's layers take keys in `graphics.add` and `graphics.set`).
- A transition: `{id, kind, from?, to?, start, duration, align, reverse, <parameter>: value}`.
- A marker: `{id, start, duration, name, comment, color, kind}`; a caption track
  `{id, label, kind: "caption", name, locked, enabled, captions: [{id, start, duration, text, speaker?}]}`.

Every time is seconds on the sequence (0 at its first frame); a frame rate is `{numerator, denominator}`.

## Commands

`film_commands` gives each command's parameters. The ones an agent runs:

| Need | Command |
|---|---|
| Media | `file.import {path}` → `{id}` (a video that cannot be decoded here, such as VP8, is refused); `item.newColorMatte {color, duration?}` → `{id}` |
| Sequences | `sequence.new {name?, width?, height?, frameRate?, sampleRate?}` → `{id}`; `sequence.settings {id, …}` |
| Tracks | `sequence.addTracks {sequence, kind, before?}` → `{id}`; `timeline.setTrack {ids, name?, locked?, enabled?, muted?, solo?, volume?, pan?}` (a caption track takes `name`, `locked` and `enabled`: hidden, its words are in no picture and stay in the project) |
| Clips | `timeline.place {item, track, start, sourceIn?, duration?, insert?}` → `{ids, start, duration}`; `timeline.move {moves: [{id, track?, start}], insert?}`; `timeline.trim {id, mode?, edge?, delta}`; `timeline.razor {id, time}`; `clip.set {ids, item?, name?, enabled?, label?, speed?, reverse?}` |
| Transitions | `transition.add {from?, to?, kind, duration?, align?, …}` → `{id}`; `transition.set {id, …}` |
| Effects | `effect.apply {id, effect: {kind, …}}`; `effect.setParam {id, effect, param, value \| keys}`; `effect.remove {id, effect}`; `effect.list {effect?, kind?}` (the kinds and their parameters) |
| Titles | `graphics.add {track, start, duration, layers}` → `{id}`; `graphics.set {id, layers}` |
| Captions | `caption.newTrack {sequence}` → `{id}`; `caption.add {track, text, start, duration}` → `{id}`; `caption.set {id, …}` |
| Markers | `marker.add {sequence, start, …}` → `{id}`; `marker.edit {id, …}` |
| Delete | `edit.delete {ids, ripple?}`: clips, tracks, transitions, markers, captions, items |
| Recipes | `audio.bed`, `audio.detectBeats`, `sound.phrase`, `transition.beatCut`, `timeline.placeMany` |
| Also | `edit.undo`, `edit.redo` (your own steps), `file.properties`, the `comment.*` commands |

Every other command is the editor's: a step that names one is refused with the command to use
instead. An agent cannot use the Source monitor and In/Out marks, multi-camera editing,
masks, colour presets and LUTs, the mixer's automation, nested sequences, subclips, frame holds,
transcripts, or the editor's view and preferences.

## Times and frames

A time or a length is a JSON number of seconds (`2`, `1.5`, `4.004`). Clip starts and lengths, cuts,
keys, markers, captions and transitions sit on the sequence's frames: a time between two frames goes
to the nearest one (halfway, to the earlier), and the command answers the time it took
(`timeline.place` → `start`, `duration`). What is written with a `start` and a `duration` ends on the
frame nearest its end, so what touches in seconds touches in frames: place each shot from one beat to
the next as the beats are written, and do not round them yourself. A `duration` so short that it
covers no frame is refused. `timeline.trim`'s `delta` is rounded to whole frames too.

## Trim, move, cut

`timeline.trim {id, mode, edge, delta}`: `regular` moves the clip's `edge` (`in` its start, `out` its
end), `ripple` also moves the clips after it, `roll` moves the cut at that edge with the clip against
it, `slip` changes what the clip shows, `slide` moves it between its neighbours, `rate` changes its
speed so the edge moves. `slip` and `slide` take no `edge`. A later edge is a positive `delta`.
Linked sound or picture is trimmed along by the same `delta` in every mode but `roll`, at its own
edge: where the sound ends elsewhere than its picture (a J or an L cut), that cut moves too. After a
roll of the picture, roll the cut between the linked sounds by the same `delta`. `clip.set` with
`item`, `speed` or `reverse` and `edit.delete` take linked clips along as well.

A locked track keeps its clips as they are. `graphics.set`, `effect.apply`, `effect.setParam`,
`effect.remove` and `clip.set` changes to a name, label or enabled state require the named clips' tracks
to be unlocked. `timeline.trim`, `edit.delete`, and `clip.set` with `item`, `speed` or `reverse`, are
refused when the clip or one linked to it is on one, and the refusal says which. `edit.delete` of the
locked track itself is refused while it has a caption, or a clip the call does not name. A move leaves
a linked clip on a locked track behind and names the two in `unsynced`, and `timeline.razor` leaves it
whole and names it in `uncut`. A person locks a track to keep it: unlock it only when that is what they
want.

`insert: true` in `timeline.place` and `timeline.move` opens the film at `start` on the track it puts
the clip on and on every other one that is not locked and has its sync lock on, which each has unless
a person took it off. So it cuts the music there too and leaves silence for the length of what goes
in; the answer's `cut` names each clip it cut on another track, the `rest` of it, and the `start` and
`duration` of what it opened. To keep the music whole, place without `insert`, or lock its track first
(`timeline.setTrack {ids, locked: true}`). A ripple refused over a track is done the same way: lock
the track, run it, unlock it. Clips that go together are deleted in one `edit.delete {ids, ripple:
true}`, which closes up after all of them at once. A gap it cannot close, because a clip that was not
deleted plays through it on another of their tracks, stays: `open` in the answer lists each ({track,
start, duration}).

## Music and its new versions

`audio.detectBeats {id}` answers a music clip's `times` and `bpm`. A file that says the music it was
written with also answers its `sections` ({name, start, duration}), and its beats are exact: place
cuts, titles and markers by them. When the song is written again, import the new file and
`clip.set {ids, item}`: the clips keep their places, lengths, levels and effects and play the new
file from the same source In. `short` in the answer lists the clips the new file is too short for.

`timeline.placeMany` puts a sound on each beat and answers in `placed` where each is and how long, in
the order written; `short` lists the ones whose file ends before the `duration` written, by how much.

`audio.bed {sequence, item, duck: {against: "dialogue"}}` lays music under the film and turns it down
under the voice: under the clips a person marked as dialogue or, where there is none, under every clip
with sound that plays over it. So place the voice first and sound effects after the bed. Its `ducking`
answers the clips it dips `under` and the `times` it is down; with nothing to dip under it is refused.

## Loudness and keys

A clip's loudness is its volume effect's `level` in dB (the recipes write it there too); a track's is
`timeline.setTrack {ids, volume}`. Keys are a whole list, written at once:

```json
film_run {"path": "promo.kfilm", "steps": [
  {"command": "file.import", "params": {"path": "music.wav"}, "as": "music"},
  {"command": "timeline.place", "params": {"item": "$music", "track": "track:4", "start": 0, "duration": 4}, "as": "bed"},
  {"command": "effect.setParam", "params": {"id": "$bed", "effect": 0, "param": "level", "keys": [{"time": 0, "value": -20, "easing": [0.4, 0, 0.6, 1]}, {"time": 2, "value": -6}]}}
]}
```

`effect` is the effect's place in the clip's `effects` as `film_inspect` reads it, from 0 (an audio
clip's volume effect is first). Effects and a title's layers have no ids of their own: a place moves
when an effect or layer before it is added or removed, so read again after such a change. A key's `easing` is the segment to the next key: left out it is
linear, `"hold"` holds, `[x1, 0, x2, 1]` eases (the project stores flat handles, so `y1` is 0 and
`y2` is 1). A key lies within its clip.

## Transitions and titles

`transition.add {to: "clip:9", kind: "crossDissolve"}` fades a clip in from the one before it (or
from nothing); `{from, to}` names the cut between two clips; `{from}` fades out. `effect.list {kind:
"videoTransition"}` lists the kinds. A title's `layers` are back to front: `{kind: "text", text,
fontSize, fontFamily, fillColor, position: [x, y]}` or `{kind: "shape", shape, width, height,
fillColor, position}`. A new shape without a `fillColor` is red.

`graphics.set` takes the whole list: a layer that is not in it is removed, one that is new starts at
the defaults, and a layer the title has already keeps what is left out of it, also what is not read
(the styles of single characters, pins). So to change a title, write the list as it reads with the
one change, or each layer's `kind` and what changes; write a default to set a parameter back to it.
A written layer is the one of the title, of its kind, that has the most of what is written, the
nearest among equals. Titles made of one source graphic change together; when one of them is on a
locked track, the change is refused.

After a cut, a layer may still have animation keys outside the visible clip. To keep the animation,
leave that parameter out or copy it unchanged from `film_inspect` on the same layer. New or edited
keys must lie within the clip.

## Checks

`film_check` lists what is wrong: `film.offline-media`, `film.missing-media` (the file is not in the
workspace), `film.missing-item`, `film.past-media-end`, `film.empty-sequence`, `film.gap`,
`film.disabled-clip` (on an unlocked track its `fix` is `clip.set {ids, enabled: true}`). A `fix` runs as
given. Run it only when it is what the person wants. Every code is on the [checks page](/kits/film/checks/).

The `fix` of a `film.gap` of a frame or two is a `timeline.trim` of the clip before it, or of the
one after it when that one cannot, and moves no other cut. The `fix` of a longer one is a
`timeline.move` of the clips after it, which moves every later cut off the music and titles it was
cut to: the finding says which it is. It has no `fix` when neither clip has the media or the room, or
when it would move the cut of a linked sound that ends elsewhere or change a locked track, and says
so.

## Comments

People's comment threads are not markers. `comment.list` reads them, each with its `anchor` as
`comment.add` takes it (`clip:<n>`, `sequence:<n>`) and the `time` it shows at; `comment.add {anchor, body}`
opens one on clips (`anchor: {ids: ["clip:<n>", "clip:<m>"]}`, one or more clips of one sequence) or at
a time (`anchor: {page: "sequence:<n>", time: 4.5}`, in seconds) and answers its `id`;
`comment.reply {id, body}`, `comment.resolve {id}` and `comment.move {id, anchor}` take the thread's id,
`comment.edit {id, body}` your comment's. `comment.delete {id}` takes a comment's id, or a thread's to
delete it with all of its comments. A comment is written as you, dated now. A thread on clips shows at
the earliest start of those still there and loses its place only when all of them are gone. Resolve a
thread you have dealt with; delete one only when you are asked to.
