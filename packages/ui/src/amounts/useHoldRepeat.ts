import { useCallback, useEffect, useRef } from "react";
import type { MouseEvent, PointerEvent } from "react";

export interface HoldRepeatModifiers {
  shift: boolean;
  ctrlOrMeta: boolean;
}

export interface UseHoldRepeatOptions {
  /** Action invoked immediately on press and repeatedly while held. */
  onStep: (modifiers?: HoldRepeatModifiers) => void;
  /** Disables interaction and immediately cancels any active repeat loop. */
  disabled?: boolean;
  /** Whether holding the button repeats after `initialDelayMs`. Defaults to `true`. */
  repeat?: boolean;
  /** Hold duration in milliseconds before rapid repeat begins. Defaults to `500`. */
  initialDelayMs?: number;
  /** Stop event propagation on pointerdown and click (useful inside clickable rows). */
  stopPropagation?: boolean;
}

export interface HoldRepeatButtonProps {
  onPointerDown: (event: PointerEvent<HTMLButtonElement>) => void;
  onPointerUp: () => void;
  onPointerLeave: () => void;
  onPointerCancel: () => void;
  onBlur: () => void;
  onClick: (event: MouseEvent<HTMLButtonElement>) => void;
}

/**
 * Computes the next repeat interval (ms) for a held stepper button,
 * accelerating smoothly as the user keeps holding.
 */
export function holdRepeatIntervalMs(tickCount: number): number {
  if (tickCount < 6) return 90;
  if (tickCount < 16) return 50;
  return 28;
}

/**
 * Press-and-hold repeat handler for increment/decrement buttons.
 *
 * Fires immediately on primary pointer press (`pointerdown`) instead of
 * waiting for release, then repeats with smooth acceleration after
 * `initialDelayMs` while held. Suppresses the trailing `click` from the same
 * pointer interaction while keeping keyboard (`Enter`/`Space`) and
 * programmatic clicks working normally.
 */
export function useHoldRepeat({
  onStep,
  disabled = false,
  repeat = true,
  initialDelayMs = 500,
  stopPropagation = false,
}: UseHoldRepeatOptions): HoldRepeatButtonProps {
  const onStepRef = useRef(onStep);
  const disabledRef = useRef(disabled);
  const repeatRef = useRef(repeat);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const handledByPointerRef = useRef(false);

  onStepRef.current = onStep;
  disabledRef.current = disabled;
  repeatRef.current = repeat;

  const stopTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  useEffect(() => {
    if (disabled || !repeat) {
      stopTimer();
      if (disabled) handledByPointerRef.current = false;
    }
  }, [disabled, repeat, stopTimer]);

  useEffect(() => stopTimer, [stopTimer]);

  const scheduleTick = useCallback(
    (tickCount: number) => {
      timerRef.current = setTimeout(() => {
        if (disabledRef.current || !repeatRef.current) {
          stopTimer();
          return;
        }
        onStepRef.current();
        scheduleTick(tickCount + 1);
      }, holdRepeatIntervalMs(tickCount));
    },
    [stopTimer],
  );

  const onPointerDown = useCallback(
    (event: PointerEvent<HTMLButtonElement>) => {
      if (stopPropagation) event.stopPropagation();
      if (disabledRef.current || event.button !== 0) return;

      const modifiers: HoldRepeatModifiers = {
        shift: event.shiftKey,
        ctrlOrMeta: event.ctrlKey || event.metaKey,
      };
      stopTimer();
      handledByPointerRef.current = true;
      onStepRef.current(modifiers);

      if (repeatRef.current) {
        timerRef.current = setTimeout(() => {
          if (disabledRef.current || !repeatRef.current) {
            stopTimer();
            return;
          }
          onStepRef.current(modifiers);
          scheduleTick(1);
        }, initialDelayMs);
      }
    },
    [initialDelayMs, scheduleTick, stopPropagation, stopTimer],
  );

  const onPointerUp = useCallback(() => {
    stopTimer();
  }, [stopTimer]);

  const cancelPointer = useCallback(() => {
    stopTimer();
    handledByPointerRef.current = false;
  }, [stopTimer]);

  const onClick = useCallback(
    (event: MouseEvent<HTMLButtonElement>) => {
      if (stopPropagation) event.stopPropagation();
      // A cancelled drag may leave a handled press without a click.
      // Keyboard and programmatic clicks always have a zero click count.
      const duplicate = handledByPointerRef.current && event.detail > 0;
      handledByPointerRef.current = false;
      if (duplicate) return;
      if (disabledRef.current) return;
      onStepRef.current({
        shift: event.shiftKey,
        ctrlOrMeta: event.ctrlKey || event.metaKey,
      });
    },
    [stopPropagation],
  );

  return {
    onPointerDown,
    onPointerUp,
    // Touch releases can emit pointerleave before the synthesized click.
    // Stop repeating here, but keep suppressing that trailing click.
    onPointerLeave: stopTimer,
    onPointerCancel: cancelPointer,
    onBlur: cancelPointer,
    onClick,
  };
}
