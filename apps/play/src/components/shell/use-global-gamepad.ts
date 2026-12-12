import { useEffect, useRef } from "react";
import { useAtomValue } from "jotai";
import { useNavigate } from "react-router-dom";
import "./gamepad-focus.css";
import {
  activateFocusedElement,
  clearGamepadFocusIndicator,
  cycleRailSections,
  cycleScopedTabs,
  dismissTopOverlay,
  hasOpenUiOverlay,
  moveSpatialFocus,
  scrollActiveContainer,
  type SpatialDirection,
} from "../../lib/spatial-navigation";
import {
  matchControlsAtom,
  readMatchControls,
  type GamepadButtonCode,
} from "../../match/controls";
import {
  getConnectedGamepads,
  readNormalizedGamepad,
  triggerGamepadRumble,
  type NormalizedGamepadState,
} from "../../match/gamepad-profiles";
import { isGamepadCaptureActive } from "../../match/use-match-gamepad";

const STICK_NAV_THRESHOLD = 0.55;
const REPEAT_INITIAL_MS = 300;
const REPEAT_STEP_MS = 130;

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
  const storedControls = useAtomValue(matchControlsAtom);
  const vibration = readMatchControls(storedControls).gamepadVibration;

  const stateRef = useRef({
    disabled,
    canNavigateBack,
    vibration,
    navigate,
  });
  stateRef.current = { disabled, canNavigateBack, vibration, navigate };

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
      if (cur.disabled || isGamepadCaptureActive()) {
        for (const pad of pads) {
          prevPressed.set(pad.index, new Set(readNormalizedGamepad(pad).pressed));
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
        const prev = prevPressed.get(pad.index) ?? new Set<GamepadButtonCode>();
        const justPressed = (code: GamepadButtonCode) =>
          state.pressed.has(code) && !prev.has(code);

        if (justPressed("south")) {
          if (activateFocusedElement() && cur.vibration) {
            triggerGamepadRumble(pad, { durationMs: 28, weak: 0.14, strong: 0.06 });
          }
        } else if (justPressed("east")) {
          if (!dismissTopOverlay() && cur.canNavigateBack && !hasOpenUiOverlay()) {
            void cur.navigate(-1);
          }
        } else if (justPressed("lb")) {
          cycleScopedTabs(-1);
        } else if (justPressed("rb")) {
          cycleScopedTabs(1);
        } else if (justPressed("lt")) {
          cycleRailSections(-1);
        } else if (justPressed("rt")) {
          cycleRailSections(1);
        }

        if (!combinedDir) {
          combinedDir = readStickOrDpadDirection(state);
        }
        if (Math.abs(state.rightStickY) > 0.25) {
          scrollY += state.rightStickY * 14;
        }

        prevPressed.set(pad.index, new Set(state.pressed));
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
