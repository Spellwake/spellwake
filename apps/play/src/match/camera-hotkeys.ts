import { useCallback, useEffect, useMemo, useRef } from "react";
import { listenForCameraGamepad } from "./camera-gamepad";
import { isGamepadCaptureActive } from "./use-match-gamepad";
import { useAtomValue } from "jotai";
import {
  CAMERA_PEEK_HOLD_MS,
  SEAT_VIEW_ACTION_IDS,
  inferEventCode,
  matchActionBinding,
  matchControlsAtom,
  readMatchControls,
  type CameraControlActionId,
  type MatchControlsConfig,
} from "./controls";
import {
  isEditableTarget,
  isInteractiveTarget,
  type KeyboardEventLike,
} from "./priority-shortcuts";
import type { TableView } from "./table-model";

/** Minimal seat info needed for seat-bar camera hotkeys. */
export interface CameraHotkeySeat {
  readonly seatId: string;
  readonly eliminated?: boolean;
}

/** In-flight hold-to-peek state while a seat or overview key is held down. */
export interface ActiveCameraPeek {
  readonly actionId: CameraControlActionId;
  readonly keyCode: string;
  readonly targetView: TableView;
  readonly previousView: TableView;
  readonly startedAt: number;
}

export interface CameraHotkeyTransition {
  readonly matched: boolean;
  readonly nextView: TableView | null;
  readonly nextPeek: ActiveCameraPeek | null;
}

function sameTableView(a: TableView, b: TableView): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "overview" && b.kind === "overview") return true;
  if (a.kind === "seat" && b.kind === "seat") return a.seatId === b.seatId;
  return false;
}

function resolveCameraAction(
  event: KeyboardEventLike,
  controls: MatchControlsConfig,
): CameraControlActionId | null {
  if (matchActionBinding(event, controls.bindings.view_home)) {
    return "view_home";
  }
  if (matchActionBinding(event, controls.bindings.toggle_overview)) {
    return "toggle_overview";
  }
  if (matchActionBinding(event, controls.bindings.view_prev_seat)) {
    return "view_prev_seat";
  }
  if (matchActionBinding(event, controls.bindings.view_next_seat)) {
    return "view_next_seat";
  }
  for (const actionId of SEAT_VIEW_ACTION_IDS) {
    if (matchActionBinding(event, controls.bindings[actionId])) {
      return actionId;
    }
  }
  return null;
}

/**
 * Pure keydown transition for seat and overview camera hotkeys.
 * Supports `"smart"` (tap to lock, hold >= 185 ms to peek and return on release),
 * `"hold"` (hold to peek), and `"toggle"` (tap to switch).
 */
export function handleCameraHotkeyDown(
  event: KeyboardEventLike,
  params: {
    readonly controls: MatchControlsConfig;
    readonly seats: readonly CameraHotkeySeat[];
    readonly viewerSeatId: string;
    readonly currentView: TableView;
    readonly overviewOrigin?: string;
    readonly currentPeek: ActiveCameraPeek | null;
    readonly now: number;
    readonly disabled?: boolean;
  },
): CameraHotkeyTransition {
  if (params.disabled || event.repeat || isEditableTarget(event.target)) {
    return { matched: false, nextView: null, nextPeek: params.currentPeek };
  }

  const actionId = resolveCameraAction(event, params.controls);
  if (!actionId) {
    return { matched: false, nextView: null, nextPeek: params.currentPeek };
  }

  const eventCode = inferEventCode(event);
  if (
    (eventCode === "Space" || eventCode === "Enter") &&
    isInteractiveTarget(event.target)
  ) {
    return { matched: false, nextView: null, nextPeek: params.currentPeek };
  }

  return pressCameraAction(actionId, eventCode, params);
}

