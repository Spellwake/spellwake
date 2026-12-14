import { describe, expect, it } from "bun:test";
import { ControlButtons } from "./control-input";
import { CAMERA_ACTIONS, DEFAULT_MATCH_CONTROLS, MATCH_ACTIONS, type MatchControlsConfig } from "./controls";
import { readNormalizedGamepad, type GamepadLike } from "./gamepad-profiles";
import { handleCameraHotkeyDown } from "./camera-hotkeys";
import { fixedTableSlots } from "./table-model";
import { pulledSeat } from "./table-navigation";

describe("table movement", () => {
  const slots = fixedTableSlots(["self", "across", "diagonal", "beside"]);
  it("keeps a small grab on the same board, even in a duel", () => {
    const two = fixedTableSlots(["self", "across"]);
    expect(pulledSeat(two, "self", 0, 69, 800, null)).toBe("self");
    expect(pulledSeat(two, "self", 112, 0, 800, null)).toBe("self");
    expect(pulledSeat(two, "self", 0, 108, 800, null)).toBe("across");
    expect(pulledSeat(two, "across", 0, -108, 800, null)).toBe("self");
  });
  it("resolves pulling intent in the fixed seating grid", () => {
    expect(pulledSeat(slots, "self", -184, 195, 900, "across")).toBe(
      "diagonal",
    );
    expect(pulledSeat(slots, "diagonal", 185, -194, 900, null)).toBe("self");
    expect(pulledSeat(slots, "self", -150, 7, 900, null)).toBe("beside");
    expect(pulledSeat(slots, "self", 4, 135, 900, "diagonal")).toBe("across");
    const six = fixedTableSlots([
      "self",
      "left",
      "farLeft",
      "across",
      "farRight",
      "right",
    ]);
    expect(pulledSeat(six, "left", -230, 0, 800, null)).toBe("self");
    expect(pulledSeat(six, "left", -510, 0, 800, null)).toBe("right");
  });
  it("restores the last board on a second overview press, including after a seat change", () => {
    const input = {
      key: "o",
      code: "KeyO",
      ctrlKey: false,
      shiftKey: false,
      metaKey: false,
      altKey: false,
    };
    const params = {
      viewerSeatId: "self",
      currentView: { kind: "overview" } as const,
      now: 100,
      controls: DEFAULT_MATCH_CONTROLS,
      seats: slots,
      currentPeek: null,
      overviewOrigin: "beside",
    };
    expect(handleCameraHotkeyDown(input, params).nextView).toEqual({
      kind: "seat",
      seatId: "beside",
    });
    expect(
      handleCameraHotkeyDown(input, { ...params, overviewOrigin: "missing" })
        .nextView,
    ).toEqual({ kind: "seat", seatId: "self" });
  });
});

describe("camera controller bindings", () => {
  function pressedCameraAction(input: GamepadLike, config: MatchControlsConfig) {
    const action = new ControlButtons().read(readNormalizedGamepad(input).pressed, config, MATCH_ACTIONS);
    return CAMERA_ACTIONS.find(id => id === action) ?? null;
  }
  const pad = (...held: number[]) => ({
    index: 0,
    id: "",
    axes: [],
    connected: true,
    mapping: "standard" as const,
    buttons: Array.from({ length: 17 }, (_, i) => ({
      pressed: held.includes(i),
      touched: held.includes(i),
      value: held.includes(i) ? 1 : 0,
    })),
  });
  it("routes standard View and left-stick clicks, leaving gameplay choices alone", () => {
    expect(pressedCameraAction(pad(8), DEFAULT_MATCH_CONTROLS)).toBe(
      "toggle_overview",
    );
    expect(pressedCameraAction(pad(10), DEFAULT_MATCH_CONTROLS)).toBe(
      "view_home",
    );
    expect(pressedCameraAction(pad(4), DEFAULT_MATCH_CONTROLS)).toBe(
      "view_prev_seat",
    );
    expect(pressedCameraAction(pad(5), DEFAULT_MATCH_CONTROLS)).toBe(
      "view_next_seat",
    );
    expect(pressedCameraAction(pad(0, 1), DEFAULT_MATCH_CONTROLS)).toBeNull();
    expect(
      pressedCameraAction({ ...pad(8), mapping: "" }, DEFAULT_MATCH_CONTROLS),
    ).toBe("toggle_overview");
  });
  it("prefers a configured chord to the same unmodified button", () => {
    const config = {
      ...DEFAULT_MATCH_CONTROLS,
      bindings: {
        ...DEFAULT_MATCH_CONTROLS.bindings,
        view_seat_2: {
          keyboard: null,
          gamepad: { button: "view" as const, modifier: "rb" as const },
        },
      },
    };
    expect(pressedCameraAction(pad(8, 5), config)).toBe("view_seat_2");
    expect(pressedCameraAction(pad(8), config)).toBe("toggle_overview");
  });
});
