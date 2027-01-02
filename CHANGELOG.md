# Changelog

## Unreleased

## 0.2.2027010117

- Applying Fade In, Fade Out, Blur In, Blur Out or Mosaic In now uses the first or last second of
  playback on each clip. Reversing a clip used to put the effect at the opposite end, and double
  speed shortened the effect to half a second.
- With Ripple, the speed of several clips, each on a track of its own, that all end together and get longer or
  shorter by the same time changes in one step that moves the later clips once.
- `clip.audioChannels` that sets the source channels of clips in the sequence refuses a `clips` list with
  something else than ids in it, and changes no clip.

## 0.2.2026123007

- A sequence placed as its individual clips overwrites the track you choose only: the clips of its further
  tracks go on the next tracks that have room for them, or on new ones, in the same order and with their
  transitions.
- Automate to Sequence places a row of sequences on tracks with room for the whole row, and its default
  transitions join the sequences of the row where two of them meet. A fade a sequence begins with stays.
  With Insert, the captions that follow sync move with the clips.
- Keys you set on a held clip go where the playhead is, for effects, masks, titles and the clip
  mixer alike, and the effect panel shows the value there. With Hold Filters on they stay at the
  held frame. With the playhead at a clip's end each of them keys its last tick.
- Setting a key on a held clip notices when someone switches Hold Filters meanwhile, and a Clip
  Mixer level notices when someone locks its track.
- A locked track keeps its clips whole: titles, gain, speed, trims, frame hold, names, labels,
  groups and Clip Mixer passes wait until it is unlocked. Replace Fonts, and a new frame size
  that scales Motion, name the locked tracks they would change. A locked caption track keeps its style
  and its captions.
- Make Offline tells an agent that the files stay on disk: they belong to the application.
- Flatten stops, and names the effect, when a camera has an effect that runs through its whole clip
  and only a part of the camera shows.
- Flattening a masked multi-camera clip notices when someone changes the size of a camera's picture
  meanwhile.
- A command that was to write a closed mask path with fewer than three vertices from its call, or would make one
  by an edit or a new keyframe, refuses it; a keyframe move that finds no keyframe writes none. A path
  that an old project has is still copied with its clip or effect and tracked, and turning the animation
  off keeps the path of that moment.
- An agent's insert is refused as out of date when somebody changed a clip on another track that the
  insert would cut in two.
- An agent that moves a card in the Project panel's Freeform view gives both coordinates. A move that
  lacks one is refused, and no card moves.

## 0.2.2026122913

- Changes since 0.2.2026122801.

## 0.2.2026122821

- Deleting a vertex that was added to an animated mask gives the outline of the other keyframes back.
  Keyframes with another number of vertices keep their outline too.
- An agent's move to the next edit or gap is refused as out of date when a track was added or
  deleted meanwhile and no track is chosen.
- An auto-saved copy keeps what a newer version added to the file, as saving does.
- Flatten keeps the timing of effects and masks on a reversed camera. It stops
  if the clip and its camera both change the same fixed effect, if the clip has a mask and
  its camera moves the picture or has a picture of another size, and if an effect runs through the whole clip and the camera shows
  only part of it.
- A trim keeps playing when the file is read again. Undo takes back the whole trim
  and keeps other edits from the file. Opening another sequence ends playback. Several edit
  points each stay where they had come to, also when one of them had reached a limit.
- After you delete a layer that another layer was pinned to, pinning a different
  layer or applying an exported graphics preset no longer moves the surviving
  layer to an unrelated target.
- Kition knows the keys of the shortcut preset you chose, and those you set yourself, and leaves them
  to the editor. It went by the default keys.