function pressCameraAction(
  actionId: CameraControlActionId,
  eventCode: string,
  params: Parameters<typeof handleCameraHotkeyDown>[1],
): CameraHotkeyTransition {
  const homeView: TableView = { kind: "seat", seatId: params.viewerSeatId };

  if (actionId === "view_home") {
    return {
      matched: true,
      nextView: homeView,
      nextPeek: null,
    };
  }

  const behavior = params.controls.seatCameraBehavior;

  if (actionId === "toggle_overview") {
    if (params.currentView.kind === "overview") {
      return {
        matched: true,
        nextView:
          params.overviewOrigin &&
          params.seats.some((s) => s.seatId === params.overviewOrigin)
            ? { kind: "seat", seatId: params.overviewOrigin }
            : homeView,
        nextPeek: null,
      };
    }
    const targetView: TableView = { kind: "overview" };
    if (behavior === "toggle") {
      return { matched: true, nextView: targetView, nextPeek: null };
    }
    return {
      matched: true,
      nextView: targetView,
      nextPeek: {
        actionId,
        keyCode: eventCode,
        targetView,
        previousView: params.currentPeek?.previousView ?? params.currentView,
        startedAt: params.now,
      },
    };
  }

  if (actionId === "view_prev_seat" || actionId === "view_next_seat") {
    const activeSeats = params.seats.filter((s) => !s.eliminated);
    if (activeSeats.length <= 1) {
      return { matched: false, nextView: null, nextPeek: params.currentPeek };
    }
    const currentSeatId =
      params.currentView.kind === "seat"
        ? params.currentView.seatId
        : (params.overviewOrigin ?? params.viewerSeatId);
    const currentIdx = Math.max(
      0,
      activeSeats.findIndex((s) => s.seatId === currentSeatId),
    );
    const delta = actionId === "view_next_seat" ? 1 : -1;
    const nextIdx =
      (currentIdx + delta + activeSeats.length) % activeSeats.length;
    const targetSeat = activeSeats[nextIdx];
    if (!targetSeat) {
      return { matched: false, nextView: null, nextPeek: params.currentPeek };
    }
    const targetView: TableView = { kind: "seat", seatId: targetSeat.seatId };
    if (behavior === "toggle") {
      return { matched: true, nextView: targetView, nextPeek: null };
    }
    const previousView = params.currentPeek?.previousView ?? params.currentView;
    return {
      matched: true,
      nextView: targetView,
      nextPeek: {
        actionId,
        keyCode: eventCode,
        targetView,
        previousView,
        startedAt: params.now,
      },
    };
  }

  const seatIndex = SEAT_VIEW_ACTION_IDS.indexOf(actionId);
  const seat = seatIndex >= 0 ? params.seats[seatIndex] : undefined;
  if (!seat || seat.eliminated) {
    return { matched: false, nextView: null, nextPeek: params.currentPeek };
  }

  const targetView: TableView = { kind: "seat", seatId: seat.seatId };

  if (behavior === "toggle") {
    const nextView = sameTableView(params.currentView, targetView)
      ? homeView
      : targetView;
    return { matched: true, nextView, nextPeek: null };
  }

  const previousView = params.currentPeek?.previousView ?? params.currentView;
  return {
    matched: true,
    nextView: targetView,
    nextPeek: {
      actionId,
      keyCode: eventCode,
      targetView,
      previousView,
      startedAt: params.now,
    },
  };
}

/**
 * Pure keyup transition for releasing a held seat or overview hotkey.
 * Matches physical `event.code` without requiring modifiers to remain held, so
 * releasing Shift slightly before the digit key still restores the prior view.
 */
export function handleCameraHotkeyUp(
  event: KeyboardEventLike,
  params: {
    readonly controls: MatchControlsConfig;
    readonly viewerSeatId: string;
    readonly currentPeek: ActiveCameraPeek | null;
    readonly now: number;
  },
): CameraHotkeyTransition {
  return releaseCameraAction(inferEventCode(event), params);
}

function releaseCameraAction(
  code: string,
  params: Parameters<typeof handleCameraHotkeyUp>[1],
): CameraHotkeyTransition {
  const peek = params.currentPeek;
  if (!peek) {
    return { matched: false, nextView: null, nextPeek: null };
  }
  if (code !== peek.keyCode) {
    return { matched: false, nextView: null, nextPeek: peek };
  }

  const behavior = params.controls.seatCameraBehavior;
  if (behavior === "hold") {
    return {
      matched: true,
      nextView: peek.previousView,
      nextPeek: null,
    };
  }

  if (behavior === "smart") {
    const elapsed = params.now - peek.startedAt;
    if (elapsed >= CAMERA_PEEK_HOLD_MS) {
      return {
        matched: true,
        nextView: peek.previousView,
        nextPeek: null,
      };
    }
    // Quick tap on the seat already in view returns to the viewer's own board.
    if (
      peek.actionId !== "toggle_overview" &&
      sameTableView(peek.previousView, peek.targetView)
    ) {
      return {
        matched: true,
        nextView: { kind: "seat", seatId: params.viewerSeatId },
        nextPeek: null,
      };
    }
    return {
      matched: true,
      nextView: null,
      nextPeek: null,
    };
  }

  return { matched: false, nextView: null, nextPeek: null };
}

/** Cancels an active peek (e.g. on window blur) and restores the prior view. */
export function cancelActiveCameraPeek(
  currentPeek: ActiveCameraPeek | null,
): TableView | null {
  return currentPeek ? currentPeek.previousView : null;
}

