import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react'
import { TesseraIcons } from '@kition/base/editor'
import { Disclosure, SwatchButton } from '@kition/tessera/ui'
import { Checkbox, Choice, ColorPicker, ContextMenu, IconButton, KeyframeLane, MenuItem, MenuSeparator, NumberField, TextInput, formatTimecode, parseHex, rgbToHex, useReadOnly, type ContextMenuPoint, type KitEngine, type Phrases, type RGB } from '@kition/base/editor'
import { TICKS_PER_SECOND, type FilmInfo } from '../film'
import { animationFrameLatest } from '../monitors/throttle'
import type { InvokeOptions } from '../session/invoke'
import { useProgramTime, type Playback } from '../session/playback'
import { Placeholder } from './Placeholder'
import { percentOf, ratioOf } from '../displayUnits'
import { localSelection, useLocalSelection } from '../session/localSelection'
import { carriesEffect, effectDrag, endEffectDrag } from '../timeline/effectDrag'
import { fitsTrack, isTransition } from './effectsTree'
import { dropIndex, effectOrderKey, neighbourIndex, type OrderRow } from './effectOrder'
import { colorHex, isRatio, keyframeMoveTarget, kdmColorOf, laneRuler, numberSpec, paramText, selectedClip, stepOf, timelineTimeOf, useClipEffectsAt, useParamEdit, type ClipEffect, type ClipTimes, type EffectParam, type ParamTarget } from './effects'

const RotateCcw = TesseraIcons.RotateCcwIcon
const Timer = TesseraIcons.TimerIcon
const Effect = TesseraIcons.EffectIcon

export type Invoke = (id: string, params?: Record<string, unknown>, options?: InvokeOptions) => Promise<unknown>
type Edit = (target: ParamTarget, value: unknown, final: boolean) => void

/** Upstream's temporal interpolations, in its keyframe menu's order (`param_row`'s `context_menu`). */
const INTERPOLATIONS: ReadonlyArray<readonly [string, string]> = [
  ['Linear', 'linear'],
  ['Bezier', 'bezier'],
  ['Auto Bezier', 'autoBezier'],
  ['Continuous Bezier', 'continuousBezier'],
  ['Hold', 'hold'],
  ['Ease In', 'easeIn'],
  ['Ease Out', 'easeOut'],
]

/**
 * The folds shut (upstream `app.ui.collapsed_fx`: Effect Controls' `<clip>:<index>`, Properties'
 * `props:<section>`), per document, kept while a panel is hidden.
 */
const folds = new WeakMap<object, Set<string>>()
export function collapsedOf(doc: object | null): Set<string> {
  if (!doc) return new Set()
  let set = folds.get(doc)
  if (!set) {
    set = new Set()
    folds.set(doc, set)
  }
  return set
}

/**
 * Gives the keys back to the editor once a field's edit ends (its shortcuts skip a focused field),
 * but only when the focus went nowhere: a click that ended the edit by focusing another field (or
 * a menu, or another panel) keeps it there.
 */
export function focusEditor() {
  requestAnimationFrame(() => {
    const active = document.activeElement
    if (active && active !== document.body) return
    document.querySelector<HTMLElement>('.kui-app')?.focus({ preventScroll: true })
  })
}

/** The number of ticks in one frame at `fps`. */
export const frameTicksOf = (fps: number) => (fps > 0 ? Math.round(TICKS_PER_SECOND / fps) : 0)

/** Upstream `Icon::Keyframe` and its outline: the navigator's add/remove diamond (Tessera's keyframe icons). */
const Diamond = (on: boolean) => (on ? TesseraIcons.KeyframeOnIcon : TesseraIcons.KeyframeIcon)
const Triangle = (left: boolean) => (left ? TesseraIcons.KeyframePreviousIcon : TesseraIcons.KeyframeNextIcon)

/**
 * Upstream `keyframe_nav`: a diamond that adds a keyframe at the playhead or removes the one there
 * (filled while the playhead is on one), and, once the parameter is animated, arrows to the
 * previous and the next keyframe, which move the playhead there.
 */