- Deleting the active sequence or undoing its creation returns to the last open Timeline tab.
  If no tabs remain, the Timeline stays empty. Previously the next edit could land on a
  sequence whose tab you had closed.
  Switching tabs also drops clip, caption, trim, mask and layer selections from the old
  sequence. Copy no longer empties the clipboard after closing a tab, and editing a caption
  in a simplified copy finds the caption under its own playhead. Temporary calls restore
  the Trim Monitor counters with the original cut. Reopening the current sequence from
  the Project panel, changing the clip selection or following the playhead to another
  title no longer carries over the previous title's layer selection. This also applies
  to temporary calls. Editing another title by ID uses its own default layers unless
  you specify layers. Deleting a layer on an independent title keeps the original
  title's selection. On a linked copy of a source graphic, surviving layers stay
  selected when a sibling is deleted.
  After a script, Undo or Redo, a selected layer follows its ID or, for layers
  without IDs, its unique content and settings. If a change to the stack makes
  the selection ambiguous, the editor drops it. Editing text in place keeps
  the layer selected. When pinning assigns IDs and the layers change order,
  the selection keeps its original order. Previously the same layer could
  appear twice in the selection and the next text edit could land on the wrong layer.
  Undoing a title no longer gives its layer selection to the title below.
  If another editor moves a clip to a different sequence,
  edits by ID still reach it and its old tab drops the selection.
  After a temporary call, undo or redo, a surviving mask stays selected when its neighbours
  move. Removing the selected mask could leave the next one selected and send edits to it.
  Moving or inserting effects keeps the selection on the same effect. Removing the effect
  clears its selection. Even two blurs with identical masks keep their own selections
  when their settings differ. A mask edit naming a different effect must specify its own mask.
  When one blur replaces another in a stack of the same size, the next edit follows a
  uniquely identifiable survivor. Otherwise the selection clears. A reread refuses a
  replacement or a moved selection even when the number of masks stays the same.
- An agent's `edit.delete` of a locked video, audio or caption track is refused while the track has
  a caption, or a clip the call does not name, and the refusal says which. Deleting the clip was
  refused, but deleting its track took the clip along.
- Delete Track and Delete Tracks leave a locked track with clips on it in place. An agent's `edit.delete` does
  too, unless it names every clip on the track.
- Flatten keeps muted and disabled camera tracks silent and carries their volume into clip gain.
  It stops if mute or volume automation is active or the combined gain is out of range.
  It stops too, and names the track, when another clip is where the sound of the next camera would go.
- A frame hold on a sound keeps the same sample when you change speed, play backwards or seek.
- The comments panel shows the time of an unnamed moment. A shared pin opens every thread there.

- Project posters and Timeline thumbnails retry a frame when the browser cannot create its drawing
  surface. If the retry fails, the previous picture stays available and reopening the view can
  load the frame again.

## 0.2.2026122801

- The comment commands are the ones of every kit: `comment.add` and `comment.reply` answer `{id}`, the id of the
  thread or of the comment; `comment.edit` and `comment.delete` take the comment's own id (`comment:…`), the
  latter also a thread's, to delete it whole. An agent can move and delete threads and comments too.
- A comment at a time of a sequence is anchored by `time` (`{page: "sequence:<n>", time}`), as every other time of
  Film is written. A thread on clips shows at the start of the earliest of them.
- File > Export and the parameters an agent reads no longer list HEVC (H.265): Film has no encoder for it, so every
  such export failed.
- Undo leaves a sub-bin where it is among the items of a bin when the undone step has nothing to do with that bin.
  After somebody else had moved something in the bin, the sub-bin went back to its old place. A step that moved an
  item past a sub-bin is undone and done again as it was made.
- A trim being played when an agent edits the project is an undo step of the person who plays it, and the agent's
  edit one of its own. Both were the agent's step: its Undo took the trim back, and the person's could not.
- A trim being played that a host ends with `trim.shuttleStop` or `trim.playAround` is an undo step of the person
  who plays it, as when they end it themselves; it could not be undone. A host that reads the project's version or
  its stored state meanwhile finds it as it was before the trim, which is written once, when it ends: a part that
  was read early was not undone with it. So it is when a colleague's change arrives: the trim goes on upon it.
  When the change took a clip at the edit away, the trim ends, and where it leaves less room, the trim holds; a
  message says how many frames it had been moved. A trim after a drag was undone together with the drag.
- A drag stays one undo step when an agent reads or edits the project meanwhile, or a colleague's change arrives.
  Each cut it in two, so one Undo took back only its last part.
- An AAF or OMF that is saved again while the sounds it carries are written comes in as it was when the import
  began, and an import refused after they were written takes the same files when it is asked for again. Both left
  sound files beside the project that no clip plays.
- A queued export that failed or was cancelled gives back the memory of the pictures it had made, and a finished
  one when it leaves the queue. They stayed in the page's memory for as long as the project was open.
- A clip shorter than half a frame of the sequence it is pasted into takes a whole frame there, and the paste is
  checked against other people's changes of what is in that frame. It was checked against nothing.
- A comment that can no longer be undone, as more than 100 steps came after it, is refused once: Undo then goes on
  with the edits made before it. It stood in the way of every one of them.
- Insert, Paste Insert, a drop or a move that inserts, and Automate to Sequence answer in `cut` which clips and
  captions they cut in two and which go on with the rest, and their descriptions say that an insert opens room on
  every unlocked track with its sync lock on. Only an agent's `timeline.place` and `timeline.move` said so.