/**
 * Shared tabletop camera hotkey hook for Match, Replay, and Spectator routes.
 */
export function useTableCameraHotkeys({
  seats,
  viewerSeatId,
  currentView,
  onChangeView,
  disabled = false,
}: {
  readonly seats: readonly CameraHotkeySeat[];
  readonly viewerSeatId: string;
  readonly currentView: TableView;
  readonly onChangeView: (next: TableView) => void;
  readonly disabled?: boolean;
}): { visit: (next: TableView) => void; toggleOverview: () => void } {
  const storedControls = useAtomValue(matchControlsAtom);
  const controls = useMemo(
    () => readMatchControls(storedControls),
    [storedControls],
  );
  const origin = useRef(viewerSeatId);
  if (currentView.kind === "seat") origin.current = currentView.seatId;

  const peekRef = useRef<ActiveCameraPeek | null>(null);
  const stateRef = useRef({
    controls,
    seats,
    viewerSeatId,
    currentView,
    onChangeView,
    disabled,
  });
  stateRef.current = {
    controls,
    seats,
    viewerSeatId,
    currentView,
    onChangeView,
    disabled,
  };

  useEffect(() => {
    if (disabled && peekRef.current) {
      const restored = cancelActiveCameraPeek(peekRef.current);
      peekRef.current = null;
      if (restored) {
        stateRef.current.onChangeView(restored);
      }
    }
  }, [disabled]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const cur = stateRef.current;
      if (event.defaultPrevented) return;
      const transition = handleCameraHotkeyDown(event, {
        overviewOrigin: origin.current,
        controls: cur.controls,
        seats: cur.seats,
        viewerSeatId: cur.viewerSeatId,
        currentView: cur.currentView,
        currentPeek: peekRef.current,
        now: performance.now(),
        disabled: cur.disabled,
      });
      if (!transition.matched) return;
      event.preventDefault();
      peekRef.current = transition.nextPeek;
      if (transition.nextView) {
        cur.onChangeView(transition.nextView);
      }
    };

    const onKeyUp = (event: KeyboardEvent) => {
      const cur = stateRef.current;
      const transition = handleCameraHotkeyUp(event, {
        controls: cur.controls,
        viewerSeatId: cur.viewerSeatId,
        currentPeek: peekRef.current,
        now: performance.now(),
      });
      if (!transition.matched) return;
      peekRef.current = transition.nextPeek;
      if (transition.nextView) {
        cur.onChangeView(transition.nextView);
      }
    };

    const onBlur = () => {
      const restored = cancelActiveCameraPeek(peekRef.current);
      peekRef.current = null;
      if (restored) {
        stateRef.current.onChangeView(restored);
      }
    };

    const cancelPeek = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !peekRef.current) return;
      event.preventDefault();
      event.stopPropagation();
      onBlur();
    };
    // The tabletop cancels its drag on the same capture phase. Let both
    // listeners unwind before the gameplay shortcuts can consume Escape.
    window.addEventListener("keydown", cancelPeek, true);
    const detachPad = listenForCameraGamepad(
      () => stateRef.current.controls,
      (action) => {
        const cur = stateRef.current;
        if (cur.disabled || isEditableTarget(document.activeElement)) {
          if (peekRef.current?.keyCode === "gamepad") onBlur();
          return;
        }
        const params = {
          ...cur,
          currentPeek: peekRef.current,
          now: performance.now(),
          overviewOrigin: origin.current,
        };
        const transition = action
          ? pressCameraAction(action, "gamepad", params)
          : releaseCameraAction("gamepad", params);
        if (!transition.matched) return;
        peekRef.current = transition.nextPeek;
        if (transition.nextView) cur.onChangeView(transition.nextView);
      },
      () => {
        if (peekRef.current?.keyCode === "gamepad") onBlur();
      },
      isGamepadCaptureActive,
    );
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", cancelPeek, true);
      detachPad();
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  // A deliberate pointer choice while holding an overview key commits the
  // selected destination. Releasing the key must not rewind that choice.
  const visit = useCallback((next: TableView) => {
    peekRef.current = null;
    stateRef.current.onChangeView(next);
  }, []);
  const toggleOverview = useCallback(() => {
    const cur = stateRef.current;
    const seatId = cur.seats.some((s) => s.seatId === origin.current)
      ? origin.current
      : cur.viewerSeatId;
    visit(
      cur.currentView.kind === "overview"
        ? { kind: "seat", seatId }
        : { kind: "overview" },
    );
  }, [visit]);
  return { visit, toggleOverview };
}