export function KeyframeNav({ param, mediaTime, times, tip, onToggle, invoke, phrase, testId }: { param: EffectParam | null; mediaTime: number; times: ClipTimes; tip: string; onToggle: () => void; invoke: Invoke; phrase: Phrases; testId: string }) {
  const keys = param?.keyframes ?? []
  const animated = keys.length > 0
  const prev = [...keys].reverse().find((key) => key.time < mediaTime) ?? null
  const next = keys.find((key) => key.time > mediaTime) ?? null
  const on = keys.some((key) => key.time === mediaTime)
  // A viewer's navigator (UI-K7): its arrows move the playhead; no diamond adds or removes a keyframe.
  const readOnly = useReadOnly()
  const go = (time: number | null) => {
    if (time != null) void invoke('playhead.set', { time: timelineTimeOf(times, time) })
  }
  return (
    <span className="film-kf-nav">
      {animated ? (
        <IconButton className="film-kf-arrow" icon={Triangle(true)} size="4xs" iconSize={10} label={phrase('Go to previous keyframe')} disabled={!prev} data-kit-ui-id="control:effects.prevKeyframe" data-testid={`${testId}-prev`} onClick={() => go(prev?.time ?? null)} />
      ) : (
        <span className="film-kf-arrow" />
      )}
      {readOnly ? <span className="film-kf-add" /> : <IconButton className="film-kf-add" icon={Diamond(on)} size="4xs" label={phrase(tip)} pressed={on} data-on={on || undefined} data-kit-ui-id="control:effect.addKeyframe" data-testid={`${testId}-add`} onClick={onToggle} />}
      {animated ? (
        <IconButton className="film-kf-arrow" icon={Triangle(false)} size="4xs" iconSize={10} label={phrase('Go to next keyframe')} disabled={!next} data-kit-ui-id="control:effects.nextKeyframe" data-testid={`${testId}-next`} onClick={() => go(next?.time ?? null)} />
      ) : (
        <span className="film-kf-arrow" />
      )}
    </span>
  )
}

/** A hot number for one value of a parameter (upstream `hot_number`). */
export function Hot({ label, value, min, max, decimals, speed, unit, onChange, testId }: { label: string; value: number; min: number; max: number; decimals: number; speed: number; unit: string; onChange: (value: number, final: boolean) => void; testId: string }) {
  // A viewer's value (UI-K7) is text to read: no field, no scrub.
  if (useReadOnly()) {
    return (
      <span className="film-ec-readonly" aria-label={label} data-testid={testId}>
        {`${(Number.isFinite(value) ? value : 0).toFixed(decimals)}${unit}`}
      </span>
    )
  }
  return <NumberField hot label={label} value={Number.isFinite(value) ? value : 0} min={min} max={max} step={stepOf(decimals)} speed={speed} unit={unit} onChange={onChange} onDone={focusEditor} uiId="control:effects.value" testId={testId} />
}

/** A colour parameter: its swatch, which opens kit-editor's colour picker below it (upstream `color_edit_button_rgba`, opaque). */
export function ColorValue({ value, label, onChange, testId }: { value: string; label: string; onChange: (hex: string, final: boolean) => void; testId: string }) {
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLSpanElement>(null)
  const readOnly = useReadOnly()
  const rgb: RGB = parseHex(value.slice(0, 7)) ?? [0, 0, 0]
  // The alpha a colour carries is kept: upstream edits it opaque.
  const alpha = value.length === 9 ? value.slice(7) : ''
  useEffect(() => {
    if (!open) return undefined
    const away = (event: PointerEvent) => {
      if (!box.current?.contains(event.target as Node)) setOpen(false)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(false)
    }
    window.addEventListener('pointerdown', away, true)
    window.addEventListener('keydown', escape, true)
    return () => {
      window.removeEventListener('pointerdown', away, true)
      window.removeEventListener('keydown', escape, true)
    }
  }, [open])
  // A viewer's colour (UI-K7): its swatch, which opens no picker.
  if (readOnly) {
    return (
      <span className="film-ec-color" data-kit-ui-id="control:effects.value">
        <span className="film-ec-swatch" style={{ display: 'inline-block', boxSizing: 'border-box', border: '1px solid var(--kit-border)', background: value.slice(0, 7) }} title={label} aria-label={label} data-testid={testId} />
      </span>
    )
  }
  return (
    <span ref={box} className="film-ec-color" data-kit-ui-id="control:effects.value">
      <SwatchButton className="film-ec-swatch" color={value.slice(0, 7)} aria-label={label} title={label} aria-expanded={open} data-testid={testId} onClick={() => setOpen(!open)} />
      {open ? (
        <span className="film-ec-color-popover">
          <ColorPicker value={rgb} onChange={(next, final) => onChange(`${rgbToHex(next)}${alpha}`, final)} testId={`${testId}-picker`} uiId="control:effects.value" />
        </span>
      ) : null}
    </span>
  )
}

/**
 * A free-text parameter, edited in a draft and set (one undo step) on Enter or when the field loses
 * focus, as upstream; Escape puts the text back. Enter and Escape leave the field; however the edit
 * ends, the keys go back to the editor unless the focus went to another control (`focusEditor`).
 */
function TextValue({ value, label, onCommit, testId }: { value: string; label: string; onCommit: (text: string) => void; testId: string }) {
  return <TextInput size="3xs" mode="property" className="film-ec-text" value={value} onCommit={onCommit} blurOnDone onBlur={focusEditor} aria-label={label} data-kit-ui-id="control:effects.text" data-testid={testId} />
}

