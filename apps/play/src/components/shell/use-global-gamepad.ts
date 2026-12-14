import { useEffect, useRef } from "react";
import { useAtomValue } from "jotai";
import { useNavigate } from "react-router-dom";
import "./gamepad-focus.css";
import {
  clearGamepadFocusIndicator,
  navigateMenu,
  moveSpatialFocus,
  scrollActiveContainer,
  type SpatialDirection,
} from "../../lib/spatial-navigation";
import {
  activeControlsAtom,
  NAVIGATION_ACTIONS,
} from "../../match/controls";
import {
  getConnectedGamepads,
  readNormalizedGamepad,
  triggerGamepadRumble,
} from "../../match/gamepad-profiles";
import { ControlButtons, isDirectionBound, listenForControlKeys, resolveControlKey } from "../../match/control-input";
import { isGamepadCaptureActive, readStickOrDpadDirection } from "../../match/use-match-gamepad";

const REPEAT_INITIAL_MS = 300;
const REPEAT_STEP_MS = 130;

/**
 * Global 2D spatial controller navigation for AppShell menus, modals, shelves,
 * tables browser, lobbies, and overlays outside immersive match routes.
 */
export function useGlobalGamepad({
  disabled = false,
  canNavigateBack = false,
}: {
  /** Disable while an immersive match/replay screen owns controller input. */
  readonly disabled?: boolean;
  /** True on sub-routes (e.g. Deck Builder) where East/B may step back. */
  readonly canNavigateBack?: boolean;
}): void {
  const navigate = useNavigate();
  const controls = useAtomValue(activeControlsAtom);

  const stateRef = useRef({ disabled, controls, canNavigateBack, navigate });
  stateRef.current = { disabled, controls, canNavigateBack, navigate };

  useEffect(() => listenForControlKeys(event => {
    const cur = stateRef.current;
    if (cur.disabled || isGamepadCaptureActive()) return false;
    const action = resolveControlKey(cur.controls, NAVIGATION_ACTIONS, event);
    return action !== null && navigateMenu(action, () => {
      if (cur.canNavigateBack) void cur.navigate(-1);
    });
  }), []);

  // Clear the controller focus ring as soon as the player touches the mouse.
  useEffect(() => {
    const onPointer = (event: PointerEvent) => {
      if (event.pointerType === "mouse" || event.pointerType === "touch") {
        clearGamepadFocusIndicator();
      }
    };
    window.addEventListener("pointerdown", onPointer, { passive: true });
    window.addEventListener("pointermove", onPointer, { passive: true });
    return () => {
      window.removeEventListener("pointerdown", onPointer);
      window.removeEventListener("pointermove", onPointer);
    };
  }, []);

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
      for (const index of trackers.keys()) {
        if (!pads.some(pad => pad.index === index)) trackers.delete(index);
      }
      if (cur.disabled || isGamepadCaptureActive()) {
        for (const pad of pads) {
          const tracker = trackers.get(pad.index) ?? new ControlButtons();
          tracker.suppress(readNormalizedGamepad(pad).pressed);
          trackers.set(pad.index, tracker);
        }
        heldDir = null;
        frame = requestAnimationFrame(poll);
        return;
      }

      const now = performance.now();
      let combinedDir: SpatialDirection | null = null;
      let scrollY = 0;

      for (const pad of pads) {
        const state = readNormalizedGamepad(pad);
        const tracker = trackers.get(pad.index) ?? new ControlButtons();
        trackers.set(pad.index, tracker);
        const action = tracker.read(state.pressed, cur.controls, NAVIGATION_ACTIONS);
        if (action && navigateMenu(action, () => {
          if (cur.canNavigateBack) void cur.navigate(-1);
        }) && cur.controls.gamepadVibration) {
          triggerGamepadRumble(pad, { durationMs: 28, weak: 0.14, strong: 0.06 });
        }
        if (!combinedDir && !isDirectionBound(state.pressed, cur.controls, NAVIGATION_ACTIONS)) {
          combinedDir = readStickOrDpadDirection(state);
        }
        if (Math.abs(state.rightStickY) > 0.25) {
          scrollY += state.rightStickY * 14;
        }

      }

      if (combinedDir) {
        if (combinedDir !== heldDir) {
          moveSpatialFocus(combinedDir);
          heldDir = combinedDir;
          nextRepeatAt = now + REPEAT_INITIAL_MS;
        } else if (now >= nextRepeatAt) {
          moveSpatialFocus(combinedDir);
          nextRepeatAt = now + REPEAT_STEP_MS;
        }
      } else {
        heldDir = null;
      }

      if (Math.abs(scrollY) >= 0.5) {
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
