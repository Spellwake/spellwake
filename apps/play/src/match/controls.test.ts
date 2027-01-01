import { describe, expect, it } from "bun:test";
import {
  CAMERA_PEEK_HOLD_MS,
  MATCH_ACTIONS,
  DEFAULT_MATCH_CONTROLS,
  captureControlChordOnKeyUp,
  captureKeyBindingOnKeyDown,
  detectGamepadGlyphFamily,
  formatKeyBinding,
  hasCustomMatchControls,
  isMatchControlCustomized,
  isMatchGamepadControlCustomized,
  matchKeyBinding,
  readMatchControls,
  rebindMatchControl,
  rebindMatchGamepadControl,
  resetMatchControl,
  resetMatchGamepadControl,
} from "./controls";
import {
  detectControllerFamily,
  detectControllerProfile,
  formatGamepadBinding,
  readNormalizedGamepad,
  type GamepadLike,
} from "./gamepad-profiles";
import { ControlButtons } from "./control-input";
import {
  cancelActiveCameraPeek,
  handleCameraHotkeyDown,
  handleCameraHotkeyUp,
} from "./camera-hotkeys";
import { resolvePriorityShortcut } from "./priority-shortcuts";
import type { TableView } from "./table-model";

const baseEvent = {
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  repeat: false,
};

