import { useCallback, useEffect, useMemo, useRef } from 'react'
import { kitLeases, withObjectLease, type HostConnection, type KitEngine, type KitLease, type KitLeases } from '@kition/base/editor'
import { KitRpcError } from '@kition/base/protocol'
import { localEdits } from './textField.ts'

/**
 * Film's leases (`docs/architecture.md`, Co-editing). The engine names the scopes a command needs
 * (`leaseScopes`: it runs the command on a scratch copy and compares), as One's JSON scope
 * strings: `{"type":"object","page":"track:3","id":"clip:7"}` for a clip, `{"type":"page","page":
 * "track:3"}` for a track whose clips an edit displaces. A command's scopes travel as one compound
 * key (a JSON array) through the SDK's `withObjectLease`; `installFilmLeases` splits it into one host
 * grant per scope and refuses it when another person holds a colliding one, with containers
 * (`leaseParents`: a clip's track, a track's sequence, an item's bin) compared as One compares a
 * page with the objects on it.
 */

export type Scope = { type: 'page'; page: string } | { type: 'object'; page: string; id: string }
/** `{child: [container]}`, as the engine's `leaseParents` answers it. */
export type Parents = Record<string, readonly string[]>

export function parseScope(key: string): Scope | null {
  if (!key.startsWith('{')) return null
  try {
    const s = JSON.parse(key) as Partial<Scope> & { id?: unknown }
    if (typeof s.page !== 'string') return null
    if (s.type === 'page') return { type: 'page', page: s.page }
    if (s.type === 'object' && typeof s.id === 'string') return { type: 'object', page: s.page, id: s.id }
  } catch {
    // Another kit's or the host's opaque scope.
  }
  return null
}

/** `id` and everything that contains it. */
function chain(id: string, parents: Parents, into: Set<string>) {
  const queue = [id]
  while (queue.length) {
    const next = queue.pop()!
    if (into.has(next)) continue
    into.add(next)
    for (const parent of parents[next] ?? []) queue.push(parent)
  }
  return into
}

/** What a scope reaches: an object, its container, and theirs. */
function reach(scope: Scope, parents: Parents) {
  const out = chain(scope.page, parents, new Set())
  if (scope.type === 'object') chain(scope.id, parents, out)
  return out
}

/**
 * Whether two scopes collide: equal or the whole document; two objects when they are the same
 * object; a container with anything inside it (its own object scope, its children, their children).
 */
export function collides(left: string, right: string, parents: Parents): boolean {
  if (left === right || left === '*' || right === '*') return true
  const a = parseScope(left)
  const b = parseScope(right)
  if (!a || !b) return false
  if (a.type === 'object' && b.type === 'object') return a.id === b.id
  if (a.type === 'page' && reach(b, parents).has(a.page)) return true
  return b.type === 'page' && reach(a, parents).has(b.page)
}

/**
 * The engine's scopes for `command` as one key (a JSON array when there are several), or null when
 * it needs none. Throws when the engine cannot say (the trial run's call failed): such an edit is
 * not coordinated, so the person's is refused and the agent's takes the whole document (`agentScope`).
 */
export async function filmScope(doc: KitEngine, command: string, params: Record<string, unknown>): Promise<string | null> {
  const raw = await doc.invoke<string>('leaseScopes', command, JSON.stringify(params))
  const parsed: unknown = JSON.parse(raw)
  if (!Array.isArray(parsed) || parsed.some((scope) => typeof scope !== 'string')) throw new Error(`leaseScopes answered ${raw}`)
  const scopes = (parsed as string[]).sort()
  return scopes.length > 1 ? JSON.stringify(scopes) : (scopes[0] ?? null)
}

/**
 * An agent step's scope (`useKitSession`'s `agentLeaseScope`): the engine's, or the whole document
 * (`*`) when it cannot say, so the step still waits for everyone else's leases instead of writing
 * unchecked.
 */
export function agentScope(doc: KitEngine, command: string, params: Record<string, unknown>): Promise<string | null> {
  return filmScope(doc, command, params).catch(() => '*')
}

const parts = (key: string): string[] => (key.startsWith('[') ? (JSON.parse(key) as string[]) : [key])

/**
 * Splits compound keys into one host grant per scope, checks each against the other people's
 * leases with Film's containers, and counts this editor's own holders of a scope, so a gesture
 * that holds its clips keeps them while each of its steps takes and releases them again. The
 * first refused part releases the parts granted before it: a command is leased whole or not at all.
 */
