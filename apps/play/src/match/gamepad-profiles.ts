import type { GamepadBinding, GamepadButtonCode } from "./controls";

/**
 * Multi-controller Web Gamepad API hardware profiles, button normalization,
 * POV hat D-pad decoding, controller family detection, glyph formatting, and
 * optional dual-rumble haptics.
 *
 * Supports:
 * - Standard Gamepad layout (`mapping === "standard"`): Xbox One / Series X|S,
 *   PlayStation DualShock 4 / PS5 DualSense, Nintendo Switch Pro / Joy-Con,
 *   Steam Deck, 8BitDo, Stadia, and standard XInput controllers.
 * - Non-standard raw HID profiles (`mapping !== "standard"`): GameCube USB
 *   adapters (Official WUP-028, Mayflash, raphnet), Wii Remote / Wii Classic /
 *   Wii U Pro, raw Switch Pro / Joy-Con, raw DualShock / DualSense, and a safe
 *   generic HID fallback.
 */

export type ControllerGlyphFamily =
  | "xbox"
  | "playstation"
  | "nintendo"
  | "gamecube"
  | "wii"
  | "generic";

export type ControllerProfileKind =
  | "standard"
  | "gamecube_adapter"
  | "wii_classic"
  | "wii_remote"
  | "switch_raw"
  | "playstation_raw"
  | "generic_hid";

/** Minimal structural slice of the browser `Gamepad` object for pure unit testing. */
export interface GamepadLike {
  readonly id: string;
  readonly index: number;
  readonly connected: boolean;
  readonly mapping: string;
  readonly buttons: ReadonlyArray<{
    readonly pressed: boolean;
    readonly touched?: boolean;
    readonly value: number;
  }>;
  readonly axes: ReadonlyArray<number>;
  readonly vibrationActuator?: {
    readonly playEffect?: (
      type: "dual-rumble",
      params?: {
        startDelay?: number;
        duration?: number;
        weakMagnitude?: number;
        strongMagnitude?: number;
      },
    ) => Promise<unknown>;
  } | null;
}

export interface ConnectedControllerInfo {
  readonly index: number;
  readonly id: string;
  readonly displayName: string;
  readonly family: ControllerGlyphFamily;
  readonly profile: ControllerProfileKind;
}

export interface NormalizedGamepadState {
  readonly info: ConnectedControllerInfo;
  readonly pressed: ReadonlySet<GamepadButtonCode>;
  readonly leftStickX: number;
  readonly leftStickY: number;
  readonly rightStickX: number;
  readonly rightStickY: number;
}

export const ALL_GAMEPAD_BUTTONS: readonly GamepadButtonCode[] = [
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
];

export const GAMEPAD_MODIFIER_BUTTONS: readonly NonNullable<
  GamepadBinding["modifier"]
>[] = ["lb", "rb", "lt", "rt"];

const ANALOG_TRIGGER_THRESHOLD = 0.55;
const STICK_DEADZONE = 0.28;

const STANDARD_BUTTON_MAP: Readonly<Record<GamepadButtonCode, number>> = {
  south: 0,
  east: 1,
  west: 2,
  north: 3,
  lb: 4,
  rb: 5,
  lt: 6,
  rt: 7,
  view: 8,
  menu: 9,
  l3: 10,
  r3: 11,
  dpad_up: 12,
  dpad_down: 13,
  dpad_left: 14,
  dpad_right: 15,
};

/** Official Nintendo WUP-028 / Mayflash GameCube USB adapter raw HID indices. */
const GAMECUBE_BUTTON_MAP: Partial<Readonly<Record<GamepadButtonCode, number>>> =
  {
    north: 0, // X
    south: 1, // A
    east: 2, // B
    west: 3, // Y
    lt: 4, // L click
    rt: 5, // R click
    rb: 7, // Z
    menu: 9, // Start
    dpad_up: 12,
    dpad_down: 13,
    dpad_left: 14,
    dpad_right: 15,
  };