describe("match controls schema & persistence", () => {
  it("falls back cleanly when stored data is null, corrupt, or partial", () => {
    expect(readMatchControls(null)).toEqual(DEFAULT_MATCH_CONTROLS);
    expect(readMatchControls("broken")).toEqual(DEFAULT_MATCH_CONTROLS);

    const parsed = readMatchControls({
      gamepadGlyphOverride: "playstation",
      gamepadVibration: false,
      bindings: {
        toggle_overview: {
          keyboard: { code: "Tab" },
          gamepad: { button: "menu", modifier: "lb" },
        },
        view_seat_1: {
          keyboard: { code: "" }, // invalid -> falls back to default Shift+1
        },
        undo_mana: {
          keyboard: null, // explicitly unbound
        },
      },
    });
    expect(parsed.gamepadGlyphOverride).toBe("playstation");
    expect(parsed.gamepadVibration).toBe(false);
    expect(parsed.bindings.toggle_overview.keyboard).toEqual({ code: "Tab" });
    expect(parsed.bindings.toggle_overview.gamepad).toEqual({
      button: "menu",
      modifier: "lb",
    });
    expect(parsed.bindings.view_seat_1.keyboard).toEqual({
      code: "Digit1",
      shift: true,
    });
    expect(parsed.bindings.undo_mana.keyboard).toBeNull();
  });

  it("ignores retired camera modes and defaults to automatic button prompts", () => {
    for (const seatCameraBehavior of ["toggle", "hold", "smart"]) {
      const controls = readMatchControls({ seatCameraBehavior });
      expect(controls).toEqual(DEFAULT_MATCH_CONTROLS);
      expect(controls.gamepadGlyphOverride).toBe("auto");
      expect(hasCustomMatchControls(controls)).toBe(false);
    }
    const custom = readMatchControls({ seatCameraBehavior: "hold", gamepadGlyphOverride: "nintendo" });
    expect(custom.gamepadGlyphOverride).toBe("nintendo");
    expect(hasCustomMatchControls(custom)).toBe(true);
  });

  it("matches physical codes across Shift+Digit symbols and formats human labels", () => {
    const shift1 = { code: "Digit1", shift: true };
    expect(formatKeyBinding(shift1)).toBe("Shift + 1");
    expect(formatKeyBinding({ code: "Space" })).toBe("Space");
    expect(formatKeyBinding({ code: "Control" })).toBe("Ctrl");
    expect(formatKeyBinding({ code: "Control", shift: true })).toBe(
      "Ctrl + Shift",
    );
    expect(formatKeyBinding(null)).toBe("Unbound");

    // On US keyboards Shift+1 reports key: "!" with code: "Digit1".
    expect(
      matchKeyBinding(
        { ...baseEvent, key: "!", code: "Digit1", shiftKey: true },
        shift1,
      ),
    ).toBe(true);
    expect(
      matchKeyBinding(
        { ...baseEvent, key: "1", code: "Digit1", shiftKey: false },
        shift1,
      ),
    ).toBe(false);
  });

  it("captures normal chords and standalone Ctrl chords, and reassigns conflicts", () => {
    expect(
      captureKeyBindingOnKeyDown({
        ...baseEvent,
        key: "Shift",
        code: "ShiftLeft",
        shiftKey: true,
      }),
    ).toBeNull();
    expect(
      captureKeyBindingOnKeyDown({
        ...baseEvent,
        key: "@",
        code: "Digit2",
        shiftKey: true,
      }),
    ).toEqual({ code: "Digit2", shift: true });
    expect(captureControlChordOnKeyUp(false)).toEqual({ code: "Control" });
    expect(captureControlChordOnKeyUp(true)).toEqual({
      code: "Control",
      shift: true,
    });

    // Rebinding undo_mana to KeyO should clear toggle_overview.
    const rebound = rebindMatchControl(DEFAULT_MATCH_CONTROLS, "undo_mana", {
      code: "KeyO",
    });
    expect(rebound.config.bindings.undo_mana.keyboard).toEqual({ code: "KeyO" });
    expect(rebound.config.bindings.toggle_overview.keyboard).toBeNull();
    expect(rebound.clearedActions.map((d) => d.id)).toEqual([
      "toggle_overview",
    ]);
    expect(isMatchControlCustomized(rebound.config, "undo_mana")).toBe(true);
    expect(hasCustomMatchControls(rebound.config)).toBe(true);

    const afterSingleReset = resetMatchControl(rebound.config, "undo_mana");
    expect(afterSingleReset.bindings.undo_mana.keyboard).toEqual({
      code: "KeyZ",
      ctrl: true,
    });
  });

  it("detects PlayStation, Xbox, Nintendo Switch, GameCube, Wii, and generic glyph families", () => {
    expect(
      detectGamepadGlyphFamily("DualSense Wireless Controller (054c-0ce6)"),
    ).toBe("playstation");
    expect(
      detectGamepadGlyphFamily("Xbox Wireless Controller (STANDARD GAMEPAD)"),
    ).toBe("xbox");
    expect(detectGamepadGlyphFamily("Nintendo Switch Pro Controller")).toBe(
      "nintendo",
    );
    expect(
      detectGamepadGlyphFamily("MAYFLASH GameCube Controller Adapter (0079-1846)"),
    ).toBe("gamecube");
    expect(
      detectGamepadGlyphFamily("Nintendo RVL-CNT-01-UC Wii U Pro Controller (057e-0330)"),
    ).toBe("wii");
    expect(detectGamepadGlyphFamily("Generic USB Gamepad")).toBe("generic");
  });

  it("rebinds and resets controller actions with conflict reassignment", () => {
    const rebound = rebindMatchGamepadControl(
      DEFAULT_MATCH_CONTROLS,
      "toggle_overview",
      { button: "rb" },
    );
    expect(rebound.config.bindings.toggle_overview.gamepad).toEqual({
      button: "rb",
    });
    expect(rebound.config.bindings.view_next_seat.gamepad).toBeNull();
    expect(rebound.clearedActions.map((d) => d.id)).toEqual(["view_next_seat"]);
    expect(
      isMatchGamepadControlCustomized(rebound.config, "toggle_overview"),
    ).toBe(true);
    expect(hasCustomMatchControls(rebound.config)).toBe(true);

    const reset = resetMatchGamepadControl(rebound.config, "toggle_overview");
    expect(reset.bindings.toggle_overview.gamepad).toEqual({ button: "view" });
  });
});

function makePad(
  overrides: Partial<GamepadLike> & {
    readonly pressedIndices?: readonly number[];
    readonly buttonValues?: Readonly<Record<number, number>>;
    readonly buttonCount?: number;
  },
): GamepadLike {
  const count = overrides.buttonCount ?? 16;
  const pressedSet = new Set(overrides.pressedIndices ?? []);
  const values = overrides.buttonValues ?? {};
  const buttons = Array.from({ length: count }, (_, idx) => {
    const value = values[idx] ?? (pressedSet.has(idx) ? 1 : 0);
    return { pressed: pressedSet.has(idx), value };
  });
  return {
    id: overrides.id ?? "Xbox Wireless Controller (STANDARD GAMEPAD)",
    index: overrides.index ?? 0,
    connected: overrides.connected ?? true,
    mapping: overrides.mapping ?? "standard",
    buttons,
    axes: overrides.axes ?? [0, 0, 0, 0],
  };
}

