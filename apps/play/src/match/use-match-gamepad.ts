import { useEffect, useRef, useState } from "react";
import { useAtomValue } from "jotai";
import {
  activateFocusedElement,
  cycleScopedTabs,
  hasOpenUiOverlay,
  moveSpatialFocus,
  scrollActiveContainer,
  type SpatialDirection,
} from "../lib/spatial-navigation";
import { ControlButtons, isDirectionBound } from "./control-input";
import {
  activeControlsAtom,
  MATCH_ACTIONS,
  NAVIGATION_ACTIONS,
  SETTINGS_ACTIONS,
  PRIORITY_ACTIONS,
  type GamepadBinding,
  type GamepadButtonCode,
  type MatchControlsConfig,
} from "./controls";
import {
  ALL_GAMEPAD_BUTTONS,
  GAMEPAD_MODIFIER_BUTTONS,
  describeConnectedController,
  getConnectedGamepads,
  readNormalizedGamepad,
  triggerGamepadRumble,
  type ConnectedControllerInfo,
  type NormalizedGamepadState,
} from "./gamepad-profiles";
import {
  isEditableTarget,
  type PriorityShortcutCommand,
} from "./priority-shortcuts";
import {
  activateFocusedTabletopItem,
  inspectFocusedTabletopCard,
  isTabletopItemFocused,
  moveTabletopFocus,
} from "./tabletop-focus";

const MODIFIER_SET = new Set<GamepadButtonCode>(GAMEPAD_MODIFIER_BUTTONS);
const STICK_NAV_THRESHOLD = 0.55;
const REPEAT_INITIAL_MS = 290;
const REPEAT_STEP_MS = 135;

let gamepadCaptureDepth = 0;

/** True while the Controls panel is actively listening for a controller button rebind. */
export function isGamepadCaptureActive(): boolean {
  return gamepadCaptureDepth > 0;
}

/** Pauses live match/camera gamepad triggers while capturing a new button binding. */
export function enterGamepadCapture(): () => void {
  gamepadCaptureDepth += 1;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    gamepadCaptureDepth = Math.max(0, gamepadCaptureDepth - 1);
  };
}

function readConnectedControllerList(): readonly ConnectedControllerInfo[] {
  return getConnectedGamepads().map((pad) => describeConnectedController(pad));
}

function sameControllerList(
  a: readonly ConnectedControllerInfo[],
  b: readonly ConnectedControllerInfo[],
): boolean {
  if (a.length !== b.length) return false;
  return a.every(
    (item, idx) =>
      item.index === b[idx]?.index &&
      item.id === b[idx]?.id &&
      item.profile === b[idx]?.profile,
  );
}

/**
 * Reactive hook reporting all connected Xbox, PlayStation, Nintendo Switch,
 * GameCube, Wii, and generic controllers.
 */
export function useConnectedControllers(): readonly ConnectedControllerInfo[] {
  const [controllers, setControllers] = useState<
    readonly ConnectedControllerInfo[]
  >(() => readConnectedControllerList());

  useEffect(() => {
    const sync = () => {
      const next = readConnectedControllerList();
      setControllers((current) =>
        sameControllerList(current, next) ? current : next,
      );
    };
    sync();
    window.addEventListener("gamepadconnected", sync);
    window.addEventListener("gamepaddisconnected", sync);
    window.addEventListener("focus", sync);
    return () => {
      window.removeEventListener("gamepadconnected", sync);
      window.removeEventListener("gamepaddisconnected", sync);
      window.removeEventListener("focus", sync);
    };
  }, []);

  return controllers;
}

/**
 * Interactive controller binding capture loop. Ignores buttons already held
 * when capture started, and supports both single buttons and modifier+button
 * chords (e.g. `LT + A`, `LB + X`).
 */
