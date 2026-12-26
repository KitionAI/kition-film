// Imports are types only, so `node --test` loads this module as it is.
import type { Command } from './gestures'

/**
 * A drag's own merge key: its levels are one undo step, a new drag another; `begun` once its first
 * level went out. `at`: a dragged keyframe's media time in the engine now (each move names where the
 * last one that went out left it; a move dropped for a newer one never got there). `landed`: the
 * engine took one of them, so there is a step to undo.
 */
export type LiveToken = { merge: string; begun: boolean; at?: number; landed?: boolean }

export type LiveDragDeps = {
  /** Runs a command; rejects when it was refused. */
  invoke: (id: string, params: Record<string, unknown>) => Promise<unknown>
  /** The document's turn: a change of another one is dropped. */
  epoch: () => number
}

/** The changes a drag makes while it is held: the latest waits while one is on its way, older ones are dropped. */
export function createLiveDrag(deps: LiveDragDeps) {
  let running: Promise<void> | null = null
  let next: { token: LiveToken; commands: Command[] } | null = null

  const run = async (token: LiveToken, commands: Command[]) => {
    const epoch = deps.epoch()
    for (const [index, command] of commands.entries()) {
      if (deps.epoch() !== epoch) return
      // The drag's first level starts its undo step; the rest join it.
      const params: Record<string, unknown> = { ...command.params, merge: token.merge, begin: index === 0 && !token.begun }
      if (index === 0) token.begun = true
      const keyframe = command.id === 'effect.moveKeyframe'
      if (keyframe && token.at != null) params.mediaTime = token.at
      // A keyframe's merge is the engine's own per keyframe (`merge: true`); `begin` starts the drag's step.
      if (keyframe) params.merge = true
      const moved = await deps.invoke(command.id, params).then(() => true, () => false)
      if (moved) token.landed = true
      if (keyframe && moved && typeof params.to === 'number') token.at = params.to
    }
  }
  const send = (token: LiveToken, commands: Command[]) => {
    if (running) {
      next = { token, commands }
      return
    }
    running = run(token, commands).finally(() => {
      running = null
      const waiting = next
      next = null
      if (waiting) send(waiting.token, waiting.commands)
    })
  }
  return {
    send,
    busy: () => running !== null,
    /**
     * Escape: the change waiting is dropped, and the drag's one undo step is undone once the one on
     * its way is answered. A drag none of whose changes the engine took has no step: the last one is
     * another edit's, and stays.
     */
    takeBack(token: LiveToken) {
      if (!token.begun) return
      next = null
      const epoch = deps.epoch()
      const undo = () => {
        if (deps.epoch() === epoch && token.landed) void deps.invoke('edit.undo', {}).catch(() => undefined)
      }
      if (running) void running.then(undo)
      else undo()
    },
  }
}
