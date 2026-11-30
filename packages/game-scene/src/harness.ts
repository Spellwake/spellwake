import { z } from "zod";
import type {
  PlayerCommand,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type {
  CameraAngleMode,
  GraphicsQuality,
  RenderLightingMode,
  SceneMetrics,
} from "./graphics";
import type {
  SceneScreenshotOptions,
  SceneScreenshotResult,
} from "./live-match-scene";
import type { RoomCatalogEntry, SceneResult } from "./room-manifest";
import type { SceneEffectEvent } from "./vfx";

/** Camera view state exposed identically to human UI and bot/QA harnesses. */
export type HarnessViewState =
  | { kind: "seat"; seatId: string }
  | { kind: "overview" };

/**
 * Seat-scoped observation returned to a bot or test harness.
 * Carries the exact same `PlayerSnapshot` the human player sees, with zero
 * hidden-information leakage and explicit legal-action metadata.
 */
export type SceneHarnessObservation = {
  matchId: string | null;
  gameId: string;
  viewerSeatId: string;
  view: HarnessViewState;
  seatNames: Record<string, string>;
  snapshot: PlayerSnapshot;
  playableHandHandles: readonly string[];
  hasPriority: boolean;
  activeDecisionId: string | null;
  activeRoomId: string;
  graphicsQuality: GraphicsQuality;
  cameraAngle: CameraAngleMode;
  metrics: SceneMetrics | null;
};

/** Options for taking a screenshot through the harness bridge. */
export const HarnessScreenshotRequestSchema = z.object({
  format: z.enum(["image/png", "image/webp", "image/jpeg"]).optional(),
  quality: z.number().min(0.1).max(1).optional(),
  maxWidth: z.number().int().min(160).max(3840).optional(),
  viewMode: z.enum(["current", "seat", "overview"]).optional(),
});
export type HarnessScreenshotRequest = z.infer<
  typeof HarnessScreenshotRequestSchema
>;

/**
 * Reusable control & observation bridge for both local AI bots and E2E/dev harnesses.
 * Every gameplay action routes through the exact same `sendAction` pipeline used by humans.
 */
export type SceneHarnessBridge = {
  readonly version: "1";
  getObservation(): SceneHarnessObservation;
  dispatchAction(
    action: PlayerCommand["action"],
  ): Promise<SceneResult<{ accepted: true }>>;
  setView(view: HarnessViewState): void;
  setGraphicsQuality(quality: GraphicsQuality): void;
  setCameraAngle(angle: CameraAngleMode): void;
  setRoom(roomId: string): void;
  listRooms(): readonly RoomCatalogEntry[];
  setFreeLook?(enabled: boolean): void;
  setLightingMode?(mode: RenderLightingMode): void;
  triggerEffect(event: SceneEffectEvent): boolean;
  captureScreenshot(
    request?: HarnessScreenshotRequest,
  ): SceneResult<SceneScreenshotResult & { view: HarnessViewState }>;
};

const HARNESS_WINDOW_KEY = "__SPELLWAKE_SCENE_HARNESS__" as const;

type HarnessWindow = Window & {
  [HARNESS_WINDOW_KEY]?: SceneHarnessBridge | undefined;
};

/**
 * Attach a `SceneHarnessBridge` to `window.__SPELLWAKE_SCENE_HARNESS__` (dev/harness only)
 * and return a cleanup callback that removes it cleanly on unmount.
 */
export function registerWindowSceneHarness(
  bridge: SceneHarnessBridge,
): () => void {
  if (typeof window === "undefined") return () => undefined;
  const host = window as HarnessWindow;
  host[HARNESS_WINDOW_KEY] = bridge;
  return () => {
    if (host[HARNESS_WINDOW_KEY] === bridge) {
      delete host[HARNESS_WINDOW_KEY];
    }
  };
}

/** Read the currently registered scene harness bridge, if any. */
export function readWindowSceneHarness(): SceneHarnessBridge | null {
  if (typeof window === "undefined") return null;
  return (window as HarnessWindow)[HARNESS_WINDOW_KEY] ?? null;
}

/** Validate an untrusted screenshot request from a bot or test runner. */
export function parseHarnessScreenshotRequest(
  raw: unknown,
): SceneResult<SceneScreenshotOptions> {
  if (raw === undefined || raw === null) {
    return { status: "success", data: {} };
  }
  const parsed = HarnessScreenshotRequestSchema.safeParse(raw);
  if (!parsed.success) {
    return {
      status: "fail",
      reason: `Invalid screenshot request: ${parsed.error.issues[0]?.message ?? "bad input"}`,
    };
  }
  const { format, quality, maxWidth, viewMode } = parsed.data;
  return {
    status: "success",
    data: {
      format,
      quality,
      maxWidth,
      tiltedOverride:
        viewMode === "seat"
          ? true
          : viewMode === "overview"
            ? false
            : undefined,
    },
  };
}
