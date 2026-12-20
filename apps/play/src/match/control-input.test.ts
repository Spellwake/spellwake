import { describe, expect, it } from "bun:test";
import {
  DEFAULT_MATCH_CONTROLS as defaults,
  MATCH_ACTIONS,
  MATCH_CONTROL_DEFINITIONS,
  NAVIGATION_ACTIONS,
  controlScope,
  readMatchControls,
  rebindMatchControl,
  rebindMatchGamepadControl,
  resetMatchControl,
  type GamepadButtonCode,
} from "./controls";
import { ControlButtons, resolveControlKey } from "./control-input";

const buttons = (...codes: GamepadButtonCode[]) => new Set(codes);
const key = (code: string) => ({
  code,
  key: code,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
});

describe("shared input routing", () => {
  it("allows undo after a segmented choice without stealing typing or radio navigation", () => {
    const undo = { ...key("KeyZ"), ctrlKey: true };
    const radio = { tagName: "INPUT", type: "radio" };
    expect(resolveControlKey(defaults, MATCH_ACTIONS, { ...undo, target: radio })).toBe("undo_mana");
    expect(resolveControlKey(defaults, MATCH_ACTIONS, { ...key("Space"), target: radio })).toBeNull();
    expect(resolveControlKey(defaults, MATCH_ACTIONS, { ...undo, target: { ...radio, type: "text" } })).toBeNull();
  });

  it("round trips every action on both devices without affecting the other scope", () => {
    for (const { id } of MATCH_CONTROL_DEFINITIONS) {
      const actions =
        controlScope(id) === "match" ? MATCH_ACTIONS : NAVIGATION_ACTIONS;
      const keyboard = rebindMatchControl(defaults, id, {
        code: "KeyK",
      }).config;
      const saved = rebindMatchGamepadControl(keyboard, id, {
        button: "west",
        modifier: "rt",
      });
      const config = readMatchControls(
        JSON.parse(JSON.stringify(saved.config)),
      );
      expect(resolveControlKey(config, actions, key("KeyK"))).toBe(id);
      const pad = new ControlButtons();
      expect(pad.read(buttons("rt"), config, actions)).toBeNull();
      expect(pad.read(buttons("rt", "west"), config, actions)).toBe(id);
      expect(pad.read(buttons("rt", "west"), config, actions)).toBeNull();
      expect(pad.read(buttons(), config, actions)).toBeNull();
    }
  });

  it("preserves the old Menu and R3 overrides when new actions ship", () => {
    const config = readMatchControls({
      bindings: {
        toggle_overview: { gamepad: { button: "menu" } },
        toggle_full_control: { gamepad: { button: "r3" } },
      },
    });
    expect(config.bindings.toggle_settings.gamepad).toBeNull();
    expect(config.bindings.inspect_focused.gamepad).toBeNull();
    expect(config.bindings.toggle_full_control.gamepad?.button).toBe("r3");
  });

  it("does not restore secondary Enter over a custom match binding", () => {
    const rebound = rebindMatchControl(defaults, "toggle_full_control", {
      code: "Enter",
    }).config;
    const config = resetMatchControl(rebound, "pass_or_resolve");
    expect(config.bindings.pass_or_resolve.secondaryKeyboard).toBeNull();
    expect(resolveControlKey(config, MATCH_ACTIONS, key("Enter"))).toBe(
      "toggle_full_control",
    );
    expect(resolveControlKey(config, MATCH_ACTIONS, key("Space"))).toBe(
      "pass_or_resolve",
    );
    expect(
      resolveControlKey(config, MATCH_ACTIONS, {
        ...key("Enter"),
        target: { tagName: "BUTTON" },
      }),
    ).toBeNull();
  });

  it("distinguishes taps, simultaneous chords, held buttons and capture across scopes", () => {
    const pad = new ControlButtons();
    const press = (...codes: GamepadButtonCode[]) =>
      pad.read(buttons(...codes), defaults, MATCH_ACTIONS);
    expect(press("lt")).toBeNull();
    expect(press()).toBe("arm_full_control_once");
    expect(press("lt", "east")).toBe("cancel_yields");
    expect(press("lt")).toBeNull();
    expect(press()).toBeNull();
    expect(press("rt")).toBe("toggle_full_control");
    expect(press("rt", "south")).toBe("pass_or_resolve");
    pad.suppress(buttons("lt"));
    expect(press()).toBeNull();
    expect(press("lt")).toBeNull();
    expect(pad.read(buttons(), defaults, NAVIGATION_ACTIONS)).toBeNull();
    expect(press()).toBeNull();
    expect(pad.read(buttons("south"), defaults, NAVIGATION_ACTIONS)).toBe(
      "confirm",
    );
  });

  it("keeps menu mappings independent from table mappings and protects typing", () => {
    const config = rebindMatchGamepadControl(defaults, "back", {
      button: "south",
    }).config;
    expect(config.bindings.confirm.gamepad).toBeNull();
    expect(config.bindings.pass_or_resolve.gamepad?.button).toBe("south");
    expect(resolveControlKey(defaults, NAVIGATION_ACTIONS, key("Slash"))).toBe(
      "focus_search",
    );
    expect(
      resolveControlKey(defaults, NAVIGATION_ACTIONS, {
        ...key("Slash"),
        target: { tagName: "INPUT" },
      }),
    ).toBeNull();
  });
});