/** Wii Classic / Wii U Pro raw HID indices. */
const WII_CLASSIC_BUTTON_MAP: Partial<
  Readonly<Record<GamepadButtonCode, number>>
> = {
  east: 0, // A
  south: 1, // B
  north: 2, // X
  west: 3, // Y
  lb: 4, // L
  rb: 5, // R
  lt: 6, // ZL
  rt: 7, // ZR
  view: 8, // -
  menu: 9, // +
  l3: 10,
  r3: 11,
  dpad_up: 12,
  dpad_down: 13,
  dpad_left: 14,
  dpad_right: 15,
};

/** Bare Wii Remote raw HID indices (supports upright & sideways play). */
const WII_REMOTE_BUTTON_MAP: Partial<
  Readonly<Record<GamepadButtonCode, number>>
> = {
  south: 0, // A
  east: 1, // B
  west: 2, // 1
  north: 3, // 2
  view: 4, // -
  menu: 5, // +
  dpad_up: 7,
  dpad_down: 8,
  dpad_left: 9,
  dpad_right: 10,
};

/** Raw DirectInput HID mapping for Switch Pro / Joy-Con when mapping !== "standard". */
const SWITCH_RAW_BUTTON_MAP: Partial<
  Readonly<Record<GamepadButtonCode, number>>
> = {
  south: 0, // B
  east: 1, // A
  west: 2, // Y
  north: 3, // X
  lb: 4, // L
  rb: 5, // R
  lt: 6, // ZL
  rt: 7, // ZR
  view: 8, // -
  menu: 9, // +
  l3: 10,
  r3: 11,
  dpad_up: 12,
  dpad_down: 13,
  dpad_left: 14,
  dpad_right: 15,
};

/** Raw DirectInput HID mapping for DualShock 4 / DualSense when mapping !== "standard". */
const PLAYSTATION_RAW_BUTTON_MAP: Partial<
  Readonly<Record<GamepadButtonCode, number>>
> = {
  west: 0, // Square
  south: 1, // Cross
  east: 2, // Circle
  north: 3, // Triangle
  lb: 4, // L1
  rb: 5, // R1
  lt: 6, // L2
  rt: 7, // R2
  view: 8, // Create / Share
  menu: 9, // Options
  l3: 10,
  r3: 11,
  dpad_up: 12,
  dpad_down: 13,
  dpad_left: 14,
  dpad_right: 15,
};

function matchesGameCubeId(lower: string): boolean {
  return (
    lower.includes("gamecube") ||
    lower.includes("wup-028") ||
    lower.includes("mayflash") ||
    lower.includes("raphnet") ||
    (lower.includes("057e") && lower.includes("0337")) ||
    (lower.includes("0079") &&
      (lower.includes("1846") || lower.includes("1844")))
  );
}

function matchesWiiId(lower: string): boolean {
  return (
    lower.includes("wiimote") ||
    lower.includes("wii remote") ||
    lower.includes("wii classic") ||
    lower.includes("wii u pro") ||
    lower.includes("nintendo rvl") ||
    (lower.includes("057e") &&
      (lower.includes("0306") || lower.includes("0330")))
  );
}

function matchesNintendoSwitchId(lower: string): boolean {
  return (
    lower.includes("nintendo") ||
    lower.includes("switch") ||
    lower.includes("joy-con") ||
    lower.includes("pro controller") ||
    lower.includes("057e")
  );
}

function matchesPlayStationId(lower: string): boolean {
  return (
    lower.includes("dualsense") ||
    lower.includes("dualshock") ||
    lower.includes("playstation") ||
    lower.includes("ps5") ||
    lower.includes("ps4") ||
    lower.includes("054c")
  );
}

function matchesXboxId(lower: string): boolean {
  return (
    lower.includes("xbox") ||
    lower.includes("xinput") ||
    lower.includes("045e") ||
    lower.includes("steam deck") ||
    lower.includes("steam virtual gamepad")
  );
}