/** A parameter's value as upstream `param_row` edits it: hot numbers, a check box, a choice, a colour, text, or `param_text`. */
function ParamValue({ param, target, edit, invoke, phrase, testId }: { param: EffectParam; target: ParamTarget; edit: Edit; invoke: Invoke; phrase: Phrases; testId: string }) {
  const label = phrase(param.label)
  const { value } = param
  // A viewer's parameter (UI-K7): its value as text (`param_text`), whatever its kind.
  const readOnly = useReadOnly()
  if (readOnly) {
    return (
      <span className="film-ec-readonly" data-testid={testId}>
        {paramText(param, phrase)}
      </span>
    )
  }
  const spec = param.kind === 'float' || param.kind === 'angle' || param.kind === 'point' ? numberSpec(param) : null
  if (spec && isRatio(param) && typeof value === 'number') {
    return <Hot label={label} value={percentOf(value)} {...spec} onChange={(next, final) => edit(target, ratioOf(next), final)} testId={testId} />
  }
  if (spec && (param.kind === 'float' || param.kind === 'angle') && typeof value === 'number') {
    return <Hot label={label} value={value} {...spec} onChange={(next, final) => edit(target, next, final)} testId={testId} />
  }
  if (spec && param.kind === 'point' && Array.isArray(value)) {
    const [x, y] = value as Array<number | null>
    return (
      <span className="film-ec-pair">
        <Hot label={`${label} X`} value={x ?? 0} {...spec} onChange={(next, final) => edit(target, [next, y ?? next], final)} testId={`${testId}-x`} />
        <Hot label={`${label} Y`} value={y ?? 0} {...spec} onChange={(next, final) => edit(target, [x ?? next, next], final)} testId={`${testId}-y`} />
      </span>
    )
  }
  if (param.kind === 'bool' && typeof value === 'boolean') {
    return (
      <span data-kit-ui-id="control:effects.value">
        <Checkbox label="" checked={value} onChange={(checked) => edit(target, checked, true)} testId={testId} />
      </span>
    )
  }
  if (param.kind === 'choice' && typeof value === 'string') {
    // The value is the option's word; the drop-down shows its label.
    const words = param.words ?? []
    const choices = (param.choices ?? []).map((choice, index) => [words[index] ?? String(index), phrase(choice)] as const)
    return (
      <span className="film-ec-choice" data-kit-ui-id="control:effects.value">
        <Choice quiet label={label} value={value} choices={choices} onChange={(next) => edit(target, next, true)} testId={testId} />
      </span>
    )
  }
  // A colour is a kdm.Color: the swatch shows and edits its `#rrggbb`.
  const hex = param.kind === 'color' ? colorHex(value) : null
  if (hex != null) {
    return <ColorValue value={hex} label={label} onChange={(next, final) => edit(target, kdmColorOf(next), final)} testId={testId} />
  }
  if (param.kind === 'text' && typeof value === 'string' && !param.id.endsWith('Lut')) {
    return <TextValue value={value} label={label} onCommit={(text) => void invoke('effect.setParam', { ...target, value: text })} testId={testId} />
  }
  // Curves, colour wheels, mask paths, and LUT references are read-only here (no Color panel or mask editing yet).
  return (
    <span className="film-ec-readonly" data-testid={testId}>
      {paramText(param, phrase)}
    </span>
  )
}

type MenuTarget = { kind: 'keyframe'; at: ContextMenuPoint; clip: number; effect: number; param: string; time: number } | { kind: 'effect'; at: ContextMenuPoint; clip: number; effect: number; intrinsic: boolean }
/** An open menu: its target and the order of effects its row was drawn from. */
type OpenMenu = MenuTarget & { order: string }

/** A standard effect's header dragged to a new place (`effect.move`): where it was pressed, and where it would land. */
type Reorder = { pointerId: number; clip: number; from: number; y: number; started: boolean; to: number | null; lineY: number | null }

type RowProps = {
  clip: number
  effect: ClipEffect
  param: EffectParam
  mediaTime: number
  times: ClipTimes
  fps: number
  edit: Edit
  invoke: Invoke
  phrase: Phrases
  onMenu: (target: MenuTarget) => void
}