- An auto-save, the copy kept for recovery and a project copied with the Project Manager have the project's
  comments, and so has a project made of a selection. They were left out, and an auto-save set to save the project
  too took them out of its file. A copy of some of the sequences has the comments on those only. When the comments
  cannot be read, no auto-save is written without them: the editor says so and tries again.
- A recording with several sounds placed on a track you choose overwrites that track only: its further sounds go
  on the next tracks below that have room for them, or on new ones. They overwrote what was on the tracks below.
- Adding a vertex to make a second Mask Path keyframe moves it smoothly from the original edge.
  The mask used to hold its first shape and jump to the new one at the second keyframe.
  Adding a corner also keeps curved edges intact at the other keyframes, and the outline between two
  of them where the edge is straight on the one and curved on the other.
- Join Through Edits removes the fade-out and fade-in on the cut it heals. They used to play in
  the middle of the joined clip. Fades at the outer edges stay in place.
- Trims, rolls, slides and speed changes keep audio and video fades on the new clip edges. If both
  fades no longer fit, they shorten in proportion. A dissolve that moves with the cut now stops at the
  edges of the two clips it joins, keeping the next shot clear.
- Moving a karaoke caption with `caption.setTimes` now moves its word highlights and WebVTT
  timestamps with it. Changing just the In or Out point keeps the words at their original times.
  Extracting time inside a caption also moves the later word highlights with the audio.
  Repeated frame moves and ripple deletes now keep each word at its offset from the cue.
  Removing 150 one-frame captions at 30 fps could make later words light up 100 ms early.
- Imported TTML and DFXP captions now include the start time of the body and stop when the body or
  enclosing division ends. They could appear early or stay on screen too long, even after export.
  Text with an `end` and a `dur` stops at the earlier of the two, and text without a begin or an end
  takes that of the element around it. It was left out of the import.
- Multi-camera previews now respect the clip's Opacity masks. An untransformed camera angle could
  cover the whole frame even when the mask hid part of it.
- Cross Dissolve and Morph Cut previews now fade out the first clip where the next clip is transparent
  or covers only part of the frame. Lower tracks show through the transition inside a nest too.
- Without a duration, an agent's `timeline.place` refuses a source In at or past the item's end,
  or outside a subclip's range. An empty source range could overwrite a frame or insert one. The
  end of an adjustment layer, a still or a matte without a length is after what is placed of it.
- A locked track now protects titles from an agent's `graphics.set` and clips from changes to
  their names, labels and enabled state through `clip.set`. The disabled clip check offers the
  agent a fix only when the track is unlocked. `effect.remove` leaves the clips of a locked track
  alone too, for an agent and in the editor.
- With Ripple Sequence Markers on, Q and W now remove markers in the trimmed range and move
  later markers with the clips. Undo restores the markers and clips together.
- Mark Clip and Mark Selection clear earlier video and audio split points on the sequence.
  Go to Split could still take the playhead outside the newly marked range.
- Insert and Overwrite from the Source monitor now start at the sequence In point or playhead when only
  picture or sound is placed. Split points on the unused channel could move the cut and advance the
  playhead beyond the clip.
- Synchronize keeps its offset in sequence time. A 12-frame delay used to become 6 frames
  on a clip at double speed or 24 frames at half speed.
- An MP4 or MOV export with AAC audio ends at the requested sample. Padding in the last audio packet
  could extend the soundtrack past the picture. At 23.976 and 29.97 fps up to a millisecond of sound
  was missing at the end.
- Undoing more than 100 steps keeps a project's comments and its document id: the next save wrote a new
  document without them. An undo that could only go back past somebody else's later change is refused, and so
  is the undo of a comment once more than 100 steps came after it: the message says to delete the comment itself.
- When an open project's file changes on disk and is read again, its comments come with it. The project kept
  the ones it had, and its next save took the new ones out of the file.
- Replace With Clip from the Source monitor with Match Frame lines up the chosen frame on a reversed clip.
  It refuses a match that would need media before a trim-restricted subclip starts.
  It counted from the wrong end and could refuse a match even at the last frame.
- Inserting a clip at a cut or inside a transition removes the transition it interrupts. The old
  dissolve could hide the inserted frames and a crossfade could play over the new gap.
- A video transition with all its clips disabled leaves lower tracks visible. A dip could still cover them
  with a solid colour. It no longer hides a second transition over the same frames, nor silences a second
  audio fade.
