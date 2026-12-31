import {
  memo,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
  type UIEventHandler,
} from "react";
import { motion } from "motion/react";
import {
  MESSAGE_REACTION_EMOJIS,
  type MessageReactionEmoji,
  type MessageReactionSummary,
} from "@spellwake/application-contracts";
import { Tooltip } from "@spellwake/ui";
import { Send } from "@spellwake/ui/icons";
import { formatReactorTooltip } from "./use-message-reactions";
import * as s from "./messages.css";

export const GROUP_GAP_MS = 5 * 60 * 1000;
export const STAMP_GAP_MS = 15 * 60 * 1000;

const EXACT_TIME_FORMAT = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});
const CLOCK_FORMAT = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});
const DAY_FORMAT = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
});

export const exactTimeOf = (iso: string): string => {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? "" : EXACT_TIME_FORMAT.format(date);
};

/** iOS-style relative timestamp divider for conversation bursts. */
export function formatRelativeStamp(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMin = Math.floor(diffMs / 60_000);
  if (diffMin < 1) return "Just now";
  if (diffMin < 60) return `${diffMin}m ago`;

  const clock = CLOCK_FORMAT.format(date);
  const startOfToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
  ).getTime();
  const startOfMsgDay = new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate(),
  ).getTime();
  const dayDiff = Math.round((startOfToday - startOfMsgDay) / 86_400_000);
  if (dayDiff === 0) return `Today ${clock}`;
  if (dayDiff === 1) return `Yesterday ${clock}`;
  const dayLabel = DAY_FORMAT.format(date);
  return `${dayLabel}, ${clock}`;
}

export type MessageGroupPosition = "solo" | "first" | "middle" | "last";

/**
 * Centered fading hairline divider used for conversation timestamps and room
 * system notices (e.g. trade readiness, lobby joins, in-game events).
 */
export function MessageSystemDivider({
  children,
}: {
  children: ReactNode;
}): ReactElement {
  return <p className={s.day}>{children}</p>;
}

/**
 * Canonical 30px chat avatar wrapper with Spellwake's sculpted smoked-glass
 * `<Tooltip>` centered dead-on the avatar icon across every chat surface.
 */