/**
 * Infers the controller glyph family from `Gamepad.id` for Xbox, PlayStation,
 * Nintendo Switch, GameCube, Wii, and generic HID controllers.
 */
export function detectControllerFamily(
  gamepadId: string,
): ControllerGlyphFamily {
  const lower = gamepadId.toLowerCase();
  if (matchesGameCubeId(lower)) return "gamecube";
  if (matchesWiiId(lower)) return "wii";
  if (matchesPlayStationId(lower)) return "playstation";
  if (matchesNintendoSwitchId(lower)) return "nintendo";
  if (matchesXboxId(lower)) return "xbox";
  return "generic";
}

/** Selects the hardware button-index profile for a connected `Gamepad`. */
export function detectControllerProfile(
  pad: Pick<GamepadLike, "id" | "mapping" | "buttons">,
): ControllerProfileKind {
  const lower = pad.id.toLowerCase();
  if (pad.mapping === "standard") {
    return "standard";
  }
  if (matchesGameCubeId(lower)) return "gamecube_adapter";
  if (matchesWiiId(lower)) {
    const isClassicOrPro =
      lower.includes("classic") ||
      lower.includes("pro") ||
      lower.includes("0330") ||
      pad.buttons.length >= 12;
    return isClassicOrPro ? "wii_classic" : "wii_remote";
  }
  if (matchesPlayStationId(lower)) return "playstation_raw";
  if (matchesNintendoSwitchId(lower)) return "switch_raw";
  return "generic_hid";
}

/** Short human-readable controller name stripped of verbose browser vendor hex. */
export function formatControllerDisplayName(
  gamepadId: string,
  family: ControllerGlyphFamily,
): string {
  const cleaned = gamepadId
    .replace(/\s*\([^)]*(?:STANDARD GAMEPAD|Vendor:|Product:|0x[0-9a-f]+|[0-9a-f]{4}-[0-9a-f]{4})[^)]*\)/gi, "")
    .trim();
  if (cleaned.length > 0 && cleaned.length <= 44) {
    return cleaned;
  }
  switch (family) {
    case "xbox":
      return "Xbox Controller";
    case "playstation":
      return "PlayStation Controller";
    case "nintendo":
      return "Nintendo Switch Controller";
    case "gamecube":
      return "GameCube Controller";
    case "wii":
      return "Wii Controller";
    default:
      return cleaned.slice(0, 38) || "USB / Bluetooth Controller";
  }
}

export function describeConnectedController(
  pad: Pick<GamepadLike, "id" | "index" | "mapping" | "buttons">,
): ConnectedControllerInfo {
  const family = detectControllerFamily(pad.id);
  const profile = detectControllerProfile(pad);
  return {
    index: pad.index,
    id: pad.id,
    displayName: formatControllerDisplayName(pad.id, family),
    family,
    profile,
  };
}

function buttonMapForProfile(
  profile: ControllerProfileKind,
): Partial<Readonly<Record<GamepadButtonCode, number>>> {
  switch (profile) {
    case "standard":
    case "generic_hid":
      return STANDARD_BUTTON_MAP;
    case "gamecube_adapter":
      return GAMECUBE_BUTTON_MAP;
    case "wii_classic":
      return WII_CLASSIC_BUTTON_MAP;
    case "wii_remote":
      return WII_REMOTE_BUTTON_MAP;
    case "switch_raw":
      return SWITCH_RAW_BUTTON_MAP;
    case "playstation_raw":
      return PLAYSTATION_RAW_BUTTON_MAP;
  }
}

/**
 * Decodes Windows DirectInput 8-way POV hat values (typically axis 9) into
 * cardinal D-pad button codes when raw HID adapters omit discrete D-pad buttons.
 */