- A recording with several sounds, or a sequence that edits in as its clips, placed without a track named goes
  where all of its tracks have room. Only the first track was looked at, and the others overwrote what was on
  the tracks after it.
- An agent's `timeline.place` that needs new audio tracks is refused when somebody changed the track they copy
  (its volume, pan, effects or channels) after the agent read the project. The new tracks took the change over.
- An agent's insert at a cut is refused when somebody changed the transition on that cut after the agent read
  the project. The insert takes the transition away, and the change went with it.
- An agent's `timeline.place` without `sourceIn` starts at the item's own start. It started at the In point a
  person had marked on the item, which an agent does not see. Without `duration` it goes to the item's end,
  past a marked Out point too.
- Reversed audio starts on the last selected sample. Slowing a clip keeps sound from outside the cut out
  of the mix, and playback and export use the same samples even when they read in different block sizes.
  At normal speed a clip starting between audio samples, as at 29.97 fps, no longer plays the sample
  before the In and cuts off the last selected sample.
- The sounds an AAF or OMF carries are written beside the project when it is imported. They were kept in
  memory only, so the clips were offline once the project was opened again. Where they cannot be written, as
  for a script's `file.importAaf`, or are not the ones the document has by then, it is not imported and the
  message says why and what to do.
- Trimming a reversed clip stops at the correct end of its media, including on a restricted subclip.
  Rolling or sliding a cut keeps the surviving frames of reversed clips in place.
- Render Audio picks up changes to the sound of a nested sequence. Playing the parent could still
  use an old preview and play a track that had been muted inside the nest.
- Moving a clip or nested sequence past a mute or fade now plays the mix at its new position.
  Render Audio could reuse the earlier sound even when mixer automation made it silent.
  A rendered preview is also made again after the channels of the Mix change, after a clip with a keyed
  level moves by a frame, and after the media of a subclip deep in nested sequences is replaced.
- A disabled clip stays silent through fades and crossfades. Its sound could come back for the duration
  of the transition.
- An import counts captions files and cuts, and names what it had to leave out of them.
- A file over 1 GB dropped on the editor is refused with a message that names File > Import, which reads the
  file where it is. A dropped file is passed on whole, and a long recording filled the page's memory.
- An export of numbered pictures that would not fit in the editor's memory is refused, uncompressed ones
  before the first is drawn, with what to choose instead, asked for at once or through the export queue. It
  took the page down.
- One picture exported as a file (`film_export`) at a higher frame rate than its sequence's is one picture. It
  was two, and the export was refused.
- A custom export span in frames or timecodes is read at the rate and in the drop-frame counting of the
  sequence that is exported. It was read at the open sequence's.
- Closing gaps in Simplify Sequence moves karaoke highlights with their captions. The words in the copy
  kept lighting up at their original times.
- The caption file beside an export of part of a sequence has no captions from after that part, and a caption
  that crosses its start or its end is cut there. One that crossed the end lasted longer than the movie. A
  caption whose start and end are then the same millisecond after rounding is left out. The word timestamps
  in a caption are moved with it; they kept the times of the whole sequence.
- An AAF or OMF export carries the sound stream each clip plays; it always took the first of the file. With
  linked sound, which cannot name a stream, a clip on another one is refused with what to choose. A sound
  with a damaged number of channels is refused before memory is taken for it.
- Consolidate Duplicates leaves offline files alone. Two of them with the default file name were made one.
- Flattening a multi-camera clip keeps the same frames from a reversed camera. It also keeps Motion
  in time when the camera holds a frame with Hold Filters off.
- Cut and Paste, and Copy and Paste, keep the transitions between the clips and the fades at their free ends.
  One too short for a frame of the sequence it is pasted into keeps one frame there.
- A matte, bars, leader or offline picture has the frame size limits of a sequence. One of 100000 x 100000 pixels
  could be made, and the editor ran out of memory when it was drawn. A project that has a larger one opens as
  before, and it is drawn at a size that fits.
- A razor cut or a trim at the start of a held picture keeps its effects in time. Motion used to
  restart at the cut with Hold Filters off.
- Playback asks for the sample rate at each start. After another sequence was opened, or its sample rate
  changed, the sound played at the wrong pitch until the editor was opened again.
- A host's steps through the tools (`origin: "system"`) take the parameters and ids `film_commands` lists, on a file
  that is open too, and answer the same ids. The kit read them as its editor's own calls and refused what the guide
  shows, such as `timeline.place`.
- The summary of a project says what is in it (`2 sequences, 14 clips, 32.5 s`, or `empty`). It was the size of the
  picture.