/** One parameter's row (upstream `param_row`): stopwatch, name, value, keyframe navigator, and its keyframe lane on the right. */
const ParamRow = memo(function ParamRow({ clip, effect, param, mediaTime, times, fps, edit, invoke, phrase, onMenu }: RowProps) {
  const target: ParamTarget = { clip, effect: effect.index, param: param.id }
  const animated = param.keyframes.length > 0
  const testId = `film-ec-${effect.id}-${param.id}`
  // A viewer's row (UI-K7): no stopwatch, and the lane's keyframes do not move.
  const readOnly = useReadOnly()
  // A keyframe pressed in the lane, which a click (not a drag) moves the playhead to, as upstream.
  const pending = useRef<{ id: string; x: number } | null>(null)
  // The keyframe chosen in the lane (its media time), kept through its moves: upstream draws the
  // one under the playhead selected, and the one being dragged; the lane's arrow keys move it.
  const [chosen, setChosen] = useState<number | null>(null)
  const frameTicks = frameTicksOf(fps)
  const lane = { start: times.start / TICKS_PER_SECOND, end: (times.start + times.duration) / TICKS_PER_SECOND }
  const keyframes = animated
    ? param.keyframes.map((key) => ({ id: String(key.time), time: timelineTimeOf(times, key.time) / TICKS_PER_SECOND, selected: key.time === mediaTime || key.time === chosen, interpolation: key.interpolation as 'linear' }))
    : []
  return (
    <div className="film-ec-row" data-testid={testId}>
      <div className="film-ec-left">
        <span className="film-ec-twirl" />
        {param.animatable && !readOnly ? (
          <IconButton
            className="film-ec-stopwatch"
            icon={Timer}
            size="5xs"
            iconSize={13}
            label={`${phrase('Toggle animation')}: ${phrase(param.label)}`}
            title={phrase('Toggle animation')}
            pressed={animated}
            data-on={animated || undefined}
            data-kit-ui-id="control:effects.stopwatch"
            data-testid={`${testId}-stopwatch`}
            onClick={() => void invoke('effect.toggleAnimation', { clip, effect: effect.index, param: param.id })}
          />
        ) : (
          <span className="film-ec-stopwatch" />
        )}
        <span className="film-ec-name" title={phrase(param.label)}>
          {phrase(param.label)}
        </span>
        <span className="film-ec-value">
          <ParamValue param={param} target={target} edit={edit} invoke={invoke} phrase={phrase} testId={`${testId}-value`} />
        </span>
        {param.animatable && animated ? (
          <KeyframeNav param={param} mediaTime={mediaTime} times={times} tip="Add/Remove Keyframe" onToggle={() => void invoke('effect.addKeyframe', { clip, effect: effect.index, param: param.id })} invoke={invoke} phrase={phrase} testId={`${testId}-nav`} />
        ) : (
          <span className="film-kf-nav" />
        )}
      </div>
      <div
        className="film-ec-lanecell"
        data-kit-ui-id="control:effects.lane"
        onPointerDownCapture={(event) => {
          pending.current = { id: '', x: event.clientX }
        }}
        onClick={(event) => {
          const press = pending.current
          pending.current = null
          // A press that moved (a drag, even one brought back) is not a click.
          if (press?.id && Math.abs(event.clientX - press.x) <= 2) void invoke('playhead.set', { time: timelineTimeOf(times, Number(press.id)) })
        }}
      >
        {animated ? (
          <KeyframeLane
            keyframes={keyframes}
            start={lane.start}
            end={lane.end}
            fps={fps}
            snap={(time) => (fps > 0 ? Math.round(time * fps) / fps : time)}
            onSelect={(ids) => {
              if (pending.current) pending.current.id = ids[0] ?? ''
              setChosen(ids.length ? Number(ids[0]) : null)
            }}
            onMove={(ids, delta) => {
              pending.current = null
              if (readOnly) return
              for (const id of ids) {
                const from = Number(id)
                const to = keyframeMoveTarget(times, from, delta, frameTicks)
                if (to === from) continue
                setChosen(to)
                void invoke('effect.moveKeyframe', { clip, effect: effect.index, param: param.id, mediaTime: from, to })
              }
            }}
            onMenu={(id, at) => !readOnly && onMenu({ kind: 'keyframe', at, clip, effect: effect.index, param: param.id, time: Number(id) })}
            uiId="control:effects.keyframe"
            testId={`${testId}-lane`}
          />
        ) : null}
      </div>
    </div>
  )
}, sameRow)

/**
 * Whether a row shows the same: every `clipEffects` answer is new objects, so a drag of one value
 * would draw every row again; a row compares its parameter by what it holds.
 */
function sameRow(before: RowProps, after: RowProps) {
  return (
    before.clip === after.clip &&
    before.effect.index === after.effect.index &&
    before.effect.id === after.effect.id &&
    before.mediaTime === after.mediaTime &&
    before.times === after.times &&
    before.fps === after.fps &&
    before.edit === after.edit &&
    before.invoke === after.invoke &&
    before.phrase === after.phrase &&
    before.onMenu === after.onMenu &&
    (before.param === after.param || JSON.stringify(before.param) === JSON.stringify(after.param))
  )
}

type EffectSectionProps = {
  clip: number
  index: number
  id: string
  name: string
  enabled: boolean
  intrinsic: boolean
  open: boolean
  /** The header a person selected (upstream `selected_effect`), which Delete removes. */
  selected: boolean
  foldKey: string
  onFold: (key: string) => void
  onSelect: (clip: number, index: number) => void
  onMenu: (target: MenuTarget) => void
  /** A press on a standard effect's header, which a drag turns into a move of it. */
  onReorder: (clip: number, index: number, event: ReactPointerEvent<HTMLDivElement>) => void
  invoke: Invoke
  phrase: Phrases
  /** Its parameters' rows, drawn while it is open. */
  children: ReactNode
}