describe("multi-controller gamepad profiles & native Web Gamepad normalization", () => {
  it("normalizes Xbox standard, PS5 DualSense raw HID, GameCube adapter, Wii Classic/Remote, and Switch raw", () => {
    // 1. Xbox standard layout (RB = index 5 -> view_next_seat)
    const xboxPad = makePad({
      id: "Xbox Wireless Controller (STANDARD GAMEPAD)",
      mapping: "standard",
      pressedIndices: [5],
    });
    expect(detectControllerProfile(xboxPad)).toBe("standard");
    expect(new ControlButtons().read(readNormalizedGamepad(xboxPad).pressed, DEFAULT_MATCH_CONTROLS, MATCH_ACTIONS)).toBe(
      "view_next_seat",
    );
    expect(formatGamepadBinding({ button: "south" }, "xbox")).toBe("A");

    // 2. PlayStation DualSense raw DirectInput HID (index 1 = Cross/south, POV hat axis 9 = Down)
    const psRaw = makePad({
      id: "Wireless Controller (Vendor: 054c Product: 0ce6)",
      mapping: "",
      pressedIndices: [1],
      axes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0.142857],
    });
    expect(detectControllerFamily(psRaw.id)).toBe("playstation");
    expect(detectControllerProfile(psRaw)).toBe("playstation_raw");
    const psState = readNormalizedGamepad(psRaw);
    expect(psState.pressed.has("south")).toBe(true);
    expect(psState.pressed.has("dpad_down")).toBe(true);
    expect(formatGamepadBinding({ button: "south" }, "playstation")).toBe("✕");
    expect(formatGamepadBinding({ button: "rb" }, "playstation")).toBe("R1");

    // 3. GameCube USB Adapter (index 1 = A/south, index 7 = Z/rb, analog L on axis 3, POV hat Up on axis 9)
    const gcPad = makePad({
      id: "MAYFLASH GameCube Controller Adapter (Vendor: 0079 Product: 1846)",
      mapping: "",
      pressedIndices: [1, 7],
      axes: [0, 0, 0, 0.85, 0, 0, 0, 0, 0, -1],
    });
    expect(detectControllerFamily(gcPad.id)).toBe("gamecube");
    expect(detectControllerProfile(gcPad)).toBe("gamecube_adapter");
    const gcState = readNormalizedGamepad(gcPad);
    expect(gcState.pressed.has("south")).toBe(true);
    expect(gcState.pressed.has("rb")).toBe(true);
    expect(gcState.pressed.has("lt")).toBe(true);
    expect(gcState.pressed.has("dpad_up")).toBe(true);
    expect(new ControlButtons().read(readNormalizedGamepad(gcPad).pressed, DEFAULT_MATCH_CONTROLS, MATCH_ACTIONS)).toBe(
      "view_next_seat",
    );
    expect(formatGamepadBinding({ button: "rb" }, "gamecube")).toBe("Z");

    // 4. Wii Classic / Wii U Pro (index 8 = minus/view -> toggle_overview)
    const wiiPro = makePad({
      id: "Nintendo RVL-CNT-01-UC (057e-0330)",
      mapping: "",
      pressedIndices: [8],
    });
    expect(detectControllerFamily(wiiPro.id)).toBe("wii");
    expect(detectControllerProfile(wiiPro)).toBe("wii_classic");
    expect(new ControlButtons().read(readNormalizedGamepad(wiiPro).pressed, DEFAULT_MATCH_CONTROLS, MATCH_ACTIONS)).toBe(
      "toggle_overview",
    );
    expect(formatGamepadBinding({ button: "view" }, "wii")).toBe("−");

    // 5. Bare Wii Remote (8 buttons: index 0 = A/south, index 4 = -/view)
    const wiimote = makePad({
      id: "Nintendo RVL-CNT-01 Wiimote (057e-0306)",
      mapping: "",
      buttonCount: 11,
      pressedIndices: [0, 4],
    });
    expect(detectControllerProfile(wiimote)).toBe("wii_remote");
    const wiiState = readNormalizedGamepad(wiimote);
    expect(wiiState.pressed.has("south")).toBe(true);
    expect(wiiState.pressed.has("view")).toBe(true);

    // 6. Modifier chord precedence: LT + A beats bare A
    const withChord = rebindMatchGamepadControl(
      DEFAULT_MATCH_CONTROLS,
      "view_seat_1",
      { button: "south", modifier: "lt" },
    ).config;
    const chordPad = makePad({
      mapping: "standard",
      pressedIndices: [0, 6], // south + lt
    });
    expect(
      new ControlButtons().read(readNormalizedGamepad(chordPad).pressed, withChord, MATCH_ACTIONS),
    ).toBe("view_seat_1");
    expect(
      formatGamepadBinding({ button: "south", modifier: "lt" }, "nintendo"),
    ).toBe("ZL + B");
  });

  it("cycles active seats cleanly with view_next_seat and view_prev_seat while skipping eliminated seats", () => {
    const seats = [
      { seatId: "seat-you", eliminated: false },
      { seatId: "seat-left", eliminated: false },
      { seatId: "seat-out", eliminated: true },
      { seatId: "seat-right", eliminated: false },
    ];
    const next1 = handleCameraHotkeyDown(
      { ...baseEvent, key: "]", code: "BracketRight" },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "seat", seatId: "seat-you" },
        currentPeek: null,
        now: 100,
      },
    );
    expect(next1.nextView).toEqual({ kind: "seat", seatId: "seat-left" });

    // Next from seat-left skips eliminated seat-out and lands on seat-right
    const next2 = handleCameraHotkeyDown(
      { ...baseEvent, key: "]", code: "BracketRight" },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "seat", seatId: "seat-left" },
        currentPeek: null,
        now: 200,
      },
    );
    expect(next2.nextView).toEqual({ kind: "seat", seatId: "seat-right" });

    // Prev from seat-you wraps around to seat-right
    const prev = handleCameraHotkeyDown(
      { ...baseEvent, key: "[", code: "BracketLeft" },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "seat", seatId: "seat-you" },
        currentPeek: null,
        now: 300,
      },
    );
    expect(prev.nextView).toEqual({ kind: "seat", seatId: "seat-right" });
  });
});

