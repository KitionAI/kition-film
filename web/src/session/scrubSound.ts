// Imports are types only, so `node --test` loads this module as it is.
import type { AudioContextLike } from '../audio.ts'

/** How long one grain sounds, how it fades at its ends, and how long the output stays open after the last (seconds). */
export const GRAIN_SECONDS = 0.08
export const FADE_SECONDS = 0.004
const LINGER_SECONDS = 0.25
/** The rate the engine's `itemAudio` answers in, whatever the sequence's. */
const ITEM_RATE = 48_000

/** Whose sound: the sequence's mix, or a project item's own (the Source monitor's). */
export type ScrubFeed = { kind: 'program' } | { kind: 'source'; item: number }

export type ScrubSoundDeps = {
  /** An engine extra (`audioRate`, `audio`, `itemAudio`); rejects without a document. */
  invoke: (name: string, ...args: unknown[]) => Promise<unknown>
  /** Whether Settings ▸ Audio plays sound while scrubbing (Shift+S). */
  enabled: () => Promise<boolean>
  /** A clock plays: its sound has the output, and the engine's time. */
  playing: () => boolean
  /** Makes the context (a real `AudioContext` by default): inside the press that began the scrub, as WebKit asks. */
  context?: () => AudioContextLike
}

/** Where the frame at `seconds` starts: a pointer that moves within a frame is still at the same place. */
export const frameStart = (seconds: number, frame: number) => (frame > 0 ? Math.floor(seconds / frame + 1e-6) * frame : seconds)

/** `samples` (interleaved stereo) faded in at its start and out at its end, so a grain begins and ends without a click. */
export function fadeGrain(samples: Float32Array, rate: number, fade = FADE_SECONDS) {
  const frames = Math.floor(samples.length / 2)
  const ramp = Math.max(1, Math.round(fade * rate))
  for (let index = 0; index < frames; index += 1) {
    const gain = Math.min(1, index / ramp, (frames - 1 - index) / ramp)
    if (gain >= 1) continue
    samples[index * 2] *= gain
    samples[index * 2 + 1] *= gain
  }
  return samples
}

/**
 * What a scrub sounds like: a short grain of the sound where the playhead has got to, each time it
 * moves with the button held. The engine mixes them on the worker that also decodes the pictures,
 * so one is asked for at a time and only the newest place waits: the ones the pointer has left are
 * never mixed, and between two grains the pictures have their turn. Nothing sounds while a clock
 * plays, with the preference off, or after the scrub was dropped.
 */
export function createScrubSound(deps: ScrubSoundDeps) {
  let context: AudioContextLike | null = null
  let wanted: { feed: ScrubFeed; seconds: number } | null = null
  let last: { key: string; seconds: number } | null = null
  let mixing = false
  let generation = 0
  let closing: ReturnType<typeof setTimeout> | null = null
  let sounding: { node: AudioBufferSourceNode; gain: GainNode } | null = null

  const keepOpen = () => {
    if (closing != null) clearTimeout(closing)
    closing = null
    if (!context) return
    if (context.state !== 'running') void context.resume().catch(() => undefined)
  }
  const letGo = () => {
    if (closing != null) clearTimeout(closing)
    closing = setTimeout(() => {
      closing = null
      if (context?.state === 'running') void context.suspend().catch(() => undefined)
    }, LINGER_SECONDS * 1000)
  }
  /** The grain sounding now gives way to the next, faded out rather than cut. */
  const hush = () => {
    const now = sounding
    sounding = null
    if (!now || !context) return
    try {
      now.gain.gain.setTargetAtTime(0, context.currentTime, FADE_SECONDS / 3)
      now.node.stop(context.currentTime + FADE_SECONDS)
    } catch {
      // It has ended.
    }
  }
  const play = (samples: Float32Array, at: number) => {
    const frames = Math.floor(samples.length / 2)
    if (!context || !frames) return
    fadeGrain(samples, at)
    const buffer = context.createBuffer(2, frames, at)
    const left = buffer.getChannelData(0)
    const right = buffer.getChannelData(1)
    for (let index = 0; index < frames; index += 1) {
      left[index] = samples[index * 2]
      right[index] = samples[index * 2 + 1]
    }
    hush()
    const node = context.createBufferSource()
    const gain = context.createGain()
    node.buffer = buffer
    node.connect(gain)
    gain.connect(context.destination)
    const mine = { node, gain }
    node.onended = () => {
      node.disconnect()
      gain.disconnect()
      if (sounding === mine) sounding = null
    }
    sounding = mine
    node.start(context.currentTime)
  }
  const pump = async () => {
    if (mixing) return
    mixing = true
    try {
      while (wanted) {
        const { feed, seconds } = wanted
        wanted = null
        const mine = generation
        // Read each time: Shift+S works in the middle of a scrub.
        if (!(await deps.enabled().catch(() => false)) || mine !== generation || deps.playing()) continue
        // The pointer has gone on meanwhile: its new place is the one to hear.
        if (wanted) continue
        // An item's own sound comes at 48 kHz; the mix at the rate of the sequence open now.
        const hz = feed.kind === 'source' ? ITEM_RATE : await deps.invoke('audioRate').then(Number, () => ITEM_RATE)
        const frames = Math.max(1, Math.round(GRAIN_SECONDS * hz))
        const samples = (await (feed.kind === 'program' ? deps.invoke('audio', seconds, frames) : deps.invoke('itemAudio', feed.item, seconds, frames)).catch(() => null)) as Float32Array | null
        if (samples && mine === generation && !deps.playing()) play(samples, hz)
      }
    } finally {
      mixing = false
    }
  }
  const open = () => {
    if (deps.playing()) return
    try {
      context ??= (deps.context ?? (() => new AudioContext()))()
    } catch {
      // No sound output: the scrub is silent.
      return
    }
    keepOpen()
  }
  return {
    /** The press that begins a scrub: the output is made or woken here, inside the gesture. Nothing sounds yet. */
    begin: open,
    /** The playhead moved to `seconds` with the button held. */
    move(seconds: number, feed: ScrubFeed = { kind: 'program' }) {
      const key = feed.kind === 'program' ? 'program' : `source:${feed.item}`
      if (last?.key === key && last.seconds === seconds) return
      last = { key, seconds }
      // The press may have been what stopped a clock: its sound is let go only then.
      open()
      if (!context || deps.playing()) return
      wanted = { feed, seconds: Math.max(0, seconds) }
      void pump()
    },
    /** The release: the grain on its way is still heard, then the output rests. */
    end() {
      last = null
      letGo()
    },
    /** The scrub was dropped, or something else plays: silence now. */
    stop() {
      last = null
      wanted = null
      generation += 1
      hush()
      letGo()
    },
    dispose() {
      this.stop()
      if (closing != null) clearTimeout(closing)
      closing = null
      void context?.close().catch(() => undefined)
      context = null
    },
  }
}

export type ScrubSound = ReturnType<typeof createScrubSound>
