import { z } from "zod";

/** Supported graphics quality tiers for 3D tabletop and room rendering. */
export const GraphicsQualitySchema = z.enum([
  "ultra",
  "high",
  "medium",
  "potato",
]);
export type GraphicsQuality = z.infer<typeof GraphicsQualitySchema>;

/** Supported gameplay camera angle presets. */
export const CameraAngleModeSchema = z.enum(["classic", "room"]);
export type CameraAngleMode = z.infer<typeof CameraAngleModeSchema>;

/** Developer diagnostic lighting mode for comparing baked Cycles lightmaps vs raw GLB lighting. */
export const RenderLightingModeSchema = z.enum(["baked", "raw"]);
export type RenderLightingMode = z.infer<typeof RenderLightingModeSchema>;

/** Resolved runtime GPU settings derived from a GraphicsQuality tier. */
export type GraphicsProfile = {
  quality: GraphicsQuality;
  maxPixelRatio: number;
  effectivePixelRatio: number;
  shadowsEnabled: boolean;
  shadowMapSize: number;
  specularLightsEnabled: boolean;
  pomScale: number;
  heroDetailEnabled: boolean;
  roomEnvIntensityBaked: number;
  roomEnvIntensityRaw: number;
  vfxEnabled: boolean;
  maxAnisotropy: number;
};

/** Live renderer performance metrics reported to optional dev telemetry subscribers. */
export type SceneMetrics = {
  fps: number;
  cpuMs: number;
  drawCalls: number;
  triangles: number;
  roomId: string | null;
  roomLoaded: boolean;
  glbSizeMB: number | null;
  quality: GraphicsQuality;
};

/** Ordered presets presented in Settings UI. */
export const GRAPHICS_QUALITY_OPTIONS: ReadonlyArray<{
  value: GraphicsQuality;
  label: string;
}> = [
  { value: "ultra", label: "Ultra" },
  { value: "high", label: "High" },
  { value: "medium", label: "Medium" },
  { value: "potato", label: "Potato" },
];

/** Ordered camera angle options presented in Settings UI. */
export const CAMERA_ANGLE_OPTIONS: ReadonlyArray<{
  value: CameraAngleMode;
  label: string;
}> = [
  { value: "classic", label: "Classic" },
  { value: "room", label: "Room" },
];

/** Parse an untrusted graphics quality value with safe fallback. */
export function parseGraphicsQuality(
  value: unknown,
  fallback: GraphicsQuality = "high",
): GraphicsQuality {
  const parsed = GraphicsQualitySchema.safeParse(value);
  return parsed.success ? parsed.data : fallback;
}

/** Parse an untrusted camera angle value with safe fallback. */
export function parseCameraAngleMode(
  value: unknown,
  fallback: CameraAngleMode = "classic",
): CameraAngleMode {
  const parsed = CameraAngleModeSchema.safeParse(value);
  return parsed.success ? parsed.data : fallback;
}

/** Pure resolver: compute deterministic WebGL budgets for a quality tier. */
export function resolveGraphicsProfile(
  quality: GraphicsQuality,
  devicePixelRatio = 1,
): GraphicsProfile {
  const safeDpr =
    Number.isFinite(devicePixelRatio) && devicePixelRatio > 0
      ? devicePixelRatio
      : 1;

  switch (quality) {
    case "ultra":
      return {
        quality,
        maxPixelRatio: 2.0,
        effectivePixelRatio: Math.min(2.0, safeDpr),
        shadowsEnabled: true,
        shadowMapSize: 2048,
        specularLightsEnabled: true,
        pomScale: 0.016,
        heroDetailEnabled: true,
        roomEnvIntensityBaked: 0.72,
        roomEnvIntensityRaw: 0.38,
        vfxEnabled: true,
        maxAnisotropy: 8,
      };
    case "high":
      return {
        quality,
        maxPixelRatio: 1.5,
        effectivePixelRatio: Math.min(1.5, safeDpr),
        shadowsEnabled: true,
        shadowMapSize: 2048,
        specularLightsEnabled: true,
        pomScale: 0.016,
        heroDetailEnabled: true,
        roomEnvIntensityBaked: 0.72,
        roomEnvIntensityRaw: 0.38,
        vfxEnabled: true,
        maxAnisotropy: 8,
      };
    case "medium":
      return {
        quality,
        maxPixelRatio: 1.0,
        effectivePixelRatio: Math.min(1.0, safeDpr),
        shadowsEnabled: true,
        shadowMapSize: 1024,
        specularLightsEnabled: true,
        pomScale: 0.011,
        heroDetailEnabled: true,
        roomEnvIntensityBaked: 0.35,
        roomEnvIntensityRaw: 0.25,
        vfxEnabled: true,
        maxAnisotropy: 4,
      };
    case "potato":
      return {
        quality,
        maxPixelRatio: 0.75,
        effectivePixelRatio: Math.min(0.75, safeDpr),
        shadowsEnabled: false,
        shadowMapSize: 0,
        specularLightsEnabled: false,
        pomScale: 0,
        heroDetailEnabled: false,
        roomEnvIntensityBaked: 0,
        roomEnvIntensityRaw: 0,
        vfxEnabled: false,
        maxAnisotropy: 1,
      };
  }
}
