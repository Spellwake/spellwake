import {
  SEAT_VIEW_ACTION_IDS,
  type CameraControlActionId,
  type MatchControlActionId,
  type MatchControlsConfig,
} from "./controls";
import {
  getConnectedGamepads,
  readNormalizedGamepad,
  type GamepadLike,
} from "./gamepad-profiles";

const CAMERA_ACTIONS: readonly CameraControlActionId[] = [
  "view_home",
  "toggle_overview",
  "view_prev_seat",
  "view_next_seat",
  ...SEAT_VIEW_ACTION_IDS,
];

/**
 * Resolves the active gamepad action among `actionIds` from any connected
 * controller (standard, GameCube, Wii, Switch, PlayStation raw, or generic).
 * Modifier chords (e.g. `LT + A`) take precedence over single-button bindings.
 */
export function pressedGamepadAction<T extends MatchControlActionId>(
  pad: GamepadLike,
  controls: MatchControlsConfig,
  actionIds: readonly T[],
): T | null {
  const state = readNormalizedGamepad(pad);
  let single: T | null = null;
  for (const action of actionIds) {
    const binding = controls.bindings[action].gamepad;
    if (!binding || !state.pressed.has(binding.button)) continue;
    if (binding.modifier) {
      if (state.pressed.has(binding.modifier)) return action;
    } else {
      single ??= action;
    }
  }
  return single;
}

/** Resolves the currently held camera action for any supported controller. */
export function pressedCameraAction(
  pad: Pick<GamepadLike, "id" | "index" | "connected" | "mapping" | "buttons" | "axes"> | Pick<Gamepad, "mapping" | "buttons">,
  controls: MatchControlsConfig,
): CameraControlActionId | null {
  const fullPad: GamepadLike = {
    id: "id" in pad ? pad.id : "",
    index: "index" in pad ? pad.index : 0,
    connected: "connected" in pad ? pad.connected : true,
    mapping: pad.mapping,
    buttons: pad.buttons,
    axes: "axes" in pad ? pad.axes : [],
  };
  return pressedGamepadAction(fullPad, controls, CAMERA_ACTIONS);
}

/** Listen for camera actions from any connected controller while focused. */
export function listenForCameraGamepad(
  controls: () => MatchControlsConfig,
  change: (next: CameraControlActionId | null) => void,
  cancel: () => void,
  isPaused?: () => boolean,
): () => void {
  if (
    typeof navigator === "undefined" ||
    typeof navigator.getGamepads !== "function"
  ) {
    return () => {};
  }
  let frame = 0;
  let held: CameraControlActionId | null = null;
  let index: number | null = null;
  const stop = () => {
    cancelAnimationFrame(frame);
    frame = 0;
    if (held) cancel();
    held = null;
    index = null;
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
    if (isPaused?.()) {
      if (held) {
        cancel();
        held = null;
        index = null;
      }
      frame = requestAnimationFrame(poll);
      return;
    }
    if (index !== null && !pads.some((pad) => pad.index === index)) {
      if (held) cancel();
      held = null;
      index = null;
    }
    let next: CameraControlActionId | null = null;
    for (const pad of pads) {
      if (index !== null && index !== pad.index) continue;
      next = pressedCameraAction(pad, controls());
      if (next) {
        index = pad.index;
        break;
      }
    }
    if (held !== next) {
      if (held) change(null);
      if (next) change(next);
      else index = null;
      held = next;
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
    cancelAnimationFrame(frame);
  };
}