export function listenForGamepadBindingCapture(
  onCaptured: (binding: GamepadBinding) => void,
): () => void {
  const exitCapture = enterGamepadCapture();
  if (
    typeof navigator === "undefined" ||
    typeof navigator.getGamepads !== "function"
  ) {
    return exitCapture;
  }

  let frame = 0;
  let active = true;
  const initiallyHeld = new Map<number, Set<GamepadButtonCode>>();
  let pendingModifier: {
    readonly padIndex: number;
    readonly button: NonNullable<GamepadBinding["modifier"]>;
  } | null = null;

  for (const pad of getConnectedGamepads()) {
    const state = readNormalizedGamepad(pad);
    initiallyHeld.set(pad.index, new Set(state.pressed));
  }

  const finish = (binding: GamepadBinding) => {
    if (!active) return;
    active = false;
    cancelAnimationFrame(frame);
    exitCapture();
    onCaptured(binding);
  };

  const poll = () => {
    if (!active) return;
    frame = 0;
    const pads = getConnectedGamepads();

    for (const pad of pads) {
      const state = readNormalizedGamepad(pad);
      let heldAtStart = initiallyHeld.get(pad.index);
      if (!heldAtStart) {
        heldAtStart = new Set<GamepadButtonCode>();
        initiallyHeld.set(pad.index, heldAtStart);
      }

      for (const code of [...heldAtStart]) {
        if (!state.pressed.has(code)) {
          heldAtStart.delete(code);
        }
      }

      const freshButtons = ALL_GAMEPAD_BUTTONS.filter(
        (code) => state.pressed.has(code) && !heldAtStart.has(code),
      );

      if (pendingModifier && pendingModifier.padIndex === pad.index) {
        const secondary = freshButtons.find(
          (code) => code !== pendingModifier?.button,
        );
        if (secondary) {
          finish({
            button: secondary,
            modifier: pendingModifier.button,
          });
          return;
        }
        if (!state.pressed.has(pendingModifier.button)) {
          finish({ button: pendingModifier.button });
          return;
        }
        continue;
      }

      if (freshButtons.length === 0) continue;

      const nonModifier = freshButtons.find((code) => !MODIFIER_SET.has(code));
      const modifier = freshButtons.find((code) => MODIFIER_SET.has(code)) as
        | NonNullable<GamepadBinding["modifier"]>
        | undefined;

      if (nonModifier && modifier) {
        finish({ button: nonModifier, modifier });
        return;
      }
      if (nonModifier) {
        finish({ button: nonModifier });
        return;
      }
      if (modifier) {
        pendingModifier = { padIndex: pad.index, button: modifier };
      }
    }

    frame = requestAnimationFrame(poll);
  };

  frame = requestAnimationFrame(poll);
  return () => {
    active = false;
    cancelAnimationFrame(frame);
    exitCapture();
  };
}

export function readStickOrDpadDirection(
  state: NormalizedGamepadState,
): SpatialDirection | null {
  if (state.pressed.has("dpad_up")) return "up";
  if (state.pressed.has("dpad_down")) return "down";
  if (state.pressed.has("dpad_left")) return "left";
  if (state.pressed.has("dpad_right")) return "right";
  const ax = state.leftStickX;
  const ay = state.leftStickY;
  if (Math.abs(ax) < STICK_NAV_THRESHOLD && Math.abs(ay) < STICK_NAV_THRESHOLD) {
    return null;
  }
  if (Math.abs(ax) >= Math.abs(ay)) {
    return ax > 0 ? "right" : "left";
  }
  return ay > 0 ? "down" : "up";
}

/**
 * Live match controller hook supporting Xbox, PlayStation, Nintendo Switch,
 * GameCube, Wii, and generic controllers:
 * - Tabletop zone focus (Hand -> Your Lands -> Your Creatures -> Stack -> Opponent Board -> Seat Bar)
 * - Card activation (A/✕), card inspect (R3), targeting/focus cancel (B/○)
 * - Priority commands when no tabletop card is focused
 * - Full 2D spatial navigation + LB/RB tab switching + Right Stick scrolling inside dialogs
 */
