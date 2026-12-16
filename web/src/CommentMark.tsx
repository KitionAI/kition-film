import { useState, type CSSProperties } from 'react'
import { CommentMarker, CommentThread, Popover, PopoverAnchor, PopoverContent, useFrameComments } from '@kition/sdk/editor'
import { commentMoment } from './comments'

type Side = 'top' | 'right' | 'bottom' | 'left'

/**
 * A comment thread's mark (KitCommon CM-C8, the SDK's `markerProps`: the pin, selected when the
 * thread is, resolved, its press selecting the thread in the panel when it is open), with the
 * thread shown beside it when pressed (CM-C9), on `side` so it does not cover what it is about:
 * above the Timeline's ruler and clips, beside the Program monitor. A resolved thread's mark shows
 * only while the thread is selected. `onPress` is the kit's own part of a press (the Timeline goes
 * to the thread's place).
 */
export function CommentMark({ thread, testId, side, align = 'center', className, style, onPress }: { thread: string; testId: string; side: Side; align?: 'start' | 'center' | 'end'; className?: string; style?: CSSProperties; onPress?: () => void }) {
  const comments = useFrameComments()
  const [open, setOpen] = useState(false)
  const props = comments?.markerProps(thread, { testId })
  if (!comments || !props) return null
  const { renderThread: _beside, onPress: pressed, selected, ...marker } = props
  if (marker.resolved && !selected && !open) return null
  const shown = open ? comments.threadProps(thread) : null
  // Closed (Escape, a press outside, its own close, the mark again): the thread is no longer the
  // selected one, so selecting it in the panel goes to its place again.
  const close = () => {
    setOpen(false)
    if (comments.selected === thread) comments.select(null)
  }
  return (
    <Popover open={open} onOpenChange={(next) => (next ? setOpen(true) : close())}>
      <PopoverAnchor asChild>
        <span
          className={className ? `film-comment-mark ${className}` : 'film-comment-mark'}
          style={style}
          // A press on the mark is not a press on the Timeline (no scrub, no selection, no drag).
          onPointerDown={(event) => event.stopPropagation()}
          onDoubleClick={(event) => event.stopPropagation()}
          onContextMenu={(event) => event.stopPropagation()}
        >
          <CommentMarker
            {...marker}
            selected={selected || open}
            onPress={(event) => {
              if (open) {
                close()
                return
              }
              pressed?.(event)
              onPress?.()
              setOpen(true)
            }}
          />
        </span>
      </PopoverAnchor>
      <PopoverContent className="kui-comment-popover" side={side} align={align} sideOffset={6} collisionPadding={8} anchorInside onClick={(event) => event.stopPropagation()} data-testid={`${testId}-popover`}>
        {shown ? (
          <CommentThread
            {...(shown as Parameters<typeof CommentThread>[0])}
            onClose={close}
          />
        ) : null}
      </PopoverContent>
    </Popover>
  )
}

/**
 * The place of a comment being written (H4), marked until it is sent or cancelled: a dashed pin.
 */
export function PendingCommentMark({ testId, style }: { testId: string; style?: CSSProperties }) {
  return <span className="film-comment-pending" style={style} aria-hidden="true" data-testid={testId} />
}

/**
 * New Comment from a menu (H3): on what is selected (`start`), or at a moment the person pointed at
 * (`at`, seconds on the open sequence: the ruler's and the tracks' menus), never anywhere else. A
 * person who may not comment gets neither (`canComment` false).
 */
export function useNewComment() {
  const comments = useFrameComments()
  const canComment = comments?.canComment === true
  return {
    canComment,
    start: () => {
      if (canComment) comments?.startNew()
    },
    at: (seconds: number) => {
      if (!canComment) return
      commentMoment.ask(seconds)
      comments?.startNew()
    },
  }
}
