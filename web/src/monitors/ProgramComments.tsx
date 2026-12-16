import { useMemo, useSyncExternalStore } from 'react'
import type { FilmInfo } from '../film'
import { commentClips, commentPins, showsAt } from '../comments'
import { CommentMark } from '../CommentMark'
import type { MonitorClock } from './Monitor'

/**
 * The comment threads at the playhead, as pins at the Program monitor's top right (H5): a thread
 * on clips while the playhead is inside one of them, a moment's near its time (comments.ts
 * `showsAt`). Pressing one shows the thread beside it and goes to its place, as on the Timeline.
 */
export function ProgramComments({ film, clock }: { film: FilmInfo; clock: MonitorClock }) {
  const pins = useSyncExternalStore(commentPins.subscribe, commentPins.get)
  const byClip = useSyncExternalStore(commentClips.subscribe, commentClips.get)
  const ticks = useSyncExternalStore(clock.subscribe, clock.get)
  const spans = useMemo(() => {
    const out = new Map<number, { start: number; end: number }>()
    for (const track of film.tracks) for (const clip of track.clips) out.set(clip.id, { start: clip.start, end: clip.start + clip.duration })
    return out
  }, [film.tracks])
  const clipsOf = useMemo(() => {
    const out = new Map<string, number[]>()
    for (const [clip, threads] of byClip) for (const thread of threads) out.set(thread, [...(out.get(thread) ?? []), clip])
    return out
  }, [byClip])
  const seconds = ticks / Math.max(1, film.ticksPerSecond)
  const shown = pins.filter((pin) => showsAt({ seconds: pin.seconds, clips: clipsOf.get(pin.id) ?? [] }, seconds, (clip) => spans.get(clip) ?? null))
  if (!shown.length) return null
  return (
    <span className="film-program-comments" data-testid="film-program-comments">
      {shown.map((pin) => (
        <CommentMark key={pin.id} thread={pin.id} testId={`film-program-comment-${pin.id}`} side="right" align="start" onPress={() => commentPins.press(pin)} />
      ))}
    </span>
  )
}