export function installFilmLeases(host: HostConnection, parents: () => Parents) {
  const store = kitLeases(host)
  const { acquire, release, heldByOther } = store
  const users = new Map<string, { lease: KitLease; count: number }>()
  let tail = Promise.resolve()
  function ordered<T>(fn: () => Promise<T>) {
    const next = tail.then(fn)
    tail = next.then(() => undefined, () => undefined)
    return next
  }
  async function drop(key: string) {
    const found = users.get(key)
    if (!found || --found.count > 0) return
    users.delete(key)
    await release(key)
  }
  const other = (key: string) => {
    const tree = parents()
    for (const part of parts(key)) {
      const held = store.list().find((lease) => !lease.holder.self && collides(part, lease.scope, tree))
      if (held) return held
    }
    return null
  }
  const take: KitLeases['acquire'] = (key, options) =>
    ordered(async () => {
      if (!key) return acquire(key, options)
      const granted: string[] = []
      try {
        for (const part of parts(key)) {
          const conflict = other(part)
          const previous = users.get(part)
          if (previous && !conflict) {
            // A grant held since a drag's first step may have expired while the connection was
            // down, and someone else may hold it now: before this step writes, confirm it is still
            // this session's, else ask for it again (L2). The SDK's `reconfirm` would come back
            // through this queue, so the host's store is asked directly.
            const mine = store.list().some((lease) => lease.holder.self && lease.scope === part)
            const still = mine ? null : await acquire(part, options)
            if (still && !still.granted) {
              await Promise.all(granted.map(drop))
              return still
            }
            if (still?.lease) previous.lease = still.lease
            previous.count++
            granted.push(part)
            continue
          }
          const result = conflict ? ({ granted: false, reason: 'held', holder: conflict.holder } as const) : await acquire(part, options)
          if (!result.granted) {
            await Promise.all(granted.map(drop))
            return result
          }
          if (result.lease) {
            users.set(part, { lease: result.lease, count: 1 })
            granted.push(part)
          }
        }
        return { granted: true, lease: users.get(granted[0])?.lease ?? null }
      } catch (error) {
        await Promise.all(granted.map(drop))
        throw error
      }
    })
  store.acquire = take
  store.release = (key) => ordered(async () => {
    for (const part of parts(key)) await drop(part)
  })
  store.heldByOther = (key) => (key.startsWith('[') || key.startsWith('{') ? other(key) : heldByOther(key))
  return () => {
    store.acquire = acquire
    store.release = release
    store.heldByOther = heldByOther
  }
}

/** What a comment command that wrote nothing is answered with, the person told why already. */
const unwrittenComment = (message: string, reason: 'read-only' | 'cancelled') => new KitRpcError(-32000, message, { reason })

/** How long a drag keeps its leases after its last step (ms): its release lands well within it. */
const GESTURE_IDLE_MS = 1500

type Run = (command: string, params?: Record<string, unknown>, ...rest: never[]) => Promise<string | null>

/**
 * The session's `run` with Film's leases: every person's command whose engine scopes are not
 * empty runs inside `withObjectLease`, which refuses it (and says who holds it, in their colour)
 * before anything is written. A drag's steps (`merge` with the drag's own key) hold their leases
 * from the first step until the drag has been quiet for a moment: a refused drag stays refused to
 * its end, and nobody takes its clips between two of its steps.
 */
export function useLeasedSession<S extends { doc: KitEngine | null; run: unknown }>(host: HostConnection, session: S, unknownScope: () => string): S {
  const latest = useRef(session)
  latest.current = session
  const parents = useRef<Parents>({})
  useEffect(() => installFilmLeases(host, () => parents.current), [host])
  const gestures = useRef(new Map<unknown, { key: string | null; refused: boolean; timer: number }>())
  useEffect(() => () => {
    for (const [, held] of gestures.current) {
      window.clearTimeout(held.timer)
      if (held.key) void kitLeases(host).release(held.key)
    }
    gestures.current.clear()
  }, [host])
  const plainRun = session.run as Run
  const run = useCallback<Run>(async (command, params = {}, ...rest) => {
    const doc = latest.current.doc
    const plain = async () => {
      const answer = await plainRun(command, params, ...rest)
      // What changes after this revision came from someone else (`textField.ts`). A command that
      // failed changed nothing: the revision it finds may be the change of theirs that failed it.
      localEdits.ran(latest.current.doc?.info.revision)
      return answer
    }
    if (!doc || !host.init.capabilities.includes('lease') || !kitLeases(host).available) return plain()
    let key: string | null
    try {
      key = await filmScope(doc, command, params)
    } catch {
      // The engine cannot say what this edit touches, so nobody's lease can be checked: refused (L4).
      host.notify({ level: 'warning', title: unknownScope() })
      // Nor was a comment written, its thread gone meanwhile: nobody it mentions hears of it.
      if (command.startsWith('comment.')) throw unwrittenComment('This comment thread cannot be changed now', 'cancelled')
      return null
    }
    if (!key) return plain()
    parents.current = JSON.parse(await doc.invoke<string>('leaseParents').catch(() => '{}')) as Parents
    const token = params.merge
    const gesture = token != null && typeof token !== 'boolean' ? gestures.current : null
    let held = gesture?.get(token)
    if (gesture && !held) {
      const hold = { key: null as string | null, refused: false, timer: 0 }
      held = hold
      gesture.set(token, hold)
      const outcome = await kitLeases(host).acquire(key)
      if (outcome.granted) hold.key = key
      else {
        hold.refused = true
        // Says who holds it, in their colour, once for the whole drag.
        await withObjectLease(host, key, () => undefined)
      }
    }
    if (held) {
      const hold = held
      window.clearTimeout(hold.timer)
      hold.timer = window.setTimeout(() => {
        if (gesture?.get(token) === hold) gesture.delete(token)
        if (hold.key) void kitLeases(host).release(hold.key)
      }, GESTURE_IDLE_MS)
      if (hold.refused) return null
    }
    let result: string | null = null
    const comment = command.startsWith('comment.')
    // A thread is taken with the comment permission, which a person who may only comment has.
    const outcome = await withObjectLease(
      host,
      key,
      async () => {
        result = await plain()
      },
      comment ? { permission: 'comment' } : undefined,
    )
    if (!outcome.granted && held) held.refused = true
    // A comment that was not written is no comment: nobody it mentions hears of it. The person was told
    // who holds the thread.
    if (!outcome.granted && comment) {
      throw unwrittenComment('Someone else is changing this comment thread', outcome.reason === 'read-only' ? 'read-only' : 'cancelled')
    }
    return outcome.granted ? result : null
  }, [host, plainRun, unknownScope])
  return useMemo(() => ({ ...session, run }), [session, run])
}