- `audio.voiceover.start` is refused where there is no audio input. It recorded a made-up signal of clicks and a tone,
  put it on the timeline and answered success.
- What a host changes in an open project is no undo step: Undo takes back the person's own last step and Redo stays,
  and the host's change is kept. Undo took back the host's change, and what the person had undone was lost. A
  host's call that only reads, or is refused, leaves the trim the person is playing alone; it ended the trim.
- An item someone else moved within its bin stays there when you undo something of your own. Undo put the bin back in
  the order it had before.
- A project undone back to what was saved has nothing unsaved. It stayed unsaved, and after a run of an agent that
  failed the project was read from its file again, which lost the undo steps of the runs before.
- `NOTICE` names the sound decoders the kit is built with. It named two that were gone and left out three.
- A slowed clip using Frame Sampling repeats the last selected frame through the end of the cut.
  Some MP4 files showed the first frame of the next shot in both preview and export.
- Ripple Delete, Close Gap and ripple trims keep later captions and their word timestamps in
  sync with the picture. A caption on a sync-locked track blocks closing time it occupies.
- Disabling an audio track with `timeline.setTrack` now silences it in previews and exports,
  including its pre-fader sends. A disabled track could still be heard in WAV and MP4 files.
  Render Audio also picks up clip edits heard through a pre-fader send, a solo-safe
  submix or mute automation. It could keep playing the previous mix.
- Muting a track now keeps its clips from triggering ducking when the mixer silences the track.
  A muted dialogue track no longer stops `audio.bed` from finding an untyped voice on another track.
  Generating ducking while the music is soloed finds its triggers. It cleared the keyframes.
- An agent can remove an effect from a freshly inspected clip. If someone edits the effects
  after inspection, the removal reports a conflict and preserves that edit.
- Editing the text on either half of a split title with `graphics.set` now preserves the
  original animation when its keys are returned unchanged from `film_inspect`.
- Deleting clips and captions together with ripple closes their time once. Later captions moved twice, and
  with several captions some moved by the wrong amount. A ripple that a caption blocks names the caption's
  track; the message named no track.
- `caption.set` with words and a start or duration keeps the word timestamps as given. It shifted them again.
- Several cuts inside one caption take exactly their own time from its word timestamps, and a word on the end of
  a caption stays on it.
- Close Gap on a locked track is refused. It left the clips and moved the captions.
- A trim of several edit points happens at all of them or at none. When the second was refused, the first one
  stayed trimmed and Undo did not know it.
- Sliding a clip moves its linked clips by one amount. The sound could stop at a limit the picture did not have.
- Trimming, rolling or cutting a held clip can no longer give it a time that cannot be stored, which made the
  project impossible to save. A held clip can be lengthened to the left past the start of its media, and once
  released it plays from inside its media. A slow reversed clip keeps its last frame through a roll.
- The Timeline marks the exhausted end of a reversed clip on the side where a trim stops. It marked the other end.
- A dissolve goes when a trim or a speed change separates its clips; it played over the gap. Two dissolves
  on a clip that got shorter share its time in whole frames, and each keeps at least one.
- Join Through Edits keeps the dissolve to the next clip. Joining the clip before it deleted it.
- An agent's insert is refused when somebody changed a transition on another track that the insert would
  delete, after the agent read the project.
- A cut, a frame hold or a reversed start inside a source frame shows that frame. Some MP4 files showed the
  next one, in retimed nested sequences too. Frame Blending on a reversed clip blends towards the frame it
  plays next and no longer mixes in a frame outside the cut.
- Sound plays on over a through edit that falls between two samples; one sample was lost or repeated. A fast
  reversed clip starts on the last sample before its Out.
- Replace With Clip with Match Frame keeps a reversed picture and its linked sound together. It refuses a
  match that would need media after a trim-restricted subclip ends.
- Synchronize lines up reversed clips by the edge, marker or timecode they show, and faster clips by their
  timecode. A clip keeps its fades at its new place.
- Insert and Overwrite of a sequence as its clips ignore the split points of a sound channel with nothing in the
  copied range. An overwrite shorter than a frame of the sequence moves the playhead one frame on.
- Mark Selection without a clip of the open sequence is refused. It stored a range that ends before it starts.
- An agent's `graphics.set` changes only what it names. A layer the title has keeps what is left out of it,
  the styles of single characters and its pin. They were lost, and a white shape came back red. The other
  titles of the same source graphic change with it, as in the editor. They kept the old layers.
  `film_inspect` always gives a shape's fill, so a white one read and added again with `graphics.add` is white.
