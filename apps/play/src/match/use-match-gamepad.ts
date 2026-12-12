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
import { pressedGamepadAction } from "./camera-gamepad";
import {
  matchControlsAtom,
  readMatchControls,
  type GamepadBinding,
  type GamepadButtonCode,
  type GameplayControlActionId,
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
  clearTabletopFocus,
  inspectFocusedTabletopCard,
  isTabletopItemFocused,
  moveTabletopFocus,
} from "./tabletop-focus";

const GAMEPLAY_ACTIONS: readonly GameplayControlActionId[] = [
  "toggle_hard_yield_eot",
  "toggle_smart_yield_eot",
  "toggle_full_control",
  "arm_full_control_once",
  "pass_or_resolve",
  "undo_mana",
  "cancel_yields",
];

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

function readStickOrDpadDirection(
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
  targetingActive = false,
  onPriorityCommand,
  onToggleSettings,
  onCloseOverlay,
  onCancelTargeting,
  onInspectCard,
}: {
  readonly viewerSeatId: string;
  readonly disabled?: boolean;
  readonly modalOpen?: boolean;
  readonly targetingActive?: boolean;
  readonly onPriorityCommand: (command: PriorityShortcutCommand) => void;
  readonly onToggleSettings: () => void;
  readonly onCloseOverlay: () => void;
  readonly onCancelTargeting?: (() => void) | undefined;
  readonly onInspectCard?: ((handle: string) => void) | undefined;
}): void {
  const storedControls = useAtomValue(matchControlsAtom);
  const controls: MatchControlsConfig = readMatchControls(storedControls);

  const stateRef = useRef({
    controls,
    viewerSeatId,
    disabled,
    modalOpen,
    targetingActive,
    onPriorityCommand,
    onToggleSettings,
    onCloseOverlay,
    onCancelTargeting,
    onInspectCard,
  });
  stateRef.current = {
    controls,
    viewerSeatId,
    disabled,
    modalOpen,
    targetingActive,
    onPriorityCommand,
    onToggleSettings,
    onCloseOverlay,
    onCancelTargeting,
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
    const prevPressed = new Map<number, Set<GamepadButtonCode>>();
    let heldDir: SpatialDirection | null = null;
    let nextRepeatAt = 0;

    const stop = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      prevPressed.clear();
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

      if (isGamepadCaptureActive()) {
        for (const pad of pads) {
          prevPressed.set(pad.index, new Set(readNormalizedGamepad(pad).pressed));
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
        const prev = prevPressed.get(pad.index) ?? new Set<GamepadButtonCode>();
        const justPressed = (code: GamepadButtonCode) =>
          state.pressed.has(code) && !prev.has(code);

        if (justPressed("menu")) {
          cur.onToggleSettings();
          if (cur.controls.gamepadVibration) {
            triggerGamepadRumble(pad, { durationMs: 35, weak: 0.16, strong: 0.08 });
          }
          prevPressed.set(pad.index, new Set(state.pressed));
          continue;
        }

        if (overlayActive) {
          if (justPressed("east")) {
            cur.onCloseOverlay();
          } else if (justPressed("south")) {
            activateFocusedElement();
          } else if (justPressed("lb")) {
            cycleScopedTabs(-1);
          } else if (justPressed("rb")) {
            cycleScopedTabs(1);
          }
          if (!combinedDir) {
            combinedDir = readStickOrDpadDirection(state);
          }
          if (Math.abs(state.rightStickY) > 0.25) {
            scrollY += state.rightStickY * 14;
          }
        } else if (!cur.disabled && !isEditableTarget(document.activeElement)) {
          if (!combinedDir) {
            combinedDir = readStickOrDpadDirection(state);
          }

          if (justPressed("r3") && inspectFocusedTabletopCard(cur.onInspectCard)) {
            prevPressed.set(pad.index, new Set(state.pressed));
            continue;
          }

          const action = pressedGamepadAction(
            pad,
            cur.controls,
            GAMEPLAY_ACTIONS,
          );
          if (action) {
            const binding = cur.controls.bindings[action].gamepad;
            if (binding && justPressed(binding.button)) {
              // When a tabletop card/permanent is focused, South activates that
              // card (cast/tap/target/attack) instead of passing priority, and
              // East cancels targeting or clears card focus before undoing mana.
              if (action === "pass_or_resolve" && isTabletopItemFocused()) {
                activateFocusedTabletopItem();
                if (cur.controls.gamepadVibration) {
                  triggerGamepadRumble(pad, { durationMs: 35, weak: 0.18, strong: 0.08 });
                }
              } else if (action === "undo_mana" && cur.targetingActive && cur.onCancelTargeting) {
                cur.onCancelTargeting();
              } else if (action === "undo_mana" && isTabletopItemFocused()) {
                clearTabletopFocus();
              } else {
                cur.onPriorityCommand({ kind: action });
                if (cur.controls.gamepadVibration) {
                  triggerGamepadRumble(pad, {
                    durationMs: action === "pass_or_resolve" ? 45 : 35,
                    weak: 0.2,
                    strong: 0.1,
                  });
                }
              }
            }
          }
        }

        prevPressed.set(pad.index, new Set(state.pressed));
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