export function useMatchGamepad({
  viewerSeatId,
  disabled = false,
  modalOpen = false,
  settingsOpen = false,
  onPriorityCommand,
  onToggleSettings,
  onToggleChat,
  onCloseOverlay,
  onInspectCard,
}: {
  readonly viewerSeatId: string;
  readonly disabled?: boolean;
  readonly modalOpen?: boolean;
  readonly settingsOpen?: boolean;
  readonly onPriorityCommand: (command: PriorityShortcutCommand) => void;
  readonly onToggleSettings: () => void;
  readonly onToggleChat: () => void;
  readonly onCloseOverlay: () => void;
  readonly onInspectCard?: ((handle: string) => void) | undefined;
}): void {
  const controls: MatchControlsConfig = useAtomValue(activeControlsAtom);

  const stateRef = useRef({
    controls,
    viewerSeatId,
    disabled,
    modalOpen,
    settingsOpen,
    onPriorityCommand,
    onToggleSettings,
    onToggleChat,
    onCloseOverlay,
    onInspectCard,
  });
  stateRef.current = {
    controls,
    viewerSeatId,
    disabled,
    modalOpen,
    settingsOpen,
    onPriorityCommand,
    onToggleSettings,
    onToggleChat,
    onCloseOverlay,
    onInspectCard,
  };

  useEffect(() => {
    if (
      typeof navigator === "undefined" ||
      typeof navigator.getGamepads !== "function"
    ) {
      return;
    }

    let frame = 0;
    const trackers = new Map<number, ControlButtons>();
    let heldDir: SpatialDirection | null = null;
    let nextRepeatAt = 0;

    const stop = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      trackers.clear();
      heldDir = null;
    };

    const poll = () => {
      frame = 0;
      if (!document.hasFocus() || document.hidden) {
        stop();
        return;
      }
      const pads = getConnectedGamepads();
      if (pads.length === 0) {
        stop();
        return;
      }

      const cur = stateRef.current;
      const now = performance.now();

      for (const index of trackers.keys()) {
        if (!pads.some(pad => pad.index === index)) trackers.delete(index);
      }
      if (isGamepadCaptureActive()) {
        for (const pad of pads) {
          const tracker = trackers.get(pad.index) ?? new ControlButtons();
          tracker.suppress(readNormalizedGamepad(pad).pressed);
          trackers.set(pad.index, tracker);
        }
        heldDir = null;
        frame = requestAnimationFrame(poll);
        return;
      }

      const overlayActive = cur.modalOpen || hasOpenUiOverlay();
      let combinedDir: SpatialDirection | null = null;
      let scrollY = 0;

      for (const pad of pads) {
        const state = readNormalizedGamepad(pad);
        const tracker = trackers.get(pad.index) ?? new ControlButtons();
        trackers.set(pad.index, tracker);
        const actions = cur.settingsOpen ? SETTINGS_ACTIONS : overlayActive ? NAVIGATION_ACTIONS : MATCH_ACTIONS;
        const action = tracker.read(state.pressed, cur.controls, actions);
        if (!combinedDir && !isDirectionBound(state.pressed, cur.controls, actions)) {
          combinedDir = readStickOrDpadDirection(state);
        }
        if (overlayActive) {
          if (action === "toggle_settings") cur.onToggleSettings();
          else if (action === "back") cur.onCloseOverlay();
          else if (action === "confirm") activateFocusedElement();
          else if (action === "previous_tab") cycleScopedTabs(-1);
          else if (action === "next_tab") cycleScopedTabs(1);
          if (Math.abs(state.rightStickY) > 0.25) scrollY += state.rightStickY * 14;
          continue;
        }
        if (isEditableTarget(document.activeElement)) continue;
        if (action === "toggle_settings") cur.onToggleSettings();
        else if (action === "toggle_chat") cur.onToggleChat();
        else if (cur.disabled || !action) continue;
        else if (action === "inspect_focused") inspectFocusedTabletopCard(cur.onInspectCard);
        else if (action === "pass_or_resolve" && isTabletopItemFocused()) {
          activateFocusedTabletopItem();
        } else {
          const kind = PRIORITY_ACTIONS.find(id => id === action);
          if (!kind) continue;
          cur.onPriorityCommand({ kind });
        }
        if (cur.controls.gamepadVibration) {
          triggerGamepadRumble(pad, {
            durationMs: action === "pass_or_resolve" ? 45 : 35,
            weak: 0.2, strong: 0.1,
          });
        }
      }

      if (combinedDir) {
        const runMove = () => {
          if (overlayActive) {
            moveSpatialFocus(combinedDir!);
          } else if (!cur.disabled && !isEditableTarget(document.activeElement)) {
            moveTabletopFocus(combinedDir!, cur.viewerSeatId);
          }
        };
        if (combinedDir !== heldDir) {
          runMove();
          heldDir = combinedDir;
          nextRepeatAt = now + REPEAT_INITIAL_MS;
        } else if (now >= nextRepeatAt) {
          runMove();
          nextRepeatAt = now + REPEAT_STEP_MS;
        }
      } else {
        heldDir = null;
      }

      if (overlayActive && Math.abs(scrollY) >= 0.5) {
        scrollActiveContainer(scrollY);
      }

      frame = requestAnimationFrame(poll);
    };

    const start = () => {
      if (!frame) frame = requestAnimationFrame(poll);
    };

    window.addEventListener("gamepadconnected", start);
    window.addEventListener("focus", start);
    window.addEventListener("blur", stop);
    start();

    return () => {
      window.removeEventListener("gamepadconnected", start);
      window.removeEventListener("focus", start);
      window.removeEventListener("blur", stop);
      stop();
    };
  }, []);
}