/**
 * An effect (upstream `show`), a fold of its parameters: only the arrow folds it; a click elsewhere
 * on its header but the fx switch and the reset selects it (Delete then removes it); a right-click
 * opens its menu; a standard effect's header dragged up or down moves it among the standard effects.
 */
function EffectSection({ clip, index, id, name, enabled, intrinsic, open, selected, foldKey, onFold, onSelect, onMenu, onReorder, invoke, phrase, children }: EffectSectionProps) {
  // A viewer's effect (UI-K7): it folds and is selected; no fx switch, reset, menu or reorder.
  const readOnly = useReadOnly()
  return (
    <Disclosure
      title={<span className="film-ec-effect-name">{phrase(name)}</span>}
      toggleOn="chevron"
      chevronSize={12}
      open={open}
      onOpenChange={() => onFold(foldKey)}
      triggerProps={{ className: 'film-ec-fold', 'aria-label': phrase(name), 'data-testid': `film-ec-effect-${id}-fold` }}
      lead={
        readOnly ? undefined : <IconButton
          className="film-ec-fx"
          icon={Effect}
          size="4xs"
          label={`fx ${phrase(name)}`}
          title={phrase('Toggle Effect')}
          pressed={enabled}
          data-off={!enabled || undefined}
          data-kit-ui-id="control:effects.enabled"
          data-testid={`film-ec-effect-${id}-enabled`}
          onClick={() => void invoke('effect.toggleEnabled', { clip, index })}
        />
      }
      actions={readOnly ? undefined : <IconButton className="film-ec-reset" icon={RotateCcw} size="4xs" label={`${phrase('Reset Effect')}: ${phrase(name)}`} title={phrase('Reset Effect')} data-kit-ui-id="control:effect.reset" data-testid={`film-ec-effect-${id}-reset`} onClick={() => void invoke('effect.reset', { clip, index })} />}
      // The header is the left half of the effect's row as before (its test id, selection and menu),
      // the lane's column beside it; the parameters fold under it.
      after={<div className="film-ec-lanecell" aria-hidden="true" />}
      headerProps={{
        className: 'film-ec-left film-ec-effect',
        style: { width: 'var(--ec-split)' },
        'data-effect-index': index,
        'data-intrinsic': intrinsic || undefined,
        'data-selected': selected || undefined,
        'aria-selected': selected,
        'data-kit-ui-id': 'control:effects.effect',
        'data-testid': `film-ec-effect-${id}`,
        onPointerDown: (event) => {
          if (event.button !== 0 || readOnly || intrinsic || (event.target as HTMLElement).closest('.film-ec-fold, .film-ec-fx, .film-ec-reset')) return
          onReorder(clip, index, event)
        },
        onClick: (event) => {
          if (!(event.target as HTMLElement).closest('.film-ec-fx')) onSelect(clip, index)
        },
        onContextMenu: (event) => {
          event.preventDefault()
          onSelect(clip, index)
          if (!readOnly) onMenu({ kind: 'effect', at: { x: event.clientX, y: event.clientY }, clip, effect: index, intrinsic })
        },
      }}
      className="film-ec-section"
    >
      {children}
    </Disclosure>
  )
}

/** The lane's time ruler (upstream `paint_ruler`): ticks and sequence timecode across the clip. */
const LaneRuler = memo(function LaneRuler({ times, fps, dropFrame }: { times: ClipTimes; fps: number; dropFrame: boolean }) {
  const element = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  useLayoutEffect(() => {
    const node = element.current
    if (!node) return undefined
    setWidth(node.clientWidth)
    const observer = new ResizeObserver(() => setWidth(node.clientWidth))
    observer.observe(node)
    return () => observer.disconnect()
  }, [])
  const ticks = laneRuler(times.start, times.duration, fps, width)
  return (
    <div ref={element} className="film-ec-ruler-ticks">
      {ticks.map((tick) => (
        <span key={`${tick.labelled ? 'l' : 'm'}${tick.frame}`} className="film-ec-tick" data-labelled={tick.labelled || undefined} style={{ left: `${tick.x * 100}%` }}>
          {tick.labelled ? <span className="film-ec-tick-label">{formatTimecode(tick.frame / fps, fps, dropFrame)}</span> : null}
        </span>
      ))}
    </div>
  )
})

export type EffectControlsProps = {
  film: FilmInfo
  doc: KitEngine | null
  revision: number | null
  /** The program clock, whose playhead the panel follows while it plays. */
  playback: Playback
  invoke: Invoke
  /** Moves the program playhead to `ticks` (a scrub on the lane's ruler). */
  seekTicks: (ticks: number) => Promise<unknown>
  phrase: Phrases
}