- Generate Ducking leaves a clip over which no dialogue is heard as it is, with the level keyframes written by
  hand, and its answer says that no trigger sound was found. It cleared them. Of several clips, each is ducked
  or left for itself.
- Synchronize refuses to put a clip over the reference clip on the same track, and says which clip and track.
  It cut the reference or replaced it. With an offset that keeps the two apart it works as before.
- A locked track keeps the effects of its clips. Applying, changing, keyframing, resetting and turning off
  an effect, masks, colour, presets, pasted attributes, Fit to Frame, clip volume and Audio Mixing are refused
  there, for an agent and in the editor. Only removing and reordering an effect were.

## 0.2.2026122601

- The editor reads the fonts a project's titles and captions are set in and no others: a title in English loads
  0.4 MB. Every project loaded 8.9 MB of them, Chinese and Korean included.
- A title or a caption is drawn in a font installed on the computer when it names one: the kit asks its host for the
  families a project uses, and the font menu offers what the host has. It was drawn in Inter.
- An agent hides, locks and names a caption track with `timeline.setTrack` (`enabled`, `locked`, `name`), as it
  does any other track, and `film_inspect` says whether one is shown and locked. It was refused, so the only way
  to take a track's words out of the picture was to delete it. A caption on a locked track is refused with how to
  unlock it.
- `film_export` finishes a movie larger than about 48 MB. The movie was one message of more than the Kit
  Protocol's 64 MiB, which the host drops unread, and the export never answered. Files of more than 32 MB are
  handed over in chunks (`file.takeOutput`).

## 0.2.8

- An agent's `comment.list` names a thread's place as every other command does: the clips of its
  `anchor` as `clip:<n>`, the sequence as `sequence:<n>` (in `anchor.page` and `sequence`, and as
  the `sequence` it takes), and `time` in seconds, so an anchor read is one `comment.add` takes. It
  gave the project's internal ids, a bare number and ticks (`clips` and `clip` still give the clips'
  numbers). The comment commands mark what a call has to give (`anchor` and `body` of `comment.add`,
  `id` of `comment.resolve` and the like), and `comment.resolve` answers `{}`.
- An agent's run with `basis` works on a project that is open in an editor. The editor's page answered
  what a step depends on by the editor's own ids, and `sequence.settings`, `marker.add`,
  `timeline.place` and others were refused as an internal error.
- `audio.bed` with `duck` turns the music down under the voice in the exported sound. It ducked only
  under clips marked as dialogue, which an agent has no command for, so its music stayed at full
  level and the answer did not say so. Where no clip over the music is marked, it now ducks under
  every clip that sounds while it plays; the answer's `ducking` names what it dips `under` and the
  `times`, and with nothing to duck under the bed is refused with the reason.
- A video nothing here can decode, such as VP8 in a WebM, is refused on import and as the file an item
  is linked to, naming the codec and what to save it as. It was imported and its picture was black.
- An agent's `edit.delete` refuses a clip that is not there, and one that is on a locked track or
  linked to one there; both answered success and deleted nothing. With `ripple`, `open` in the answer
  lists the gaps that stay. `timeline.razor` refuses what is locked, and names in `uncut` a linked
  clip it left whole on a locked track.
- A title in Korean is drawn in NanumGothic when its font has no Korean; it showed as boxes. The
  executable has the two fonts the editor gives its engine, so what an agent exports or previews
  draws Korean, Chinese and Japanese as the editor does.
- `kit.json` claims conformance level `agent-ready`: the expected previews in `conformance/expected/` are
  the ones `film_inspect` answers, contact sheets of the whole sequence.
- `film_check` and `film_inspect` tell a stored value the schema does not allow (`film.invalid-value`), and
  a tool call with an argument the tool does not have is refused.
- When someone else deletes the title you are editing, you are always told. Nothing was said when
  your typing reached the engine after their delete, and the notice could come before the change it
  is about, where a host that shows one line lost it.
- What an agent writes with a start and a duration (`timeline.place`, `graphics.add`, `caption.add`,
  `caption.set`, `marker.add`, `marker.edit`, `timeline.placeMany`) ends on the frame nearest its
  end: shots placed from beat to beat touch in frames as they do in seconds. The length was rounded
  on its own, which left a black frame between some of them or had one cover a frame of the last. A
  time halfway between two frames is on the earlier one, and a length that covers no frame is
  refused.
- The fix an agent gets for a `film.gap` of a frame or two ends the clip before it later, or starts
  the one after it earlier when that cannot, and leaves every other cut where it is; it moved all
  later clips. A longer gap is still closed by moving them, and the finding says what its fix moves.
  No fix changes a locked track: where only that would close the gap, the finding says which it is.
