import {
  CAMERA_ACTIONS,
  MATCH_ACTIONS,
  type CameraControlActionId,
  type MatchControlsConfig,
} from "./controls";
import {
  getConnectedGamepads,
  readNormalizedGamepad,
} from "./gamepad-profiles";

import { ControlButtons } from "./control-input";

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
  const trackers = new Map<number, ControlButtons>();
  let held: CameraControlActionId | null = null;
  let index: number | null = null;
  const stop = () => {
    cancelAnimationFrame(frame);
    frame = 0;
    if (held) cancel();
    trackers.clear();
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
    const paused = isPaused?.();
    for (const id of trackers.keys()) {
      if (!pads.some(pad => pad.index === id)) trackers.delete(id);
    }
    if (index !== null && (paused || !trackers.has(index))) {
      if (held) cancel();
      held = null;
      index = null;
    }
    const config = controls();
    let next: CameraControlActionId | null = null;
    for (const pad of pads) {
      const tracker = trackers.get(pad.index) ?? new ControlButtons();
      trackers.set(pad.index, tracker);
      const { pressed } = readNormalizedGamepad(pad);
      if (paused || (index !== null && index !== pad.index)) {
        tracker.suppress(pressed);
        continue;
      }
      const action = tracker.read(pressed, config, MATCH_ACTIONS);
      const camera = CAMERA_ACTIONS.find(id => id === action);
      const binding = held && config.bindings[held].gamepad;
      if (camera) next = camera;
      else if (binding && pressed.has(binding.button) &&
          (!binding.modifier || pressed.has(binding.modifier))) next = held;
      if (next) index = pad.index;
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