describe("custom bindings in priority-shortcuts", () => {
  it("resolves rebound priority shortcuts and standalone Ctrl chord changes", () => {
    const { config: custom } = rebindMatchControl(
      DEFAULT_MATCH_CONTROLS,
      "pass_or_resolve",
      { code: "KeyQ" },
    );
    expect(
      resolvePriorityShortcut(
        { ...baseEvent, key: "q", code: "KeyQ" },
        { controls: custom },
      ),
    ).toEqual({ kind: "pass_or_resolve" });
    // Old default Space no longer triggers pass_or_resolve once rebound.
    expect(
      resolvePriorityShortcut(
        { ...baseEvent, key: " ", code: "Space" },
        { controls: custom },
      ),
    ).toBeNull();

    // Rebinding arm_full_control_once away from Ctrl disables standalone Ctrl tap.
    const { config: noCtrl } = rebindMatchControl(
      DEFAULT_MATCH_CONTROLS,
      "arm_full_control_once",
      { code: "KeyC" },
    );
    expect(resolvePriorityShortcut({ ...baseEvent, key: "Control", shiftKey: false }, { controls: noCtrl })).toBeNull();
    expect(resolvePriorityShortcut({ ...baseEvent, key: "Control", shiftKey: true }, { controls: noCtrl })).toEqual({
      kind: "toggle_full_control",
    });
    expect(
      resolvePriorityShortcut(
        { ...baseEvent, key: "c", code: "KeyC" },
        { controls: noCtrl },
      ),
    ).toEqual({ kind: "arm_full_control_once" });
  });
});