- `timeline.place` and `timeline.move` with `insert: true` answer in `cut` the clips on other tracks
  the insert cut in two, such as the music, and the time it opened in them, and their descriptions
  say which tracks it opens and how to keep one whole. `unsynced` names the linked clips an insert or
  a move took apart, as when the sound is on a locked track.
- A clip an agent moves to another track at the time it has, with `insert: true`, keeps its linked
  sound under it. The room the insert opened pushed the sound away.
- An agent's `timeline.trim`, and `clip.set` with an item, a speed or `reverse`, change the linked
  clips too whatever Linked Selection the person has set in the editor, and are refused when one of
  them is on a locked track, which stays as it is. A name, a label or `enabled` changes the clip
  named alone, and is not refused for what someone else did to the clip linked to it.
- `edit.delete` with `ripple` closes up after all the clips it names at once: a picture and a sound
  that are not linked can go together. The first was refused because the second was in its way.
- `timeline.placeMany` answers in `placed` where each sound is and how long, and in `short` the ones
  that end before the `duration` written; `caption.add` answers the length the caption has, which
  ends where the next one starts.
- The description of `timeline.trim` says that a roll moves the cut on its own track alone and
  leaves linked sound where it is, as the editor's Rolling Edit does.
- A ripple refused because of a clip on another track tells an agent to lock that track, by its id,
  and run it again; it named the track's sync lock, which an agent has no command for.
- `effect.list {effect}` answers an agent the effect of that id (`gaussianBlur` answered an empty
  list) and refuses one there is none of, naming the ids there are.
- A sound file that says the music it was written with (its tempos, meters and sections, as Kition
  writes them into a WAV file) is not analysed for beats: `audio.detectBeats` and snapping to beats
  use the written beats exactly, and the command answers the `sections` too.
- `clip.set {ids, item}` has clips play another item, for an agent as well: a new version of a song
  takes the old one's place and the clips keep their places, lengths, levels, effects and the
  channels they play, with the clips linked to them; when one of these cannot play it, nothing
  changes. The answer's `short` names the clips the item is too short for.
- `audio.detectBeats` answers the tempo a clip has at its speed: twice the speed is twice the tempo.
  It was divided by the speed instead.
- An agent reads a subclip with the picture and the sound of its parent, and one it places on a video
  track puts its sound on a free audio track. It was read as a picture alone, and its sound overwrote
  what was on the first audio track.
- `film_inspect` with `preview: true` draws at the `scale` asked for up to 4096 pixels on the longer
  side; without `maxSize` it was cut down to 1024, so `scale: 2` was not twice `scale: 1`. The gaps
  of a contact sheet scale with it.
- A diagnostic of `film_check` names its clip or sequence in `target.objectId` (`clip:<n>`,
  `sequence:<n>`), beside `path`, and `file.render` takes that id.
- A `.kfilm` whose `content.json` holds a host's snapshot (the content with its `version`) is
  refused as `damaged`; it was taken for the file's content.
- A file is read in the current stored form only: a frame rate or a pixel aspect ratio stored as
  `{num, den}`, an item's `created`, safe areas in percent and a graphic's `template` are no longer
  read (a frame rate `{num, den}` is refused with an error naming `numerator`).
- A clip on a locked track is not moved, alone or with the clips it is selected with; it can still
  be copied. Escape during a drag undoes only what the drag changed.
- OpenTimelineIO: another kit reads which tracks are muted and which of a clip's fixed effects are
  off, and film reads the same from another kit's document. An effect that is off is no longer
  written as one that applies in Final Cut Pro XML, AAF and OMF.

## 0.2.7

## 0.2.6

- Reusable graphics are graphics presets in every name: the commands `graphics.preset.*`
  (`graphics.preset.delete` deletes a user preset), the parameter and readout member `preset`, the
  stored `GraphicMeta.graphicPreset` with the type `GraphicControl` (format version still 1, no
  reader for the earlier name), the preference `guides.presets` and the editor's
  `view.guidePresets.*`. The kit's own project library is removed (the host keeps document
  templates), and so is File ▸ Export's second entry for exporting a graphics preset.

- Comments follow the one permission rule by the person's role (KitCommon CM-C12): the editor sets
  the role (`setCommentRole`); one who may edit deletes and moves any comment or thread, one who may
  only comment only their own comments and a thread whose every comment is theirs, one who may only
  view changes nothing. `comment.move` and `comment.delete` take `author` like `comment.edit`.
