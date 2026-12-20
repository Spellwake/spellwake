import { atom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import {
  detectControllerFamily,
  type ControllerGlyphFamily,
} from "./gamepad-profiles";
import type { KeyboardEventLike } from "./control-input";

/**
 * Action-based in-game controls schema, default keybindings, conflict
 * reassignment, and gamepad-ready binding metadata.
 *
 * Keyboard bindings match physical `KeyboardEvent.code` values (such as
 * `"Digit1"`, `"KeyO"`, `"F6"`, `"Space"`) so modifier chords like `Shift+1`
 * behave identically across keyboard layouts. Standalone modifier chords use
 * the canonical `"Control"` code token.
 */

export type MatchControlGroup = "camera" | "gameplay" | "table" | "navigation";

export type CameraControlActionId =
  | "toggle_overview"
  | "view_home"
  | "view_prev_seat"
  | "view_next_seat"
  | "view_seat_1"
  | "view_seat_2"
  | "view_seat_3"
  | "view_seat_4"
  | "view_seat_5"
  | "view_seat_6";

export type GameplayControlActionId =
  | "pass_or_resolve"
  | "toggle_smart_yield_eot"
  | "toggle_hard_yield_eot"
  | "arm_full_control_once"
  | "toggle_full_control"
  | "undo_mana"
  | "cancel_yields";

export type TableControlActionId = "toggle_settings" | "inspect_focused" | "toggle_chat";
export type NavigationActionId =
  | "confirm" | "back" | "previous_tab" | "next_tab"
  | "previous_section" | "next_section" | "focus_search";

export type MatchControlActionId =
  | TableControlActionId
  | NavigationActionId
  | CameraControlActionId
  | GameplayControlActionId;

/** How seat and overview camera hotkeys respond to press vs. hold. */
export type SeatCameraBehavior = "smart" | "hold" | "toggle";

export const SEAT_CAMERA_BEHAVIOR_OPTIONS: readonly {
  readonly value: SeatCameraBehavior;
  readonly label: string;
}[] = [
  { value: "smart", label: "Tap or hold" },
  { value: "hold", label: "Hold to peek" },
  { value: "toggle", label: "Tap to switch" },
];

/** Canonical W3C standard gamepad button identifiers for future controller support. */
export type GamepadButtonCode =
  | "south"
  | "east"
  | "west"
  | "north"
  | "lb"
  | "rb"
  | "lt"
  | "rt"
  | "view"
  | "menu"
  | "l3"
  | "r3"
  | "dpad_up"
  | "dpad_down"
  | "dpad_left"
  | "dpad_right";

export type GamepadGlyphFamily = ControllerGlyphFamily;

export type GamepadGlyphOverride = "auto" | GamepadGlyphFamily;

export const GAMEPAD_GLYPH_OPTIONS: readonly {
  readonly value: GamepadGlyphOverride;
  readonly label: string;
}[] = [
  { value: "auto", label: "Auto-detect" },
  { value: "xbox", label: "Xbox" },
  { value: "playstation", label: "PlayStation" },
  { value: "nintendo", label: "Nintendo Switch" },
  { value: "gamecube", label: "GameCube" },
  { value: "wii", label: "Wii" },
  { value: "generic", label: "Generic" },
];

export interface GamepadBinding {
  readonly button: GamepadButtonCode;
  readonly modifier?: "lb" | "rb" | "lt" | "rt";
}

export interface KeyBinding {
  /**
   * Physical `KeyboardEvent.code` (e.g. `"Space"`, `"Digit1"`, `"KeyO"`, `"F6"`)
   * or `"Control"` for standalone Ctrl / Ctrl+Shift modifier chords.
   */
  readonly code: string;
  readonly ctrl?: boolean;
  readonly shift?: boolean;
  readonly alt?: boolean;
  readonly meta?: boolean;
}

export interface ControlBindingEntry {
  readonly keyboard: KeyBinding | null;
  readonly secondaryKeyboard?: KeyBinding | null;
  readonly gamepad?: GamepadBinding | null;
}

export interface MatchControlsConfig {
  readonly seatCameraBehavior: SeatCameraBehavior;
  readonly gamepadGlyphOverride: GamepadGlyphOverride;
  readonly gamepadVibration: boolean;
  readonly bindings: Readonly<Record<MatchControlActionId, ControlBindingEntry>>;
}

export interface MatchControlDefinition {
  readonly id: MatchControlActionId;
  readonly group: MatchControlGroup;
  readonly label: string;
  readonly defaultBinding: ControlBindingEntry;
}

/** Hold duration (ms) in `"smart"` mode before releasing restores the prior camera view. */
export const CAMERA_PEEK_HOLD_MS = 185;

export const SEAT_VIEW_ACTION_IDS: readonly CameraControlActionId[] = [
  "view_seat_1",
  "view_seat_2",
  "view_seat_3",
  "view_seat_4",
  "view_seat_5",
  "view_seat_6",
];

export const MATCH_CONTROL_DEFINITIONS: readonly MatchControlDefinition[] = [
  {
    id: "toggle_overview",
    group: "camera",
    label: "Table overview",
    defaultBinding: {
      keyboard: { code: "KeyO" },
      gamepad: { button: "view" },
    },
  },
  {
    id: "view_home",
    group: "camera",
    label: "Return to board",
    defaultBinding: {
      keyboard: { code: "Digit0", shift: true },
      gamepad: { button: "l3" },
    },
  },
  {
    id: "view_prev_seat",
    group: "camera",
    label: "Previous seat",
    defaultBinding: {
      keyboard: { code: "BracketLeft" },
      gamepad: { button: "lb" },
    },
  },
  {
    id: "view_next_seat",
    group: "camera",
    label: "Next seat",
    defaultBinding: {
      keyboard: { code: "BracketRight" },
      gamepad: { button: "rb" },
    },
  },
  {
    id: "view_seat_1",
    group: "camera",
    label: "Seat 1",
    defaultBinding: {
      keyboard: { code: "Digit1", shift: true },
      gamepad: null,
    },
  },
  {
    id: "view_seat_2",
    group: "camera",
    label: "Seat 2",
    defaultBinding: {
      keyboard: { code: "Digit2", shift: true },
      gamepad: null,
    },
  },
  {
    id: "view_seat_3",
    group: "camera",
    label: "Seat 3",
    defaultBinding: {
      keyboard: { code: "Digit3", shift: true },
      gamepad: null,
    },
  },
  {
    id: "view_seat_4",
    group: "camera",
    label: "Seat 4",
    defaultBinding: {
      keyboard: { code: "Digit4", shift: true },
      gamepad: null,
    },
  },
  {
    id: "view_seat_5",
    group: "camera",
    label: "Seat 5",
    defaultBinding: {
      keyboard: { code: "Digit5", shift: true },
      gamepad: null,
    },
  },
  {
    id: "view_seat_6",
    group: "camera",
    label: "Seat 6",
    defaultBinding: {
      keyboard: { code: "Digit6", shift: true },
      gamepad: null,
    },
  },
  {
    id: "pass_or_resolve",
    group: "gameplay",
    label: "Pass / resolve",
    defaultBinding: {
      keyboard: { code: "Space" },
      secondaryKeyboard: { code: "Enter" },
      gamepad: { button: "south" },
    },
  },
  {
    id: "toggle_smart_yield_eot",
    group: "gameplay",
    label: "Smart yield",
    defaultBinding: {
      keyboard: { code: "F6" },
      gamepad: { button: "west" },
    },
  },
  {
    id: "toggle_hard_yield_eot",
    group: "gameplay",
    label: "Hard yield",
    defaultBinding: {
      keyboard: { code: "F6", shift: true },
      gamepad: { button: "north" },
    },
  },
  {
    id: "arm_full_control_once",
    group: "gameplay",
    label: "Hold full control",
    defaultBinding: {
      keyboard: { code: "Control" },
      gamepad: { button: "lt" },
    },
  },
  {
    id: "toggle_full_control",
    group: "gameplay",
    label: "Toggle full control",
    defaultBinding: {
      keyboard: { code: "Control", shift: true },
      gamepad: { button: "rt" },
    },
  },
  {
    id: "undo_mana",
    group: "gameplay",
    label: "Undo selection",
    defaultBinding: {
      keyboard: { code: "KeyZ", ctrl: true },
      gamepad: { button: "east" },
    },
  },
  {
    id: "cancel_yields",
    group: "gameplay",
    label: "Cancel yields",
    defaultBinding: {
      keyboard: { code: "Escape" },
      gamepad: { button: "east", modifier: "lt" },
    },
  },
  {
    id: "toggle_settings",
    group: "table",
    label: "Settings",
    defaultBinding: { keyboard: null, gamepad: { button: "menu" } },
  },
  {
    id: "inspect_focused",
    group: "table",
    label: "Inspect focused card",
    defaultBinding: { keyboard: null, gamepad: { button: "r3" } },
  },
  {
    id: "toggle_chat",
    group: "table",
    label: "Table chat",
    defaultBinding: { keyboard: null, gamepad: null },
  },
  {
    id: "confirm",
    group: "navigation",
    label: "Select",
    defaultBinding: { keyboard: null, gamepad: { button: "south" } },
  },
  {
    id: "back",
    group: "navigation",
    label: "Back",
    defaultBinding: { keyboard: null, gamepad: { button: "east" } },
  },
  {
    id: "previous_tab",
    group: "navigation",
    label: "Previous tab",
    defaultBinding: { keyboard: null, gamepad: { button: "lb" } },
  },
  {
    id: "next_tab",
    group: "navigation",
    label: "Next tab",
    defaultBinding: { keyboard: null, gamepad: { button: "rb" } },
  },
  {
    id: "previous_section",
    group: "navigation",
    label: "Previous section",
    defaultBinding: { keyboard: null, gamepad: { button: "lt" } },
  },
  {
    id: "next_section",
    group: "navigation",
    label: "Next section",
    defaultBinding: { keyboard: null, gamepad: { button: "rt" } },
  },
  {
    id: "focus_search",
    group: "navigation",
    label: "Deck and cube search",
    defaultBinding: { keyboard: { code: "Slash" }, gamepad: { button: "view" } },
  },
];

const DEFINITION_BY_ID: Readonly<
  Record<MatchControlActionId, MatchControlDefinition>
> = Object.fromEntries(
  MATCH_CONTROL_DEFINITIONS.map((def) => [def.id, def]),
) as Record<MatchControlActionId, MatchControlDefinition>;

export const DEFAULT_MATCH_CONTROLS: MatchControlsConfig = {
  seatCameraBehavior: "smart",
  gamepadGlyphOverride: "auto",
  gamepadVibration: true,
  bindings: Object.fromEntries(
    MATCH_CONTROL_DEFINITIONS.map((def) => [def.id, def.defaultBinding]),
  ) as Record<MatchControlActionId, ControlBindingEntry>,
};

/** Stored locally as changes are made; no explicit Save step. */
export const matchControlsAtom = atomWithStorage<unknown>(
  "spellwake:match:controls:v1",
  DEFAULT_MATCH_CONTROLS,
  undefined,
  { getOnInit: true },
);

// All consumers share one validated configuration, including stored v1 overrides.
export const activeControlsAtom = atom((get) => readMatchControls(get(matchControlsAtom)));

export type ControlScope = "match" | "navigation";

export function controlScope(id: MatchControlActionId): ControlScope {
  return DEFINITION_BY_ID[id].group === "navigation" ? "navigation" : "match";
}

export function actionsInGroup(group: MatchControlGroup) {
  return MATCH_CONTROL_DEFINITIONS.filter((def) => def.group === group).map((def) => def.id);
}

export const PRIORITY_ACTIONS = actionsInGroup("gameplay") as GameplayControlActionId[];
export const CAMERA_ACTIONS = actionsInGroup("camera") as CameraControlActionId[];
export const NAVIGATION_ACTIONS = actionsInGroup("navigation") as NavigationActionId[];
export const SETTINGS_ACTIONS = [
  ...NAVIGATION_ACTIONS.filter(id => id !== "focus_search" && !id.endsWith("_section")),
  "toggle_settings",
] as const;
export const TABLE_ACTIONS = actionsInGroup("table") as TableControlActionId[];
export const MATCH_ACTIONS = [...CAMERA_ACTIONS, ...PRIORITY_ACTIONS, ...TABLE_ACTIONS];

const VALID_GAMEPAD_BUTTONS = new Set<string>([
  "south",
  "east",
  "west",
  "north",
  "lb",
  "rb",
  "lt",
  "rt",
  "view",
  "menu",
  "l3",
  "r3",
  "dpad_up",
  "dpad_down",
  "dpad_left",
  "dpad_right",
]);

const VALID_GAMEPAD_MODIFIERS = new Set<string>(["lb", "rb", "lt", "rt"]);

const STANDALONE_MODIFIER_CODES = new Set<string>([
  "ShiftLeft",
  "ShiftRight",
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
]);

/** Normalizes a `KeyBinding` into canonical minimal fields. */
export function normalizeKeyBinding(binding: KeyBinding): KeyBinding {
  const code = binding.code.trim();
  const isControl = code === "Control";
  return {
    code,
    ...(binding.ctrl && !isControl ? { ctrl: true } : {}),
    ...(binding.shift ? { shift: true } : {}),
    ...(binding.alt ? { alt: true } : {}),
    ...(binding.meta ? { meta: true } : {}),
  };
}

/** Compares two optional key bindings for structural equality. */
export function keyBindingsEqual(
  a: KeyBinding | null | undefined,
  b: KeyBinding | null | undefined,
): boolean {
  if (!a && !b) return true;
  if (!a || !b) return false;
  const na = normalizeKeyBinding(a);
  const nb = normalizeKeyBinding(b);
  return (
    na.code === nb.code &&
    Boolean(na.ctrl) === Boolean(nb.ctrl) &&
    Boolean(na.shift) === Boolean(nb.shift) &&
    Boolean(na.alt) === Boolean(nb.alt) &&
    Boolean(na.meta) === Boolean(nb.meta)
  );
}

function parseKeyBinding(raw: unknown): KeyBinding | null | undefined {
  if (raw === null) return null;
  if (typeof raw !== "object" || raw === null) return undefined;
  const record = raw as Record<string, unknown>;
  if (typeof record.code !== "string" || record.code.trim().length === 0) {
    return undefined;
  }
  return normalizeKeyBinding({
    code: record.code,
    ctrl: record.ctrl === true,
    shift: record.shift === true,
    alt: record.alt === true,
    meta: record.meta === true,
  });
}

function parseGamepadBinding(raw: unknown): GamepadBinding | null | undefined {
  if (raw === null) return null;
  if (typeof raw !== "object" || raw === null) return undefined;
  const record = raw as Record<string, unknown>;
  if (
    typeof record.button !== "string" ||
    !VALID_GAMEPAD_BUTTONS.has(record.button)
  ) {
    return undefined;
  }
  const modifier =
    typeof record.modifier === "string" &&
    record.modifier !== record.button && VALID_GAMEPAD_MODIFIERS.has(record.modifier)
      ? (record.modifier as GamepadBinding["modifier"])
      : undefined;
  return {
    button: record.button as GamepadButtonCode,
    ...(modifier ? { modifier } : {}),
  };
}

/** Parses `SeatCameraBehavior`, falling back to `"smart"` on unknown input. */
export function parseSeatCameraBehavior(
  value: unknown,
  fallback: SeatCameraBehavior = DEFAULT_MATCH_CONTROLS.seatCameraBehavior,
): SeatCameraBehavior {
  if (value === "smart" || value === "hold" || value === "toggle") {
    return value;
  }
  return fallback;
}

/** Parses `GamepadGlyphOverride`, falling back to `"auto"` on unknown input. */
export function parseGamepadGlyphOverride(
  value: unknown,
  fallback: GamepadGlyphOverride = DEFAULT_MATCH_CONTROLS.gamepadGlyphOverride,
): GamepadGlyphOverride {
  if (
    value === "auto" ||
    value === "xbox" ||
    value === "playstation" ||
    value === "nintendo" ||
    value === "gamecube" ||
    value === "wii" ||
    value === "generic"
  ) {
    return value;
  }
  return fallback;
}

/** Compares two optional gamepad bindings for structural equality. */
export function gamepadBindingsEqual(
  a: GamepadBinding | null | undefined,
  b: GamepadBinding | null | undefined,
): boolean {
  if (!a && !b) return true;
  if (!a || !b) return false;
  return a.button === b.button && (a.modifier ?? null) === (b.modifier ?? null);
}

/**
 * Safely reads stored match controls from local storage, falling back field by
 * field to `DEFAULT_MATCH_CONTROLS` whenever data is missing or malformed.
 */
export function readMatchControls(stored: unknown): MatchControlsConfig {
  const record =
    typeof stored === "object" && stored !== null
      ? (stored as Record<string, unknown>)
      : {};
  const rawBindings =
    typeof record.bindings === "object" && record.bindings !== null
      ? (record.bindings as Record<string, unknown>)
      : {};

  const bindings = {} as Record<MatchControlActionId, ControlBindingEntry>;
  for (const def of MATCH_CONTROL_DEFINITIONS) {
    const rawEntry = rawBindings[def.id];
    const entryRecord =
      typeof rawEntry === "object" && rawEntry !== null
        ? (rawEntry as Record<string, unknown>)
        : null;
    const parsedKeyboard = entryRecord
      ? parseKeyBinding(entryRecord.keyboard)
      : undefined;
    const parsedSecondary = entryRecord
      ? parseKeyBinding(entryRecord.secondaryKeyboard)
      : undefined;
    const parsedGamepad = entryRecord
      ? parseGamepadBinding(entryRecord.gamepad)
      : undefined;

    bindings[def.id] = {
      keyboard:
        parsedKeyboard !== undefined
          ? parsedKeyboard
          : def.defaultBinding.keyboard,
      ...(parsedSecondary !== undefined
        ? { secondaryKeyboard: parsedSecondary }
        : def.defaultBinding.secondaryKeyboard !== undefined &&
            (parsedKeyboard === undefined || keyBindingsEqual(parsedKeyboard, def.defaultBinding.keyboard))
          ? { secondaryKeyboard: def.defaultBinding.secondaryKeyboard }
          : {}),
      ...(parsedGamepad !== undefined
        ? { gamepad: parsedGamepad }
        : def.defaultBinding.gamepad !== undefined
          ? { gamepad: def.defaultBinding.gamepad }
          : {}),
    };
  }

  // Existing custom bindings win over defaults added by a later app version.
  for (const { id } of MATCH_CONTROL_DEFINITIONS) {
    const entry = bindings[id];
    const defaults = DEFINITION_BY_ID[id].defaultBinding;
    for (const other of MATCH_CONTROL_DEFINITIONS) {
      if (other.id === id || controlScope(other.id) !== controlScope(id)) continue;
      const saved = bindings[other.id];
      if (entry.gamepad && gamepadBindingsEqual(entry.gamepad, defaults.gamepad) &&
          gamepadBindingsEqual(entry.gamepad, saved.gamepad)) {
        bindings[id] = { ...bindings[id], gamepad: null };
      }
      if (entry.secondaryKeyboard && keyBindingsEqual(entry.secondaryKeyboard, saved.keyboard)) {
        bindings[id] = { ...bindings[id], secondaryKeyboard: null };
      }
    }
  }

  return {
    seatCameraBehavior: parseSeatCameraBehavior(record.seatCameraBehavior),
    gamepadGlyphOverride: parseGamepadGlyphOverride(record.gamepadGlyphOverride),
    gamepadVibration:
      typeof record.gamepadVibration === "boolean"
        ? record.gamepadVibration
        : DEFAULT_MATCH_CONTROLS.gamepadVibration,
    bindings,
  };
}

/** Infers a physical `KeyboardEvent.code` when synthetic events omit `.code`. */
export function inferEventCode(event: KeyboardEventLike): string {
  if (typeof event.code === "string" && event.code.length > 0) {
    return event.code;
  }
  const key = event.key;
  if (key === "/") return "Slash";
  if (key === " ") return "Space";
  if (key === "Enter") return "Enter";
  if (key === "Escape") return "Escape";
  if (key === "Tab") return "Tab";
  if (key === "Backspace") return "Backspace";
  if (key === "Delete") return "Delete";
  if (key === "Home") return "Home";
  if (key === "End") return "End";
  if (key === "Control") return "ControlLeft";
  if (key === "Shift") return "ShiftLeft";
  if (key === "Alt") return "AltLeft";
  if (key === "Meta") return "MetaLeft";
  if (/^F([1-9]|1[0-2])$/.test(key)) return key;
  if (/^[0-9]$/.test(key)) return `Digit${key}`;
  if (/^[a-zA-Z]$/.test(key)) return `Key${key.toUpperCase()}`;
  const shiftedDigits: Readonly<Record<string, string>> = {
    ")": "Digit0",
    "!": "Digit1",
    "@": "Digit2",
    "#": "Digit3",
    $: "Digit4",
    "%": "Digit5",
    "^": "Digit6",
    "&": "Digit7",
    "*": "Digit8",
    "(": "Digit9",
  };
  const digitCode = shiftedDigits[key];
  if (digitCode) return digitCode;
  return key;
}

/**
 * Checks whether a non-modifier-only `KeyBinding` matches a `keydown` event.
 * Standalone `"Control"` bindings are handled via modifier-release tracking so
 * pressing `Ctrl+C` or `Ctrl+Shift+1` never misfires full control.
 */
export function matchKeyBinding(
  event: KeyboardEventLike,
  binding: KeyBinding | null | undefined,
): boolean {
  if (!binding) return false;
  const normalized = normalizeKeyBinding(binding);
  if (normalized.code === "Control") {
    if (event.altKey || event.metaKey) return false;
    if (normalized.shift) {
      return (
        (event.key === "Control" && event.shiftKey) ||
        (event.key === "Shift" && event.ctrlKey)
      );
    }
    return event.key === "Control" && !event.shiftKey;
  }

  const eventCode = inferEventCode(event);
  if (eventCode !== normalized.code) return false;
  return (
    Boolean(event.ctrlKey) === Boolean(normalized.ctrl) &&
    Boolean(event.shiftKey) === Boolean(normalized.shift) &&
    Boolean(event.altKey) === Boolean(normalized.alt) &&
    Boolean(event.metaKey) === Boolean(normalized.meta)
  );
}

/** Checks whether an action's primary or secondary keyboard binding matches `event`. */
export function matchActionBinding(
  event: KeyboardEventLike,
  entry: ControlBindingEntry,
): boolean {
  return (
    matchKeyBinding(event, entry.keyboard) ||
    matchKeyBinding(event, entry.secondaryKeyboard)
  );
}

/**
 * Captures a new `KeyBinding` from a `keydown` event during interactive rebinding.
 * Returns `null` when only a modifier key was pressed (wait for the key or
 * modifier release).
 */
export function captureKeyBindingOnKeyDown(
  event: KeyboardEventLike,
): KeyBinding | null {
  const code = inferEventCode(event);
  if (!code || STANDALONE_MODIFIER_CODES.has(code)) {
    return null;
  }
  return normalizeKeyBinding({
    code,
    ctrl: event.ctrlKey,
    shift: event.shiftKey,
    alt: event.altKey,
    meta: event.metaKey,
  });
}

/**
 * Captures a standalone `Ctrl` or `Ctrl + Shift` chord when the Control key is
 * released without pressing any other key.
 */
export function captureControlChordOnKeyUp(shiftSeen: boolean): KeyBinding {
  return normalizeKeyBinding({
    code: "Control",
    shift: shiftSeen,
  });
}

/**
 * Rebinds an action's primary keyboard shortcut. If another action already uses
 * the exact same binding, that conflicting action is cleared and returned so
 * the caller can notify the player via toast.
 */
export function rebindMatchControl(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
  nextBinding: KeyBinding | null,
): {
  readonly config: MatchControlsConfig;
  readonly clearedActions: readonly MatchControlDefinition[];
} {
  const normalized = nextBinding ? normalizeKeyBinding(nextBinding) : null;
  const nextBindings: Record<MatchControlActionId, ControlBindingEntry> = {
    ...config.bindings,
  };
  const clearedActions: MatchControlDefinition[] = [];

  if (normalized) {
    for (const def of MATCH_CONTROL_DEFINITIONS) {
      if (def.id === actionId || controlScope(def.id) !== controlScope(actionId)) continue;
      const existing = nextBindings[def.id];
      const matchesPrimary = keyBindingsEqual(existing.keyboard, normalized);
      const matchesSecondary = keyBindingsEqual(
        existing.secondaryKeyboard,
        normalized,
      );
      if (matchesPrimary || matchesSecondary) {
        nextBindings[def.id] = {
          ...existing,
          keyboard: matchesPrimary ? null : existing.keyboard,
          ...(existing.secondaryKeyboard !== undefined
            ? {
                secondaryKeyboard: matchesSecondary
                  ? null
                  : existing.secondaryKeyboard,
              }
            : {}),
        };
        clearedActions.push(def);
      }
    }
  }

  const defaultEntry = DEFINITION_BY_ID[actionId].defaultBinding;
  // Reset must not silently restore Enter over another action's explicit mapping.
  const secondary = keyBindingsEqual(normalized, defaultEntry.keyboard)
    ? defaultEntry.secondaryKeyboard : null;
  const taken = secondary && MATCH_CONTROL_DEFINITIONS.some(({ id }) =>
    id !== actionId && controlScope(id) === controlScope(actionId) &&
    (keyBindingsEqual(nextBindings[id].keyboard, secondary) ||
      keyBindingsEqual(nextBindings[id].secondaryKeyboard, secondary)));
  nextBindings[actionId] = {
    ...nextBindings[actionId],
    keyboard: normalized,
    secondaryKeyboard: taken ? null : secondary ?? null,
  };

  return {
    config: {
      ...config,
      bindings: nextBindings,
    },
    clearedActions,
  };
}

/** Resets a single action back to its default keyboard binding. */
export function resetMatchControl(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
): MatchControlsConfig {
  const defaultBinding = DEFINITION_BY_ID[actionId].defaultBinding;
  const result = rebindMatchControl(config, actionId, defaultBinding.keyboard);
  return result.config;
}

/**
 * Rebinds an action's controller button/chord. Any conflicting action using
 * the exact same button/modifier pair is cleared and returned for toast notice.
 */
export function rebindMatchGamepadControl(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
  nextBinding: GamepadBinding | null,
): {
  readonly config: MatchControlsConfig;
  readonly clearedActions: readonly MatchControlDefinition[];
} {
  const normalized: GamepadBinding | null = nextBinding
    ? {
        button: nextBinding.button,
        ...(nextBinding.modifier && nextBinding.modifier !== nextBinding.button
          ? { modifier: nextBinding.modifier }
          : {}),
      }
    : null;
  const nextBindings: Record<MatchControlActionId, ControlBindingEntry> = {
    ...config.bindings,
  };
  const clearedActions: MatchControlDefinition[] = [];

  if (normalized) {
    for (const def of MATCH_CONTROL_DEFINITIONS) {
      if (def.id === actionId || controlScope(def.id) !== controlScope(actionId)) continue;
      const existing = nextBindings[def.id];
      if (gamepadBindingsEqual(existing.gamepad, normalized)) {
        nextBindings[def.id] = {
          ...existing,
          gamepad: null,
        };
        clearedActions.push(def);
      }
    }
  }

  nextBindings[actionId] = {
    ...nextBindings[actionId],
    gamepad: normalized,
  };

  return {
    config: {
      ...config,
      bindings: nextBindings,
    },
    clearedActions,
  };
}

/** Resets a single action back to its default controller binding. */
export function resetMatchGamepadControl(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
): MatchControlsConfig {
  const defaultBinding = DEFINITION_BY_ID[actionId].defaultBinding;
  return rebindMatchGamepadControl(
    config,
    actionId,
    defaultBinding.gamepad ?? null,
  ).config;
}

/** True when a single action's primary keyboard binding differs from default. */
export function isMatchControlCustomized(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
): boolean {
  return !keyBindingsEqual(
    config.bindings[actionId].keyboard,
    DEFINITION_BY_ID[actionId].defaultBinding.keyboard,
  );
}

/** True when a single action's controller binding differs from default. */
export function isMatchGamepadControlCustomized(
  config: MatchControlsConfig,
  actionId: MatchControlActionId,
): boolean {
  return !gamepadBindingsEqual(
    config.bindings[actionId].gamepad ?? null,
    DEFINITION_BY_ID[actionId].defaultBinding.gamepad ?? null,
  );
}

/** True when any control binding or camera/controller preference differs from defaults. */
export function hasCustomMatchControls(config: MatchControlsConfig): boolean {
  if (
    config.seatCameraBehavior !== DEFAULT_MATCH_CONTROLS.seatCameraBehavior ||
    config.gamepadGlyphOverride !== DEFAULT_MATCH_CONTROLS.gamepadGlyphOverride ||
    config.gamepadVibration !== DEFAULT_MATCH_CONTROLS.gamepadVibration
  ) {
    return true;
  }
  return MATCH_CONTROL_DEFINITIONS.some(
    (def) =>
      isMatchControlCustomized(config, def.id) ||
      isMatchGamepadControlCustomized(config, def.id),
  );
}

const KEY_CODE_LABELS: Readonly<Record<string, string>> = {
  Space: "Space",
  Enter: "Enter",
  NumpadEnter: "Num Enter",
  Escape: "Esc",
  Backspace: "Backspace",
  Delete: "Del",
  Tab: "Tab",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PgUp",
  PageDown: "PgDn",
  Insert: "Ins",
  Control: "Ctrl",
};

/** Formats a physical key code into a short keycap label. */
export function formatKeyCode(code: string): string {
  const direct = KEY_CODE_LABELS[code];
  if (direct) return direct;
  if (code.startsWith("Key") && code.length === 4) {
    return code.slice(3).toUpperCase();
  }
  if (code.startsWith("Digit") && code.length === 6) {
    return code.slice(5);
  }
  if (code.startsWith("Numpad") && code.length > 6) {
    return `Num ${code.slice(6)}`;
  }
  return code;
}

/** Formats a `KeyBinding` into a crisp keycap string (e.g. `"Shift + 1"`, `"Space"`). */
export function formatKeyBinding(binding: KeyBinding | null): string {
  if (!binding) return "Unbound";
  const normalized = normalizeKeyBinding(binding);
  if (normalized.code === "Control") {
    const parts = ["Ctrl"];
    if (normalized.shift) parts.push("Shift");
    if (normalized.alt) parts.push("Alt");
    if (normalized.meta) parts.push("Meta");
    return parts.join(" + ");
  }
  const parts: string[] = [];
  if (normalized.ctrl) parts.push("Ctrl");
  if (normalized.shift) parts.push("Shift");
  if (normalized.alt) parts.push("Alt");
  if (normalized.meta) parts.push("Meta");
  parts.push(formatKeyCode(normalized.code));
  return parts.join(" + ");
}

/**
 * Infers controller glyph family from `Gamepad.id` for Xbox, PlayStation,
 * Nintendo Switch, GameCube, Wii, and generic controllers.
 */
export function detectGamepadGlyphFamily(
  gamepadId: string,
): GamepadGlyphFamily {
  return detectControllerFamily(gamepadId);
}
