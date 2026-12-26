//! Multi-clip audio placement: `audio_placement_specs` and dynamic audio track allocation.

use kition_film_project::{AudioChannels, ItemId, TrackKind};
use kition_media_source::MediaSource;
use kition_media_time::{FrameRate, Tick, TimeRange};

use serde_json::json;

use crate::Session;
use crate::commands::{AudioPlacementSpec, audio_placement_specs, ensure_audio_tracks};

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn active(s: &Session) -> ItemId {
    s.state.active_sequence.expect("demo session has an active sequence")
}

#[test]
fn specs_always_place_one_clip_on_the_destination() {
    assert_eq!(audio_placement_specs(&[], 1), vec![AudioPlacementSpec { track_offset: 0, audio_stream: 0, source_channels: None }]);
    assert_eq!(audio_placement_specs(&[vec![0, 1]], 1).len(), 1);
}

#[test]
fn specs_put_further_clips_on_the_tracks_below() {
    let specs = audio_placement_specs(&[vec![0], vec![1], vec![2, 3]], 1);
    let got: Vec<(usize, Option<Vec<u16>>)> = specs.into_iter().map(|s| (s.track_offset, s.source_channels)).collect();
    assert_eq!(got, vec![(0, None), (1, Some(vec![1])), (2, Some(vec![2, 3]))]);
}

#[test]
fn specs_are_capped_for_hostile_channel_maps() {
    let clips = vec![vec![0u16]; 100_000];
    assert!(audio_placement_specs(&clips, usize::MAX).len() <= crate::sequence_tools::MAX_TRACKS);
}

#[test]
fn specs_append_container_streams_after_channel_map_clips() {
    let specs = audio_placement_specs(&[vec![1], vec![0]], 3);
    assert_eq!(
        specs.iter().map(|s| (s.track_offset, s.audio_stream, s.source_channels.clone())).collect::<Vec<_>>(),
        vec![(0, 0, None), (1, 0, Some(vec![0])), (2, 1, None), (3, 2, None)]
    );
    assert_eq!(audio_placement_specs(&[], 0).len(), 1);
}

#[test]
fn placing_media_with_two_streams_expands_tracks_and_keeps_stream_indices() {
    let mut s = Session::default();
    let mut p = (*s.project).clone();
    let rate = FrameRate::FPS_24;
    let seq = p.new_sequence("Two streams", Default::default(), 1, 1, None);
    let source = kition_media_source::generators::GeneratorSource::new(kition_media_source::Generator::BarsAndTone, 32, 32, rate, rate.tick_of(24));
    let mut info = source.info().clone();
    info.audio_streams.push(info.audio_streams[0].clone());
    let item = p.add_item(
        "two streams",
        kition_film_project::Label::Iris,
        kition_film_project::ItemKind::Media(kition_film_project::MediaClip {
            media: kition_film_project::MediaRef::Generator(kition_media_source::Generator::BarsAndTone),
            info,
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            identity: None,
        }),
        None,
    );
    let (vdest, adest) = {
        let q = p.sequence(seq).unwrap();
        (q.video_tracks[0].id, q.audio_tracks[0].id)
    };
    s.project = std::sync::Arc::new(p);
    s.state.active_sequence = Some(seq);
    let ids = crate::commands::place_item(
        &mut s,
        item,
        TimeRange::new(Tick::ZERO, rate.tick_of(24)),
        Tick::ZERO,
        Some(vdest),
        Some(adest),
        false,
        "test",
        None,
    )
    .unwrap();
    assert_eq!(ids.len(), 3);
    let q = s.project.sequence(seq).unwrap();
    assert_eq!(q.audio_tracks.len(), 2);
    let (a, b) = (&q.audio_tracks[0].items[0], &q.audio_tracks[1].items[0]);
    assert_eq!((a.audio_stream, b.audio_stream), (0, 1));
    assert_eq!(a.link, b.link);
    assert!(a.link.is_some());
    assert_ne!(a.id, b.id);
    assert_eq!(a.source_in, b.source_in);
    assert_eq!(a.start, b.start);
}