- A comment keeps the people its text mentions (`mentions`, `kdm.CommentMentions`, KitCommon
  CM-C13): `comment.add`, `comment.reply` and `comment.edit` take and check them, `comment.list`
  gives them back, and the `Comment` type declares the field.
- The engine reconciles the comments part the host stored (`reconcileComments`, Kit UI protocol
  UI-R8): a `.kfilm` holds its comments, so the part is a mirror and only gives back the authors'
  and mentioned people's user ids, by comment id, as one `system` change labelled `comments`.

## 0.2.5

- Changes since 0.2.4.

## 0.2.4

- Changes since 0.2.3.

## 0.2.3

- Comment navigation resolves the current anchor and cycles through open threads with a surviving location.
- The manifest declares KHP 202612. The document format is unchanged.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.
- Project files follow kition-sdk's document rules (`KitModel` M25 to M30, `KitLinks` LR-S1): the
  `.kfilm` is kition-sdk's Kition document file; it holds no bytes (a LUT's text is an asset
  reference, and a package carries the bytes as `assets/<sha256>`); a media file and its proxy are
  stored links; every stored value has lower camelCase names and words, a `kind` on every value of
  several shapes and no `null`; a mask's opacity is stored as a fraction. Projects written before
  do not open.
- View state: the host keeps `{ v: 1, page, view }`: `page` is the sequence shown
  (`sequence:<id>`, the name every kit gives the page shown), written at once when another sequence
  is shown, a second after zoom and scroll rest, when the page goes away and after each save.
- Co-editing: a drag's later steps confirm its leases with the host before they write (a lease that
  expired while the connection was down is asked for again; refused, nothing is written), and an
  edit whose scopes the engine cannot name is refused with a notice (an agent's step takes the whole
  document instead).
- The frame and menus follow the kit frame redesign (F-UI1..8): every menu row has an icon and the
  rows of a menu (and of each submenu) differ, but for the submenus that pick one value of a list;
  Edit's Duplicate reads 创建副本 in Chinese; File's own New ▸ is New Item ▸ beside the host's New,
  and Film's own exports are rows of their own (Export Selection as Kition Film Project…, Export
  Captions…, Export Motion Graphics Template…), so File has one Export ▸; an edit saves itself
  (not in a read-only project); the status bar no longer shows open, render and playback timings.
- One export command: `file.export {format, path?, …}` writes every format the kit exports (mp4,
  mov, mxf, png, tif, bmp, gif, wav, aif, edl, xml, fcpxml, otio, aaf, omf, ale) and refuses a
  parameter of another format. It replaces `file.exportMedia`, `file.exportInterchange`,
  `file.exportEdl`, `file.exportFcp7Xml`, `file.exportFcpxml`, `file.exportOtio`,
  `file.exportAaf`, `file.exportOmf` and `file.exportAle`; AAF and OMF's `audio` is `audioMedia`,
  the log's `items` is `ids`, and a movie's encoder is `codec`. `kit.json` `exports` lists the
  sixteen formats.
- KitCommon 1.0 (`kit.json` `"common": "1.0"`): `file.export`'s time span is `timeSpan` (it was
  `range`; also in `export.resolve` and `export.queue.add`, whose several spans are `timeSpans`),
  each parameter's description names its formats (`Formats: mp4, mov, mxf.`), and in the web kit a
  call without `path` is named after the document and answers its files as outputs (a media export
  through `exportStep`, stopped by `exportCancel`, which replaces the extra `cancelJob`);
  `file.saveCopy` answers its file as an output too. `export.quick` is gone: File ▸ Export… keeps
  the last values. New `file.properties` (the project's facts). Edit ▸ Find… and Find Next are
  `project.find` and `project.findNext` (they search the project's items, not text).
- The editor uses the SDK's export dialog (File ▸ Export…, the top bar's export button, Cmd+Shift+E)
  with every format, the sequence to export and each format's options; the app bar's one-press
  Export MP4, the Home tab's Export Media and Film's own Export dialog are gone. The File menu
  follows CM-S1 (Import…, Save a Copy…, Export…, Film's own rows, Properties…). Focus and Single
  line went with the SDK's display modes.
- The editor has no row of its own under the frame's top bar, so the workspace gains its height:
  the workspace menu and Search moved into the top bar; the always-disabled Import and Export
  modes, the Edit mode tab, the Progress button and the Volume button (it only pointed to the
  Audio Track Mixer) are gone. No bar shows the project's name or an edited mark.

## 0.1.0

The first public version of Kition Film.