/**
 * Effect Controls (upstream `panels/effect_controls.rs` `show`): the selected clip's effects, the
 * fixed ones first, each a fold with its `fx` switch and reset, its parameters with stopwatches,
 * values, and keyframe navigators, and on the right the clip's stretch of the sequence with its
 * ruler, the playhead, and a keyframe lane per animated parameter.
 */
export function EffectControls({ film, doc, revision, playback, invoke, seekTicks, phrase }: EffectControlsProps) {
  // A viewer's panel (UI-K7) takes no effect dropped on it.
  const readOnly = useReadOnly()
  const chosen = selectedClip(film.tracks, film.selection)
  // Upstream follows the playhead every frame: the clock's while the program plays.
  const playheadSeconds = useProgramTime(playback, film.playhead)
  const playheadTicks = Math.round(playheadSeconds * TICKS_PER_SECOND)
  const { effects, readAt } = useClipEffectsAt(doc, chosen?.clip.id ?? null, revision, playheadTicks)
  const run = useCallback((id: string, params: Record<string, unknown>, options?: InvokeOptions) => invoke(id, params, options), [invoke])
  const edit = useParamEdit(run, chosen?.clip.id ?? null)
  const [, setFolds] = useState(0)
  // A menu acts on an effect by its index, so it belongs to the order of effects its row was
  // drawn from: when the panel draws another order (an undo, a move, an edit elsewhere that the
  // panel had not drawn yet when the right-click came), the menu closes rather than act on the
  // effect now at that index.
  const [menu, setMenu] = useState<OpenMenu | null>(null)
  const orderKey = effects ? effectOrderKey(effects.clip, effects.effects) : ''
  const drawnOrder = useRef(orderKey)
  useLayoutEffect(() => {
    drawnOrder.current = orderKey
  }, [orderKey])
  const onMenu = useCallback((target: MenuTarget) => setMenu({ ...target, order: drawnOrder.current }), [])
  useEffect(() => {
    if (menu && menu.order !== orderKey) setMenu(null)
  }, [menu, orderKey])
  const selectedEffect = useLocalSelection((selection) => selection.effect)
  const onSelect = useCallback((clip: number, index: number) => localSelection.set({ effect: { clip, index } }), [])
  // A standard effect's header dragged to another place among the standard effects: one effect.move, one undo step.
  const [reorder, setReorder] = useState<Reorder | null>(null)
  const list = useRef<HTMLDivElement>(null)
  const orderRows = useCallback((): OrderRow[] => {
    const root = list.current
    if (!root) return []
    const top = root.getBoundingClientRect().top
    return [...root.querySelectorAll<HTMLElement>('.film-ec-effect[data-effect-index]')].map((row) => {
      const box = row.getBoundingClientRect()
      return { index: Number(row.dataset.effectIndex), intrinsic: row.dataset.intrinsic != null, top: box.top - top, height: box.height }
    })
  }, [])
  const moveEffect = useCallback(
    async (clip: number, from: number, to: number) => {
      await invoke('effect.move', { clip, index: from, to })
      localSelection.set({ effect: { clip, index: to } })
    },
    [invoke],
  )
  const onReorder = useCallback((clip: number, index: number, event: ReactPointerEvent<HTMLDivElement>) => {
    setReorder({ pointerId: event.pointerId, clip, from: index, y: event.clientY, started: false, to: null, lineY: null })
  }, [])
  useEffect(() => {
    if (!reorder) return
    const place = (event: PointerEvent) => {
      const top = list.current?.getBoundingClientRect().top ?? 0
      return dropIndex(orderRows(), reorder.from, event.clientY - top)
    }
    const onMove = (event: PointerEvent) => {
      if (event.pointerId !== reorder.pointerId) return
      if (!reorder.started && Math.abs(event.clientY - reorder.y) < 4) return
      const landing = place(event)
      setReorder((current) => (current ? { ...current, started: true, to: landing?.to ?? null, lineY: landing?.lineY ?? null } : current))
    }
    const onUp = (event: PointerEvent) => {
      if (event.pointerId !== reorder.pointerId) return
      const landing = reorder.started ? place(event) : null
      setReorder(null)
      if (landing?.to != null) void moveEffect(reorder.clip, reorder.from, landing.to)
    }
    const onCancel = () => setReorder(null)
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onCancel)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onCancel)
    }
  }, [reorder, orderRows, moveEffect])
  const [dropping, setDropping] = useState(false)
  // Another clip shown: the effect selected on the one before is let go, so Delete never removes it unseen.
  const shownClip = chosen?.clip.id ?? null
  useEffect(() => {
    if (selectedEffect && selectedEffect.clip !== shownClip) localSelection.set({ effect: null })
  }, [selectedEffect, shownClip])
  const scrub = useRef<{ pointerId: number } | null>(null)
  // The ruler's scrub moves the playhead at most once per frame, the latest, one move in flight.
  const seekNow = useRef(seekTicks)
  seekNow.current = seekTicks
  const seek = useMemo(() => animationFrameLatest((ticks: number) => seekNow.current(ticks)), [])
  useEffect(() => () => seek.cancel(), [seek])
  const fold = useCallback(
    (key: string) => {
      const collapsed = collapsedOf(doc)
      if (collapsed.has(key)) collapsed.delete(key)
      else collapsed.add(key)
      setFolds((count) => count + 1)
    },
    [doc],
  )
  // One object per clip timing, so the rows (memoized) draw again only when something they show changes.
  const [start, sourceIn, speed, duration] = effects ? [effects.start, effects.sourceIn, effects.speed, effects.duration] : [0, 0, 0, -1]
  const times = useMemo<ClipTimes | null>(() => (duration < 0 ? null : { start, sourceIn, speed, duration }), [start, sourceIn, speed, duration])
  if (!chosen) return <Placeholder text={phrase('(no clip selected)')} panel="effectControls" />
  const collapsed = collapsedOf(doc)
  if (film.activeSequence == null) return <Placeholder text={phrase('(no sequences)')} panel="effectControls" />
  const name = chosen.clip.name
  const fps = film.fps
  const onClip = times != null && playheadTicks >= times.start && playheadTicks <= times.start + times.duration
  const playheadAt = times && times.duration > 0 ? Math.min(1, Math.max(0, (playheadTicks - times.start) / times.duration)) : 0

  const scrubTo = (event: ReactPointerEvent<HTMLDivElement>, final: boolean) => {
    if (!times) return
    const box = event.currentTarget.getBoundingClientRect()
    const fraction = box.width > 0 ? Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) : 0
    const frame = frameTicksOf(fps)
    const raw = times.start + fraction * times.duration
    const ticks = frame > 0 ? Math.round(raw / frame) * frame : raw
    if (final) seek.flush(ticks)
    else seek(ticks)
  }
  const endScrub = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (scrub.current?.pointerId !== event.pointerId) return
    scrub.current = null
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId)
  }


  const rows: ReactNode[] = []
  if (effects && times) {
    for (const effect of effects.effects) {
      const key = `${effects.clip}:${effect.index}`
      const open = !collapsed.has(key)
      const selected = selectedEffect?.clip === effects.clip && selectedEffect.index === effect.index && !effect.intrinsic
      rows.push(
        <EffectSection key={`fx-${effects.clip}-${effect.index}`} clip={effects.clip} index={effect.index} id={effect.id} name={effect.name} enabled={effect.enabled} intrinsic={effect.intrinsic} open={open} selected={selected} onFold={fold} onSelect={onSelect} foldKey={key} onMenu={onMenu} onReorder={onReorder} invoke={invoke} phrase={phrase}>
          {open ? effect.params.map((param) => <ParamRow key={`p-${effects.clip}-${effect.index}-${param.id}`} clip={effects.clip} effect={effect} param={param} mediaTime={effects.mediaTime} times={times} fps={fps} edit={edit} invoke={invoke} phrase={phrase} onMenu={onMenu} />) : null}
        </EffectSection>,
      )
    }
  }

  // The effect menu's Move Effect Up / Down: the standard effect next to it, if any.
  const order: OrderRow[] = effects?.effects.map((effect) => ({ index: effect.index, intrinsic: effect.intrinsic })) ?? []
  const up = menu?.kind === 'effect' ? neighbourIndex(order, menu.effect, -1) : null
  const down = menu?.kind === 'effect' ? neighbourIndex(order, menu.effect, 1) : null

  return (
    <div
      className="film-ec"
      data-testid="film-effect-controls"
      // Settled: what the panel draws was read at the revision it was given (tests wait for it).
      data-settled={(effects != null && readAt === revision) || undefined}
      data-drop={dropping || undefined}
      // An effect or preset from the Effects panel dropped here goes on the clip shown (upstream's drop on Effect Controls).
      onDragOver={(event) => {
        if (readOnly) return
        const payload = carriesEffect(event.dataTransfer) ? effectDrag(event.dataTransfer) : null
        const fits = payload != null && ('preset' in payload ? chosen.kind === 'video' : !isTransition(payload.kind) && fitsTrack(payload.kind, chosen.kind))
        if (!fits) return
        event.preventDefault()
        event.dataTransfer.dropEffect = 'copy'
        setDropping(true)
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropping(false)
      }}
      onDrop={(event) => {
        setDropping(false)
        if (readOnly) return
        const payload = effectDrag(event.dataTransfer)
        if (!payload) return
        event.preventDefault()
        endEffectDrag()
        if ('preset' in payload) void invoke('preset.apply', { preset: payload.preset, clips: [chosen.clip.id] })
        else if (!isTransition(payload.kind) && fitsTrack(payload.kind, chosen.kind)) void invoke('effect.apply', { effect: payload.effect, clips: [chosen.clip.id] })
      }}
    >
      <div className="film-ec-head">
        <div className="film-ec-left film-ec-pills">
          <span className="film-ec-pill" title={phrase('Source · {name}').replace('{name}', name)}>
            {phrase('Source · {name}').replace('{name}', name)}
          </span>
          <span className="film-ec-pill" data-active="true" title={`${film.name} · ${name}`} data-testid="film-ec-sequence-pill">
            {`${film.name} · ${name}`}
          </span>
        </div>
        <div
          className="film-ec-scrub"
          data-kit-ui-id="control:effects.ruler"
          data-testid="film-ec-ruler"
          onPointerDown={(event) => {
            if (event.button !== 0 || !times) return
            event.currentTarget.setPointerCapture?.(event.pointerId)
            scrub.current = { pointerId: event.pointerId }
            if (playback.programTime() != null) void invoke('playback.stop', {})
            scrubTo(event, false)
          }}
          onPointerMove={(event) => {
            if (scrub.current?.pointerId !== event.pointerId) return
            // A release that never arrived: the button is up, so the scrub is over.
            if ((event.buttons & 1) === 0) endScrub(event)
            else scrubTo(event, false)
          }}
          onPointerUp={(event) => {
            if (scrub.current?.pointerId !== event.pointerId) return
            scrubTo(event, true)
            endScrub(event)
          }}
          onPointerCancel={endScrub}
          onLostPointerCapture={endScrub}
        >
          <div className="film-ec-ruler">{times ? <LaneRuler times={times} fps={fps} dropFrame={film.dropFrame} /> : null}</div>
          <div className="film-ec-clipbar">
            <span>{name}</span>
          </div>
        </div>
      </div>
      <div className="film-ec-body" ref={list} data-reordering={reorder?.started || undefined}>
        <div className="film-ec-heading">{phrase(chosen.kind === 'video' ? 'Video' : 'Audio')}</div>
        {rows}
        {reorder?.started && reorder.lineY != null ? <div className="film-ec-reorder-line" style={{ top: reorder.lineY + (list.current?.scrollTop ?? 0) }} data-testid="film-ec-reorder-line" /> : null}
      </div>
      {onClip ? (
        <div className="film-ec-playhead" style={{ ['--ph' as string]: playheadAt }} data-kit-ui-id="control:effects.playhead" data-testid="film-ec-playhead">
          <span className="film-ec-playhead-head" />
        </div>
      ) : null}
      <div className="film-ec-foot" data-testid="film-ec-timecode">
        {formatTimecode(playheadSeconds, fps, film.dropFrame)}
      </div>
      {menu ? (
        <ContextMenu at={menu.at} onClose={() => setMenu(null)} label={phrase(menu.kind === 'keyframe' ? 'Temporal Interpolation' : 'Effect')} testId="film-ec-menu">
          {menu.kind === 'keyframe' ? (
            <>
              <div className="film-menu-heading">{phrase('Temporal Interpolation')}</div>
              {INTERPOLATIONS.map(([label, key]) => (
                <MenuItem
                  key={key}
                  label={phrase(label)}
                  uiId={`control:effects.keyframeMenu.${key}`}
                  testId={`film-ec-menu-${key}`}
                  onSelect={() => void invoke('effect.setInterpolation', { clip: menu.clip, effect: menu.effect, param: menu.param, mediaTime: menu.time, interpolation: key })}
                />
              ))}
              <MenuSeparator />
              <MenuItem label={phrase('Clear')} uiId="control:effects.keyframeMenu.clear" testId="film-ec-menu-clear" onSelect={() => void invoke('effect.deleteKeyframe', { clip: menu.clip, effect: menu.effect, param: menu.param, mediaTime: menu.time })} />
            </>
          ) : (
            <>
              {/* Save Preset… opens upstream's preset dialog, which comes with the Effects panel. */}
              <MenuItem label={phrase('Save Preset…')} disabled uiId="control:effects.effect.savePreset" testId="film-ec-menu-save-preset" onSelect={() => undefined} />
              {menu.intrinsic ? null : <MenuItem label={phrase('Clear')} uiId="control:effects.effect.clear" testId="film-ec-menu-remove" onSelect={() => void invoke('effect.remove', { clip: menu.clip, index: menu.effect })} />}
              {menu.intrinsic ? null : (
                <>
                  <MenuItem label={phrase('Move Effect Up')} disabled={up == null} uiId="control:effects.effect.moveUp" testId="film-ec-menu-move-up" onSelect={() => (up != null ? void moveEffect(menu.clip, menu.effect, up) : undefined)} />
                  <MenuItem label={phrase('Move Effect Down')} disabled={down == null} uiId="control:effects.effect.moveDown" testId="film-ec-menu-move-down" onSelect={() => (down != null ? void moveEffect(menu.clip, menu.effect, down) : undefined)} />
                </>
              )}
            </>
          )}
        </ContextMenu>
      ) : null}
    </div>
  )
}
