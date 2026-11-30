import { atom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import {
  parseCameraAngleMode,
  parseGraphicsQuality,
  type CameraAngleMode,
  type GraphicsQuality,
  type RenderLightingMode,
} from "@spellwake/game-scene";
import type { MatchChatEntry } from "./match-sources";

/**
 * Table chat and match settings, as approved (CM-01 to CM-11), extended with
 * client-local 3D graphics preferences and non-production developer controls.
 */

/** A player's own match settings, kept on this device. Nothing here is sent to the game. */
export interface MatchPreferences {
  /** Each 0 to 100. Master scales the other two. */
  master: number;
  music: number;
  effects: number;
  /** A personal preference for paying costs. It never casts or taps by being changed. */
  autoTap: boolean;
  /** Graphics preset controlling DPR, shadow maps, specular lights, and POM shaders. */
  graphicsQuality: GraphicsQuality;
  /** Gameplay camera tilt: classic overhead-tilt or deeper room framing. */
  cameraAngle: CameraAngleMode;
  /** Selected 3D room ID, or "auto" to pick the default hosted room. */
  roomId: string;
  /** Spike Fast Mode: trims VFX, card travel, and camera impulse durations. */
  spikeFastMode: boolean;
}

export const DEFAULT_PREFERENCES: MatchPreferences = {
  master: 80,
  music: 50,
  effects: 80,
  autoTap: true,
  graphicsQuality: "high",
  cameraAngle: "room",
  roomId: "auto",
  spikeFastMode: false,
};

const level = (value: unknown, fallback: number): number =>
  typeof value === "number" && Number.isFinite(value)
    ? Math.min(100, Math.max(0, Math.round(value)))
    : fallback;

/** Whatever was stored, as settings that can be shown: unknown or damaged values fall back. */
export function readPreferences(stored: unknown): MatchPreferences {
  const record =
    typeof stored === "object" && stored !== null
      ? (stored as Record<string, unknown>)
      : {};
  const roomId =
    typeof record.roomId === "string" && record.roomId.trim().length > 0
      ? record.roomId.trim()
      : DEFAULT_PREFERENCES.roomId;
  return {
    master: level(record.master, DEFAULT_PREFERENCES.master),
    music: level(record.music, DEFAULT_PREFERENCES.music),
    effects: level(record.effects, DEFAULT_PREFERENCES.effects),
    autoTap:
      typeof record.autoTap === "boolean"
        ? record.autoTap
        : DEFAULT_PREFERENCES.autoTap,
    graphicsQuality: parseGraphicsQuality(
      record.graphicsQuality,
      DEFAULT_PREFERENCES.graphicsQuality,
    ),
    cameraAngle: parseCameraAngleMode(
      record.cameraAngle,
      DEFAULT_PREFERENCES.cameraAngle,
    ),
    roomId,
    spikeFastMode:
      typeof record.spikeFastMode === "boolean"
        ? record.spikeFastMode
        : DEFAULT_PREFERENCES.spikeFastMode,
  };
}

/** Stored as it is changed: there is no Save. */
export const matchPreferences = atomWithStorage<unknown>(
  "spellwake:match:preferences:v1",
  DEFAULT_PREFERENCES,
  undefined,
  { getOnInit: true },
);

/** Non-production developer scene options (in-memory only, gated off in production builds). */
export type DevSceneOptions = {
  freeLook: boolean;
  lightingMode: RenderLightingMode;
  showPerfHud: boolean;
  previewSeatCount: 2 | 4 | 6 | null;
  directorOpen: boolean;
  showAnchorDebug: boolean;
  showEdgeZones: boolean;
  foilAllCards: boolean;
};

export const DEFAULT_DEV_SCENE_OPTIONS: DevSceneOptions = {
  freeLook: false,
  lightingMode: "baked",
  showPerfHud: false,
  previewSeatCount: null,
  directorOpen: false,
  showAnchorDebug: false,
  showEdgeZones: false,
  foilAllCards: false,
};

/** Non-prod developer options atom. Production builds ignore and strip these controls. */
export const devSceneOptionsAtom = atom<DevSceneOptions>(
  DEFAULT_DEV_SCENE_OPTIONS,
);

/**
 * True only in local/non-production builds. Production bundles dead-code-eliminate
 * all developer scene controls (Free-Look camera, raw lighting diagnostic, seat override).
 */
export function isDeveloperToolsEnabled(): boolean {
  return Boolean(import.meta.env.DEV);
}

/** A table message may be this long, counted in characters as a reader sees them. */
export const CHAT_LIMIT = 4000;

/**
 * The draft after a send settles. Only the exact text that was sent is
 * cleared: words typed since, or a message that was refused, stay.
 */
export function settleDraft(
  current: string,
  sent: string,
  accepted: boolean,
): string {
  return accepted && current === sent ? "" : current;
}

/**
 * Whether the chat button shows its dot: someone else has written since the
 * last message this player actually saw.
 */
export function hasUnseen(
  messages: readonly MatchChatEntry[],
  lastSeenId: string | null,
): boolean {
  const from =
    lastSeenId === null
      ? -1
      : messages.findIndex((message) => message.id === lastSeenId);
  if (lastSeenId !== null && from < 0) return false;
  return messages.slice(from + 1).some((message) => !message.isMine);
}