function decodePovHatAxis(
  hatValue: number | undefined,
  pressed: Set<GamepadButtonCode>,
): void {
  if (
    typeof hatValue !== "number" ||
    !Number.isFinite(hatValue) ||
    hatValue > 1.05 ||
    hatValue < -1.05
  ) {
    return;
  }
  // Standard DirectInput POV hat encoding across [-1, 1] in 8 steps of 2/7 (~0.2857):
  // -1.00 = N, -0.71 = NE, -0.43 = E, -0.14 = SE, 0.14 = S, 0.43 = SW, 0.71 = W, 1.00 = NW.
  const step = Math.round(((hatValue + 1) / 2) * 7);
  if (step === 0 || step === 1 || step === 7) pressed.add("dpad_up");
  if (step === 1 || step === 2 || step === 3) pressed.add("dpad_right");
  if (step === 3 || step === 4 || step === 5) pressed.add("dpad_down");
  if (step === 5 || step === 6 || step === 7) pressed.add("dpad_left");
}

function applyDeadzone(value: number | undefined): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 0;
  return Math.abs(value) >= STICK_DEADZONE ? value : 0;
}

/**
 * Normalizes any connected `Gamepad` (standard, GameCube, Wii, Switch,
 * PlayStation raw HID, or generic USB) into canonical button and stick state.
 */
export function readNormalizedGamepad(
  pad: GamepadLike,
): NormalizedGamepadState {
  const info = describeConnectedController(pad);
  const map = buttonMapForProfile(info.profile);
  const pressed = new Set<GamepadButtonCode>();

  for (const code of ALL_GAMEPAD_BUTTONS) {
    const idx = map[code];
    if (idx === undefined || idx < 0 || idx >= pad.buttons.length) continue;
    const btn = pad.buttons[idx];
    if (!btn) continue;
    const isAnalogTrigger = code === "lt" || code === "rt";
    if (
      btn.pressed ||
      (isAnalogTrigger && btn.value >= ANALOG_TRIGGER_THRESHOLD)
    ) {
      pressed.add(code);
    }
  }

  // Raw DirectInput adapters (GameCube, Switch raw, DualShock/DualSense raw, generic)
  // frequently report the D-pad on POV hat axis 9 instead of buttons 12..15.
  if (
    info.profile !== "standard" &&
    !pressed.has("dpad_up") &&
    !pressed.has("dpad_down") &&
    !pressed.has("dpad_left") &&
    !pressed.has("dpad_right") &&
    pad.axes.length > 9
  ) {
    decodePovHatAxis(pad.axes[9], pressed);
  }

  // GameCube adapters expose analog L/R travel on axes 3 & 4 before the click stop.
  if (info.profile === "gamecube_adapter") {
    if (typeof pad.axes[3] === "number" && pad.axes[3] > 0.45) {
      pressed.add("lt");
    }
    if (typeof pad.axes[4] === "number" && pad.axes[4] > 0.45) {
      pressed.add("rt");
    }
  }

  const rightXAxis = info.profile === "gamecube_adapter" ? 5 : 2;
  const rightYAxis = info.profile === "gamecube_adapter" ? 2 : 3;

  return {
    info,
    pressed,
    leftStickX: applyDeadzone(pad.axes[0]),
    leftStickY: applyDeadzone(pad.axes[1]),
    rightStickX: applyDeadzone(pad.axes[rightXAxis]),
    rightStickY: applyDeadzone(pad.axes[rightYAxis]),
  };
}

/** Safely reads all currently connected browser gamepads. */
export function getConnectedGamepads(): readonly GamepadLike[] {
  if (
    typeof navigator === "undefined" ||
    typeof navigator.getGamepads !== "function"
  ) {
    return [];
  }
  try {
    const raw = navigator.getGamepads();
    const list: GamepadLike[] = [];
    for (const pad of raw) {
      if (pad?.connected) list.push(pad);
    }
    return list;
  } catch {
    return [];
  }
}

