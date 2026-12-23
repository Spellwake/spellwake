import { createContext, useContext } from "react";
import { atom, useAtom, type PrimitiveAtom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import {
  parseCameraAngleMode,
  parseGraphicsQuality,
  type CameraAngleMode,
  type GraphicsQuality,
} from "@spellwake/game-scene/graphics";
import type { MessageReactionSummary } from "@spellwake/application-contracts";
import type {
  GameResult,
  MatchChatEntry,
  MatchChatStatusEvent,
} from "./match-sources";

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
  allowSceneOverrides = false,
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
export type DevSceneOptions = Pick<MatchPreferences, "graphicsQuality" | "cameraAngle"> & {
  freeLook: boolean;
  showPerfHud: boolean;
};

export const DEFAULT_DEV_SCENE_OPTIONS: DevSceneOptions = {
  graphicsQuality: DEFAULT_PREFERENCES.graphicsQuality,
  cameraAngle: DEFAULT_PREFERENCES.cameraAngle,
  freeLook: false,
  showPerfHud: false,
};

// A scene override belongs to the current approval only. Other routes use defaults.
export const DeveloperScene = createContext<PrimitiveAtom<DevSceneOptions> | null>(null);
const defaults = atom(DEFAULT_DEV_SCENE_OPTIONS);

export function developerScene(scope: string | undefined) {
  return scope ? atom(DEFAULT_DEV_SCENE_OPTIONS) : null;
}

export function useDeveloperScene() {
  const scene = useContext(DeveloperScene);
  const [options, set] = useAtom(scene ?? defaults);
  return [options, scene ? set : ignoreSceneChange] as const;
}

function ignoreSceneChange() {}

/** Development mode alone also includes Vite served over a LAN. */
export function localDevelopmentOrigin(origin: string): boolean {
  try {
    const url = new URL(origin);
    return (url.protocol === "http:" || url.protocol === "https:") &&
      ["127.0.0.1", "[::1]", "localhost"].includes(url.hostname);
  } catch {
    return false;
  }
}

export function isDeveloperToolsEnabled(): boolean {
  return Boolean(import.meta.env.DEV && typeof window !== "undefined" &&
    localDevelopmentOrigin(window.location.origin));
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

export type TableChatTimelineItem = {
  id: string;
  kind: "message" | "system";
  body: string;
  createdAt: string;
  senderKey: string;
  senderName?: string;
  isMine: boolean;
  reactions?: readonly MessageReactionSummary[];
};

/**
 * Merges chat messages and match status events (disconnects, reconnects,
 * eliminations, concessions, game end) into a single chronological list.
 */
export function buildTableChatTimeline(
  messages: readonly MatchChatEntry[],
  statusEvents: readonly MatchChatStatusEvent[] = [],
  seatNames?: ReadonlyMap<string, string>,
): TableChatTimelineItem[] {
  const combined: Array<{ item: TableChatTimelineItem; ms: number; order: number }> = [];
  const seen = new Set<string>();
  let order = 0;

  for (const message of messages) {
    if (seen.has(message.id)) continue;
    seen.add(message.id);
    const resolved = resolveTableChatSender(
      message.senderId,
      message.senderName,
      seatNames,
    );
    const parsed = Date.parse(message.sentAt);
    combined.push({
      item: {
        id: message.id,
        kind: "message",
        body: message.body,
        createdAt: message.sentAt,
        senderKey: message.senderId,
        senderName: resolved.displayName,
        isMine: message.isMine,
        ...(message.reactions && message.reactions.length > 0
          ? { reactions: message.reactions }
          : {}),
      },
      ms: Number.isNaN(parsed) ? 0 : parsed,
      order: order++,
    });
  }

  for (const status of statusEvents) {
    if (!status.body.trim() || seen.has(status.id)) continue;
    seen.add(status.id);
    const parsed = Date.parse(status.occurredAt);
    combined.push({
      item: {
        id: status.id,
        kind: "system",
        body: status.body,
        createdAt: status.occurredAt,
        senderKey: "system",
        isMine: false,
      },
      ms: Number.isNaN(parsed) ? 0 : parsed,
      order: order++,
    });
  }

  combined.sort((a, b) => a.ms - b.ms || a.order - b.order);
  return combined.map((entry) => entry.item);
}

/** Formats a concise system divider line for a completed game result. */
export function formatGameResultStatus(
  result: GameResult,
  viewerSeatId: string,
  seatNames?: ReadonlyMap<string, string>,
): string | null {
  if (result.reason === "You conceded.") return "You conceded";
  if (result.reason === "The opposing team conceded.") {
    return "The opposing team conceded";
  }
  if (result.reason === "Your opponent conceded.") {
    if (seatNames && seatNames.size === 2) {
      for (const [seatId, name] of seatNames.entries()) {
        if (seatId !== viewerSeatId && name.trim()) {
          return `${name.trim()} conceded`;
        }
      }
    }
    return "Your opponent conceded";
  }
  if (result.outcome === "draw") return "Game ended in a draw";
  if (result.outcome === "won") return "You won the game";
  if (result.outcome === "lost") {
    const winners = result.winnerSeatIds
      .map((id) => seatNames?.get(id)?.trim())
      .filter((n): n is string => Boolean(n));
    if (winners.length === 1) return `${winners[0]} won the game`;
    if (winners.length > 1) return `${winners.join(" & ")} won the game`;
    return "You lost the game";
  }
  return null;
}