#[test]
fn missing_audio_tracks_are_cloned_from_the_destination() {
    let s = demo();
    let seq = active(&s);
    let mut p = (*s.project).clone();
    let have = p.sequence(seq).map(|q| q.audio_tracks.len()).unwrap_or(0);
    assert!(have >= 1);
    if let Some(t) = p.sequence_mut(seq).and_then(|q| q.audio_tracks.get_mut(0)) {
        t.channels = AudioChannels::Mono;
        t.volume = -3.0;
        t.locked = true;
    }
    let ids = ensure_audio_tracks(&mut p, seq, 0, have + 3, "test").unwrap();
    assert_eq!(ids.len(), have + 3);
    let q = p.sequence(seq).unwrap();
    for t in &q.audio_tracks[have..] {
        assert_eq!(t.kind, TrackKind::Audio);
        assert_eq!(t.channels, AudioChannels::Mono);
        assert_eq!(t.volume, -3.0);
        assert!(t.items.is_empty() && !t.locked);
    }
    let mut unique = ids.clone();
    unique.sort_by_key(|t| t.0);
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "track ids are unique");
    // enough tracks already: nothing is added
    let again = ensure_audio_tracks(&mut p, seq, 0, have + 3, "test").unwrap();
    assert_eq!(again, ids);
}

#[test]
fn hostile_track_counts_are_an_error_not_a_crash() {
    let s = demo();
    let seq = active(&s);
    let mut p = (*s.project).clone();
    assert!(ensure_audio_tracks(&mut p, seq, usize::MAX, usize::MAX, "test").is_err());
    assert!(ensure_audio_tracks(&mut p, seq, 0, 1_000_000, "test").is_err());
    assert!(ensure_audio_tracks(&mut p, ItemId(u64::MAX), 0, 1, "test").is_err());
}

/// A 24 fps sequence with a voice-over of a second on A2 (A1 is empty), and an item of `frames` frames
/// whose file holds two sounds: the session, the voice-over's clip and the item.
fn voiced(frames: f64) -> (Session, kition_film_project::ClipId, ItemId) {
    let mut s = Session::default();
    let rate = FrameRate::FPS_24;
    s.execute("sequence.new", json!({"name": "Voiced", "fps": 24})).unwrap();
    let mut p = (*s.project).clone();
    let source = kition_media_source::generators::GeneratorSource::new(kition_media_source::Generator::BarsAndTone, 32, 32, rate, rate.tick_of(24));
    let mut item = |name: &str, frames: f64, sounds: usize| {
        let mut info = source.info().clone();
        info.duration = Tick((rate.frame_duration().0 as f64 * frames) as i64);
        info.audio_streams = vec![info.audio_streams[0].clone(); sounds];
        let media = kition_film_project::MediaClip {
            media: kition_film_project::MediaRef::Generator(kition_media_source::Generator::BarsAndTone),
            info,
            interpret: Default::default(),
            mark_in: None,
            mark_out: None,
            markers: vec![],
            offline: false,
            proxy: None,
            identity: None,
        };
        p.add_item(name, kition_film_project::Label::Iris, kition_film_project::ItemKind::Media(media), None)
    };
    let (voice, recording) = (item("voice", 24.0, 1), item("recording", frames, 2));
    s.project = std::sync::Arc::new(p);
    let placed = s.execute("timeline.place", json!({"item": voice.0, "track": "A2", "time": 0})).unwrap();
    (s, kition_film_project::ClipId(placed["clips"][0].as_u64().unwrap()), recording)
}

/// The start of every clip on each audio track, in frames.
fn sounds(s: &Session) -> Vec<Vec<i64>> {
    let rate = FrameRate::FPS_24;
    s.active_sequence().unwrap().audio_tracks.iter().map(|t| t.items.iter().map(|i| rate.frame_at(i.start)).collect()).collect()
}