/** Triggers a subtle optional dual-rumble pulse when supported by the controller/browser. */
export function triggerGamepadRumble(
  pad: GamepadLike | null | undefined,
  options: {
    readonly durationMs?: number;
    readonly weak?: number;
    readonly strong?: number;
  } = {},
): void {
  const actuator = pad?.vibrationActuator;
  if (!actuator || typeof actuator.playEffect !== "function") return;
  try {
    void actuator
      .playEffect("dual-rumble", {
        startDelay: 0,
        duration: options.durationMs ?? 55,
        weakMagnitude: options.weak ?? 0.25,
        strongMagnitude: options.strong ?? 0.15,
      })
      .catch(() => undefined);
  } catch {
    // Ignore unsupported haptic actuator errors.
  }
}

const GLYPH_LABELS: Readonly<
  Record<ControllerGlyphFamily, Readonly<Record<GamepadButtonCode, string>>>
> = {
  xbox: {
    south: "A",
    east: "B",
    west: "X",
    north: "Y",
    lb: "LB",
    rb: "RB",
    lt: "LT",
    rt: "RT",
    view: "View",
    menu: "Menu",
    l3: "LS",
    r3: "RS",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
  playstation: {
    south: "✕",
    east: "○",
    west: "□",
    north: "△",
    lb: "L1",
    rb: "R1",
    lt: "L2",
    rt: "R2",
    view: "Create",
    menu: "Options",
    l3: "L3",
    r3: "R3",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
  nintendo: {
    south: "B",
    east: "A",
    west: "Y",
    north: "X",
    lb: "L",
    rb: "R",
    lt: "ZL",
    rt: "ZR",
    view: "−",
    menu: "+",
    l3: "LS",
    r3: "RS",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
  gamecube: {
    south: "A",
    east: "B",
    west: "Y",
    north: "X",
    lb: "L",
    rb: "Z",
    lt: "L",
    rt: "R",
    view: "Start",
    menu: "Start",
    l3: "LS",
    r3: "C-Stick",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
  wii: {
    south: "B",
    east: "A",
    west: "Y",
    north: "X",
    lb: "L",
    rb: "R",
    lt: "ZL",
    rt: "ZR",
    view: "−",
    menu: "+",
    l3: "LS",
    r3: "RS",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
  generic: {
    south: "Btn 1",
    east: "Btn 2",
    west: "Btn 3",
    north: "Btn 4",
    lb: "L1",
    rb: "R1",
    lt: "L2",
    rt: "R2",
    view: "Select",
    menu: "Start",
    l3: "L3",
    r3: "R3",
    dpad_up: "D-Up",
    dpad_down: "D-Down",
    dpad_left: "D-Left",
    dpad_right: "D-Right",
  },
};

/** Formats a single canonical gamepad button into a controller-specific glyph label. */
export function formatGamepadButton(
  button: GamepadButtonCode,
  family: ControllerGlyphFamily,
): string {
  return GLYPH_LABELS[family][button];
}

/** Formats an optional `GamepadBinding` (including modifier chords like `LT + A`). */
export function formatGamepadBinding(
  binding: GamepadBinding | null | undefined,
  family: ControllerGlyphFamily = "xbox",
): string {
  if (!binding) return "Unbound";
  const main = formatGamepadButton(binding.button, family);
  if (binding.modifier) {
    return `${formatGamepadButton(binding.modifier, family)} + ${main}`;
  }
  return main;
}

/** Human-friendly family label for Settings UI. */
export function formatControllerFamilyLabel(
  family: ControllerGlyphFamily,
): string {
  switch (family) {
    case "xbox":
      return "Xbox";
    case "playstation":
      return "PlayStation";
    case "nintendo":
      return "Nintendo Switch";
    case "gamecube":
      return "GameCube";
    case "wii":
      return "Wii";
    case "generic":
      return "Controller";
  }
}
