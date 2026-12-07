import { useLayoutEffect, useRef, type ReactElement, type ReactNode } from "react";
import { motion } from "motion/react";
import { ArrowUp } from "@spellwake/ui/icons";
import * as s from "./messages.css";

export const GROUP_GAP_MS = 5 * 60 * 1000;
export const STAMP_GAP_MS = 15 * 60 * 1000;

export const exactTimeOf = (iso: string): string =>
  new Date(iso).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });

/** iOS-style relative timestamp divider for conversation bursts. */
export function formatRelativeStamp(iso: string): string {
  const date = new Date(iso);
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMin = Math.floor(diffMs / 60_000);
  if (diffMin < 1) return "Just now";
  if (diffMin < 60) return `${diffMin}m ago`;

  const clock = date.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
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
  const dayLabel = date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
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
 * Canonical Spellwake chat message bubble shared across Messages, Trade Room,
 * Host / Table Lobby, and In-Game Chat.
 */
export function MessageBubble({
  body,
  isMine,
  groupPos = "solo",
  groupedWithNext = false,
  title,
  avatar,
}: {
  body: string;
  isMine: boolean;
  groupPos?: MessageGroupPosition;
  groupedWithNext?: boolean;
  title?: string;
  /** Shown on the trailing incoming message in a burst; omit to render spacer. */
  avatar?: ReactNode;
}): ReactElement {
  return (
    <motion.div
      className={isMine ? `${s.message} ${s.mine}` : s.message}
      data-grouped={groupedWithNext ? "true" : undefined}
      initial={{ opacity: 0, y: 5, scale: 0.985 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
    >
      {!isMine &&
        (avatar ?? <span className={s.avatarSpacer} aria-hidden="true" />)}
      <span className={s.bubble} data-pos={groupPos} title={title}>
        {body}
      </span>
    </motion.div>
  );
}

/**
 * Canonical Spellwake pill chat composer shared across Messages, Trade Room,
 * Host / Table Lobby, and In-Game Chat.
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
}: {
  label: string;
  placeholder: string;
  value: string;
  maxLength?: number;
  disabled?: boolean;
  canSubmit: boolean;
  isSending?: boolean;
  onChange: (next: string) => void;
  onSend: () => void;
}): ReactElement {
  const ready = canSubmit && !disabled && !isSending;
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    const nextHeight = Math.min(el.scrollHeight, 120);
    el.style.height = `${nextHeight}px`;
    el.style.overflowY = el.scrollHeight > 120 ? "auto" : "hidden";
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
          <ArrowUp aria-hidden="true" />
        </button>
      </form>
    </div>
  );
}