export function ChatAvatarTooltip({
  label,
  ariaLabel,
  onClick,
  ariaHasPopup,
  className,
  children,
}: {
  label: string;
  ariaLabel?: string;
  onClick?: (() => void) | undefined;
  ariaHasPopup?: "dialog" | undefined;
  className?: string | undefined;
  children: ReactNode;
}): ReactElement {
  const trimmed = label.trim();
  if (!trimmed && !onClick) {
    return <>{children}</>;
  }
  const triggerClass = [
    s.avatarTrigger,
    onClick ? s.avatarTriggerInteractive : "",
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");
  if (!trimmed) {
    return (
      <button
        type="button"
        className={triggerClass}
        aria-label={ariaLabel}
        aria-haspopup={ariaHasPopup}
        onClick={onClick}
      >
        {children}
      </button>
    );
  }
  return (
    <Tooltip
      text={trimmed}
      placement="bottom-start"
      alignOffset={-6}
      className={triggerClass}
      aria-label={ariaLabel ?? trimmed}
      aria-haspopup={ariaHasPopup}
      onClick={onClick}
    >
      {children}
    </Tooltip>
  );
}

/**
 * Canonical Spellwake chat message bubble shared across Messages, Trade Room,
 * Host / Table Lobby, Tournament Hub, and In-Game Chat.
 * Supports Option A curated 6-emoji reactions (quiet smile trigger on hover,
 * long-press on touch, compact smoked-glass chips + sculpted tooltips below).
 */
export const MessageBubble = memo(function MessageBubble({
  body,
  isMine,
  groupPos = "solo",
  groupedWithNext = false,
  avatar,
  reactions,
  currentUsername,
  onToggleReaction,
}: {
  body: string;
  isMine: boolean;
  groupPos?: MessageGroupPosition;
  groupedWithNext?: boolean;
  /** Shown on the trailing incoming message in a burst; omit to render spacer. */
  avatar?: ReactNode;
  reactions?: readonly MessageReactionSummary[] | undefined;
  currentUsername?: string | null | undefined;
  onToggleReaction?: ((emoji: MessageReactionEmoji) => void) | undefined;
}): ReactElement {
  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerSide, setPickerSide] = useState<"top" | "bottom">("top");
  const lineRef = useRef<HTMLDivElement>(null);
  const touchTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const activeReactions = reactions ?? [];
  const hasReactions = activeReactions.length > 0;
  const myReaction =
    activeReactions.find((item) => item.reactedByMe)?.emoji ?? null;

  const openPicker = () => {
    const el = lineRef.current;
    if (el) {
      const rect = el.getBoundingClientRect();
      const scrollParent = el.closest('[role="log"]');
      const boundaryTop = scrollParent
        ? scrollParent.getBoundingClientRect().top
        : 0;
      setPickerSide(rect.top - boundaryTop < 52 ? "bottom" : "top");
    }
    setPickerOpen(true);
  };

  useEffect(() => {
    if (!pickerOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      if (
        lineRef.current &&
        event.target instanceof Node &&
        !lineRef.current.contains(event.target)
      ) {
        setPickerOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setPickerOpen(false);
      }
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [pickerOpen]);

  useEffect(() => {
    return () => {
      if (touchTimerRef.current) clearTimeout(touchTimerRef.current);
    };
  }, []);

  const clearTouchHold = () => {
    if (touchTimerRef.current) {
      clearTimeout(touchTimerRef.current);
      touchTimerRef.current = null;
    }
  };

  return (
    <motion.div
      className={isMine ? `${s.message} ${s.mine}` : s.message}
      data-grouped={groupedWithNext ? "true" : undefined}
      data-has-reactions={hasReactions ? "true" : undefined}
      initial={{ opacity: 0, y: 5, scale: 0.985 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
    >
      {!isMine &&
        (avatar ?? <span className={s.avatarSpacer} aria-hidden="true" />)}
      <div ref={lineRef} className={s.bubbleLine}>
        <span
          className={s.bubble}
          data-pos={groupPos}
          onTouchStart={
            onToggleReaction
              ? () => {
                  clearTouchHold();
                  touchTimerRef.current = setTimeout(() => {
                    touchTimerRef.current = null;
                    openPicker();
                  }, 420);
                }
              : undefined
          }
          onTouchEnd={onToggleReaction ? clearTouchHold : undefined}
          onTouchMove={onToggleReaction ? clearTouchHold : undefined}
          onTouchCancel={onToggleReaction ? clearTouchHold : undefined}
        >
          {body}
        </span>
        {onToggleReaction && (
          <button
            type="button"
            className={s.reactionTrigger}
            aria-label="Add reaction"
            aria-expanded={pickerOpen}
            aria-haspopup="menu"
            onClick={() => {
              if (pickerOpen) {
                setPickerOpen(false);
              } else {
                openPicker();
              }
            }}
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.9"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="9" />
              <path d="M8.5 14.2s1.3 2 3.5 2 3.5-2 3.5-2" />
              <circle cx="9.25" cy="9.75" r="0.85" fill="currentColor" stroke="none" />
              <circle cx="14.75" cy="9.75" r="0.85" fill="currentColor" stroke="none" />
            </svg>
          </button>
        )}
        {onToggleReaction && pickerOpen && (
          <motion.div
            className={s.reactionPicker}
            data-side={pickerSide}
            role="toolbar"
            aria-label="React to message"
            initial={{ opacity: 0, y: pickerSide === "top" ? 4 : -4, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            transition={{ duration: 0.13, ease: [0.22, 1, 0.36, 1] }}
          >
            {MESSAGE_REACTION_EMOJIS.map((emoji) => (
              <button
                key={emoji}
                type="button"
                className={s.reactionPickerBtn}
                aria-label={`React with ${emoji}`}
                aria-pressed={myReaction === emoji}
                onClick={() => {
                  setPickerOpen(false);
                  onToggleReaction(emoji);
                }}
              >
                {emoji}
              </button>
            ))}
          </motion.div>
        )}
      </div>
      {hasReactions && (
        <div className={s.reactionRow}>
          {activeReactions.map((reaction) => {
            const tooltipText = formatReactorTooltip(reaction, currentUsername);
            return (
              <Tooltip
                key={reaction.emoji}
                text={tooltipText}
                placement="bottom"
                className={
                  reaction.reactedByMe
                    ? `${s.reactionChip} ${s.reactionChipActive}`
                    : s.reactionChip
                }
                aria-label={`${reaction.emoji} ${reaction.count}, ${tooltipText}`}
                aria-pressed={reaction.reactedByMe}
                onClick={
                  onToggleReaction
                    ? () => onToggleReaction(reaction.emoji)
                    : undefined
                }
              >
                <span className={s.reactionEmoji} aria-hidden="true">
                  {reaction.emoji}
                </span>
                <span className={s.reactionCount}>{reaction.count}</span>
              </Tooltip>
            );
          })}
        </div>
      )}
    </motion.div>
  );
});

export type MessageComposerProps = {
  label: string;
  placeholder: string;
  value: string;
  maxLength?: number;
  disabled?: boolean;
  canSubmit: boolean;
  isSending?: boolean;
  onChange: (next: string) => void;
  onSend: () => void;
};

/**
 * Canonical Spellwake pill chat composer shared across Messages, Trade Room,
 * Host / Table Lobby, Tournament Hub, and In-Game Table Chat.
 * Enter sends; Shift+Enter adds a line; typing in an IME never sends.
 */
export function MessageComposer({
  label,
  placeholder,
  value,
  maxLength,
  disabled = false,
  canSubmit,
  isSending = false,
  onChange,
  onSend,
}: MessageComposerProps): ReactElement {
  const ready = canSubmit && !disabled && !isSending;
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  const lastHeightRef = useRef<number | null>(null);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    if (value.length === 0 && lastHeightRef.current === null) return;
    el.style.height = "auto";
    const scrollH = el.scrollHeight;
    const nextHeight = Math.min(scrollH, 120);
    lastHeightRef.current = nextHeight;
    el.style.height = `${nextHeight}px`;
    el.style.overflowY = scrollH > 120 ? "auto" : "hidden";
  }, [value]);

  return (
    <div className={s.composerWrap}>
      <form
        className={s.composer}
        onSubmit={(event) => {
          event.preventDefault();
          if (ready) onSend();
        }}
      >
        <textarea
          ref={textareaRef}
          className={s.textarea}
          aria-label={label}
          placeholder={placeholder}
          rows={1}
          value={value}
          maxLength={maxLength}
          disabled={disabled}
          onChange={(event) => onChange(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              if (ready) onSend();
            }
          }}
        />
        <button
          type="submit"
          className={s.sendButton}
          aria-label="Send"
          disabled={!ready}
        >
          <Send aria-hidden="true" />
        </button>
      </form>
    </div>
  );
}

export type ConversationMessage = {
  id: string;
  kind?: "message" | "system";
  body: string;
  createdAt: string;
  /** Grouping key for consecutive messages (e.g. sender account ID or name). */
  senderKey: string;
  /** Optional display name shown above incoming bursts when `showSenderNames` is enabled. */
  senderName?: string;
  isMine: boolean;
  reactions?: readonly MessageReactionSummary[] | undefined;
};

/**
 * Canonical Spellwake conversation view — unified message list, timestamp
 * dividers, burst grouping, 30px incoming avatars, Option A reactions, and
 * pill composer shared across Messages, Trade Room, Table Lobby, Tournament
 * Hub, and Table Chat.
 */
export const MessageConversation = memo(function MessageConversation({
  messages,
  scrollRef,
  ariaLabel = "Messages",
  tabIndex,
  onScroll,
  loading = false,
  empty,
  beforeMessages,
  afterMessages,
  renderAvatar,
  showSenderNames = false,
  currentUsername,
  onToggleReaction,
  statusBar,
  composer,
  footer,
}: {
  messages: readonly ConversationMessage[];
  scrollRef?: RefObject<HTMLDivElement | null>;
  ariaLabel?: string;
  tabIndex?: number;
  onScroll?: UIEventHandler<HTMLDivElement>;
  loading?: boolean;
  empty?: ReactNode;
  beforeMessages?: ReactNode;
  afterMessages?: ReactNode;
  renderAvatar?: (msg: ConversationMessage) => ReactNode;
  /** Display sender usernames above incoming message bursts (for multiplayer/table chat). */
  showSenderNames?: boolean;
  currentUsername?: string | null | undefined;
  onToggleReaction?: ((messageId: string, emoji: MessageReactionEmoji) => void) | undefined;
  statusBar?: ReactNode;
  composer?: MessageComposerProps | null;
  footer?: ReactNode;
}): ReactElement {
  return (
    <div className={s.main}>
      <div
        ref={scrollRef}
        className={s.body}
        role="log"
        aria-label={ariaLabel}
        tabIndex={tabIndex}
        onScroll={onScroll}
      >
        {loading ? (
          <div className={s.empty}>
            <span className={s.spinner} aria-hidden="true" />
          </div>
        ) : (
          <>
            {beforeMessages}
            {messages.length === 0
              ? empty
              : messages.map((msg, idx) => {
                  if (msg.kind === "system") {
                    return (
                      <MessageSystemDivider key={msg.id}>
                        {msg.body}
                      </MessageSystemDivider>
                    );
                  }
                  const prev = idx > 0 ? messages[idx - 1] : null;
                  const next =
                    idx + 1 < messages.length ? messages[idx + 1] : null;
                  const currMs = Date.parse(msg.createdAt);
                  const prevMs = prev ? Date.parse(prev.createdAt) : null;
                  const nextMs = next ? Date.parse(next.createdAt) : null;
                  const showStamp =
                    !Number.isNaN(currMs) &&
                    (prevMs === null ||
                      Number.isNaN(prevMs) ||
                      currMs - prevMs >= STAMP_GAP_MS);
                  const samePrev =
                    !showStamp &&
                    prev?.kind !== "system" &&
                    prev?.senderKey === msg.senderKey &&
                    prevMs !== null &&
                    !Number.isNaN(currMs) &&
                    !Number.isNaN(prevMs) &&
                    currMs - prevMs < GROUP_GAP_MS;
                  const sameNext =
                    next?.kind !== "system" &&
                    next?.senderKey === msg.senderKey &&
                    nextMs !== null &&
                    !Number.isNaN(currMs) &&
                    !Number.isNaN(nextMs) &&
                    nextMs - currMs < GROUP_GAP_MS;
                  const groupPos: MessageGroupPosition =
                    samePrev && sameNext
                      ? "middle"
                      : samePrev
                        ? "last"
                        : sameNext
                          ? "first"
                          : "solo";

                  return (
                    <div key={msg.id}>
                      {showStamp && (
                        <MessageSystemDivider>
                          {formatRelativeStamp(msg.createdAt)}
                        </MessageSystemDivider>
                      )}
                      {showSenderNames &&
                        !msg.isMine &&
                        !samePrev &&
                        msg.senderName && (
                          <div className={s.senderLabel}>{msg.senderName}</div>
                        )}
                      <MessageBubble
                        body={msg.body}
                        isMine={msg.isMine}
                        groupPos={groupPos}
                        groupedWithNext={sameNext}
                        reactions={msg.reactions}
                        currentUsername={currentUsername}
                        onToggleReaction={
                          onToggleReaction
                            ? (emoji) => onToggleReaction(msg.id, emoji)
                            : undefined
                        }
                        avatar={
                          !msg.isMine && !sameNext && renderAvatar
                            ? renderAvatar(msg)
                            : undefined
                        }
                      />
                    </div>
                  );
                })}
            {afterMessages}
          </>
        )}
      </div>
      {statusBar}
      {composer && <MessageComposer {...composer} />}
      {footer}
    </div>
  );
});
