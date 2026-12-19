import { atom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import {
  parseCameraAngleMode,
  parseGraphicsQuality,
  type CameraAngleMode,
  type GraphicsQuality,
} from "@spellwake/game-scene/graphics";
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
  spikeFastMode: false,
};

const level = (value: unknown, fallback: number): number =>
  typeof value === "number" && Number.isFinite(value)
    ? Math.min(100, Math.max(0, Math.round(value)))
    : fallback;

/** Whatever was stored, as settings that can be shown: unknown or damaged values fall back. */
export function readPreferences(
  stored: unknown,
  allowSceneOverrides = isDeveloperToolsEnabled(),
): MatchPreferences {
  const record =
    typeof stored === "object" && stored !== null
      ? (stored as Record<string, unknown>)
      : {};
  return {
    master: level(record.master, DEFAULT_PREFERENCES.master),
    music: level(record.music, DEFAULT_PREFERENCES.music),
    effects: level(record.effects, DEFAULT_PREFERENCES.effects),
    autoTap:
      typeof record.autoTap === "boolean"
        ? record.autoTap
        : DEFAULT_PREFERENCES.autoTap,
    graphicsQuality: !allowSceneOverrides
      ? DEFAULT_PREFERENCES.graphicsQuality
      : parseGraphicsQuality(
          record.graphicsQuality,
          DEFAULT_PREFERENCES.graphicsQuality,
        ),
    cameraAngle: !allowSceneOverrides
      ? DEFAULT_PREFERENCES.cameraAngle
      : parseCameraAngleMode(
          record.cameraAngle,
          DEFAULT_PREFERENCES.cameraAngle,
        ),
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
  showPerfHud: boolean;
};

export const DEFAULT_DEV_SCENE_OPTIONS: DevSceneOptions = {
  freeLook: false,
  showPerfHud: false,
};

/** Non-prod developer options atom. Production builds ignore and strip these controls. */
export const devSceneOptionsAtom = atom<DevSceneOptions>(
  DEFAULT_DEV_SCENE_OPTIONS,
);

/**
 * True only in local/non-production builds. Production bundles dead-code-eliminate
 * all developer scene controls (Free-Look camera and performance HUD).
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

/**
 * Canonical native AI game-chat author format emitted by `app.send_native_ai_game_message`
 * (`AI_Bot_<seat>` / `AI_Advanced_<seat>`).
 */
export interface ParsedAiChatAuthor {
  aiTier: "normal" | "advanced";
  seatNumber: number;
  displayName: string;
}

const AI_CHAT_AUTHOR_RE = /^AI_(Advanced|Bot)_([1-9]\d*)$/;

/** Recognizes native AI seat authors in table chat for bot portraits and fallback labels. */
export function parseAiChatAuthor(
  author: string | null | undefined,
): ParsedAiChatAuthor | null {
  if (!author) return null;
  const match = AI_CHAT_AUTHOR_RE.exec(author.trim());
  if (!match) return null;
  const aiTier = match[1] === "Advanced" ? "advanced" : "normal";
  const seatNumber = Number(match[2]);
  const displayName = aiTier === "advanced" ? "Advanced AI" : "Basic Bot";
  return { aiTier, seatNumber, displayName };
}

/** Resolves the table-chat display label and optional app-tooltip label for a sender. */
export function resolveTableChatSender(
  senderId: string,
  rawSenderName: string,
  seatNames?: ReadonlyMap<string, string>,
): {
  displayName: string;
  tooltipLabel: string;
  aiTier: "normal" | "advanced" | null;
} {
  const ai = parseAiChatAuthor(rawSenderName);
  const resolvedSeatName = senderId ? seatNames?.get(senderId)?.trim() : undefined;
  if (ai) {
    const displayName = resolvedSeatName || ai.displayName;
    const tierTag = ai.aiTier === "advanced" ? "Advanced AI" : "Basic Bot";
    const tooltipLabel =
      resolvedSeatName && resolvedSeatName !== tierTag
        ? `${resolvedSeatName} · ${tierTag}`
        : displayName;
    return { displayName, tooltipLabel, aiTier: ai.aiTier };
  }
  const displayName = resolvedSeatName || rawSenderName || "Player";
  return { displayName, tooltipLabel: displayName, aiTier: null };
}