/// A source of several sounds placed on the first tracks with room takes tracks with room for each of
/// them: it never clears what is on the track below the first free one.
#[test]
fn a_source_of_several_sounds_is_placed_where_all_of_them_have_room() {
    let rate = FrameRate::FPS_24;
    let (mut s, voice, recording) = voiced(24.0);
    let placed = s.execute("timeline.place", json!({"item": recording.0, "track": "V1", "audioTrack": "auto", "time": 0})).unwrap();
    assert_eq!(placed["audioTrack"], "A3");
    assert_eq!(sounds(&s), [vec![], vec![0], vec![0], vec![0]]);
    let q = s.active_sequence().unwrap();
    assert_eq!(q.find_item(voice).map(|(_, clip)| (clip.start, clip.duration)), Some((Tick::ZERO, rate.tick_of(24))));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(sounds(&s), [vec![], vec![0], vec![]], "one undo step");

    s.execute("timeline.placeMany", json!({"items": [{"item": recording.0, "time": 0}, {"item": recording.0, "time": rate.tick_of(24).0}]})).unwrap();
    assert_eq!(sounds(&s), [vec![24], vec![0, 24], vec![0], vec![0]], "the second goes where the first tracks are free again");
    assert!(s.active_sequence().unwrap().find_item(voice).is_some());
}

/// The room a clip needs is the whole frames it takes: a sound a little longer than the frames before
/// the next clip still ends with them and goes against it.
#[test]
fn room_is_counted_in_the_frames_a_clip_takes() {
    let (mut s, voice, recording) = voiced(24.3);
    let rate = FrameRate::FPS_24;
    s.execute("timeline.move", json!({"moves": [{"clip": voice.0, "track": "A1", "time": rate.tick_of(24).0}]})).unwrap();
    s.execute("timeline.placeMany", json!({"items": [{"item": recording.0, "time": 0}]})).unwrap();
    assert_eq!(sounds(&s), [vec![0, 24], vec![0], vec![]]);
    assert_eq!(s.active_sequence().unwrap().find_item(voice).map(|(_, clip)| clip.duration), Some(rate.tick_of(24)));
}

/// The sounds of a source placed on a chosen track: the first goes there, over what is there, as asked;
/// each further one goes on the next track below with room for it, or a new one, and clears nothing.
#[test]
fn further_sounds_of_a_source_on_a_chosen_track_clear_nothing_below_it() {
    let rate = FrameRate::FPS_24;
    let (mut s, voice, recording) = voiced(24.0);
    let whole = |s: &Session| {
        let q = s.active_sequence().unwrap();
        q.find_item(voice).map(|(_, clip)| (clip.start, clip.duration)) == Some((Tick::ZERO, rate.tick_of(24)))
    };
    let place = |s: &mut Session, frame: i64| {
        s.execute("timeline.place", json!({"item": recording.0, "track": "V1", "audioTrack": "A1", "time": rate.tick_of(frame).0})).unwrap()
    };
    place(&mut s, 0);
    assert_eq!(sounds(&s), [vec![0], vec![0], vec![0]], "past the voice-over on A2");
    assert!(whole(&s));
    s.execute("edit.undo", json!({})).unwrap();
    place(&mut s, 24);
    assert_eq!(sounds(&s), [vec![24], vec![0, 24], vec![]], "on A2 where it has room");
    s.execute("edit.undo", json!({})).unwrap();

    s.execute("timeline.setTrack", json!({"track": "A3", "locked": true})).unwrap();
    place(&mut s, 12);
    assert_eq!(sounds(&s), [vec![12], vec![0], vec![], vec![12]], "on a new track when none below has room");
    assert!(whole(&s));
    place(&mut s, 0);
    assert_eq!(sounds(&s)[0], [0, 24], "over what the chosen track holds");
    assert!(whole(&s));
}

/// Clips set in a row by Automate to Sequence overlap for their transitions: the further sounds of each
/// stay on the track of those before it, as the first ones do.
#[test]
fn sources_of_several_sounds_in_a_row_keep_to_their_tracks() {
    let rate = FrameRate::FPS_24;
    for method in ["insert", "overwrite"] {
        let (mut s, voice, recording) = voiced(24.0);
        s.execute("timeline.move", json!({"moves": [{"clip": voice.0, "track": "A3", "time": 0}]})).unwrap();
        let row = json!({"items": [recording.0, recording.0], "ordering": "selection", "method": method, "overlap": rate.tick_of(6).0});
        s.execute("playhead.set", json!({"time": 0})).unwrap();
        s.execute("clip.automateToSequence", row).unwrap();
        let after = if method == "insert" { 42 } else { 0 };
        assert_eq!(sounds(&s), [vec![0, 18], vec![0, 18], vec![after]], "{method}");
    }
}