describe("table camera hotkeys (tap-to-focus & hold-to-peek)", () => {
  const seats = [
    { seatId: "seat-you", eliminated: false },
    { seatId: "seat-left", eliminated: false },
    { seatId: "seat-across", eliminated: false },
    { seatId: "seat-out", eliminated: true },
  ];
  const home: TableView = { kind: "seat", seatId: "seat-you" };

  it("a quick tap switches seats, a second tap returns home and a hold peeks", () => {
    // Quick tap Shift+2 -> stays on seat-left.
    const tapDown = handleCameraHotkeyDown(
      { ...baseEvent, key: "@", code: "Digit2", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: home,
        currentPeek: null,
        now: 1000,
      },
    );
    expect(tapDown.matched).toBe(true);
    expect(tapDown.nextView).toEqual({ kind: "seat", seatId: "seat-left" });
    expect(tapDown.nextPeek).not.toBeNull();

    const tapUp = handleCameraHotkeyUp(
      { ...baseEvent, key: "2", code: "Digit2", shiftKey: false },
      {
        viewerSeatId: "seat-you",
        currentPeek: tapDown.nextPeek,
        now: 1080,
      },
    );
    expect(tapUp.matched).toBe(true);
    expect(tapUp.nextView).toBeNull(); // stays locked on seat-left
    expect(tapUp.nextPeek).toBeNull();

    // Quick tap Shift+2 again while already viewing seat-left -> returns to home board.
    const secondTapDown = handleCameraHotkeyDown(
      { ...baseEvent, key: "@", code: "Digit2", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "seat", seatId: "seat-left" },
        currentPeek: null,
        now: 2000,
      },
    );
    const secondTapUp = handleCameraHotkeyUp(
      { ...baseEvent, key: "2", code: "Digit2", shiftKey: false },
      {
        viewerSeatId: "seat-you",
        currentPeek: secondTapDown.nextPeek,
        now: 2070,
      },
    );
    expect(secondTapUp.nextView).toEqual(home);

    // Hold Shift+3 >= 185ms from overview -> restores overview on release even if Shift was released first.
    const holdDown = handleCameraHotkeyDown(
      { ...baseEvent, key: "#", code: "Digit3", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "overview" },
        currentPeek: null,
        now: 3000,
      },
    );
    expect(holdDown.nextView).toEqual({ kind: "seat", seatId: "seat-across" });
    const holdUp = handleCameraHotkeyUp(
      { ...baseEvent, key: "3", code: "Digit3", shiftKey: false },
      {
        viewerSeatId: "seat-you",
        currentPeek: holdDown.nextPeek,
        now: 3000 + CAMERA_PEEK_HOLD_MS + 25,
      },
    );
    expect(holdUp.nextView).toEqual({ kind: "overview" });
    expect(holdUp.nextPeek).toBeNull();
  });

  it("restores the camera on blur and ignores unavailable seats", () => {
    const down = handleCameraHotkeyDown(
      { ...baseEvent, key: "@", code: "Digit2", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: home,
        currentPeek: null,
        now: 100,
      },
    );
    // Window blur cancels an active peek and restores prior view.
    expect(cancelActiveCameraPeek(down.nextPeek)).toEqual(home);

    // Eliminated seat (Seat 4) and out-of-range seat (Seat 6) are clean no-ops.
    const eliminatedAttempt = handleCameraHotkeyDown(
      { ...baseEvent, key: "$", code: "Digit4", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: home,
        currentPeek: null,
        now: 500,
      },
    );
    expect(eliminatedAttempt.matched).toBe(false);

    const outOfRange = handleCameraHotkeyDown(
      { ...baseEvent, key: "^", code: "Digit6", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: home,
        currentPeek: null,
        now: 500,
      },
    );
    expect(outOfRange.matched).toBe(false);
  });

  it("peeks at the overview on hold and switches to it on tap", () => {
    const toggleOverview = handleCameraHotkeyDown(
      { ...baseEvent, key: "o", code: "KeyO" },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: home,
        currentPeek: null,
        now: 600,
      },
    );
    expect(toggleOverview.nextView).toEqual({ kind: "overview" });
    const release = (duration: number) => handleCameraHotkeyUp(
      { ...baseEvent, key: "o", code: "KeyO" },
      {
        viewerSeatId: "seat-you",
        currentPeek: toggleOverview.nextPeek,
        now: 600 + duration,
      },
    );
    expect(release(CAMERA_PEEK_HOLD_MS - 1).nextView).toBeNull();
    expect(release(CAMERA_PEEK_HOLD_MS).nextView).toEqual(home);

    const returnHome = handleCameraHotkeyDown(
      { ...baseEvent, key: ")", code: "Digit0", shiftKey: true },
      {
        controls: DEFAULT_MATCH_CONTROLS,
        seats,
        viewerSeatId: "seat-you",
        currentView: { kind: "overview" },
        currentPeek: null,
        now: 700,
      },
    );
    expect(returnHome.nextView).toEqual(home);
  });
});
