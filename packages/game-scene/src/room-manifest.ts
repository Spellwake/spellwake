import { z } from "zod";

/** Standard discriminated result type for scene manifest and asset operations. */
export type SceneResult<T> =
  | { status: "success"; data: T }
  | { status: "fail"; reason: string };

/** Built-in zero-asset procedural tabletop room ID. */
export const PROCEDURAL_FELT_ROOM_ID = "procedural-felt" as const;

const Vec3Schema = z.tuple([z.number(), z.number(), z.number()]);

/** Real-time specular-only light placed at a baked Blender light fixture position. */
export const SpecularLightSpecSchema = z.object({
  name: z.string(),
  kind: z.enum(["spot", "point"]),
  posThree: Vec3Schema,
  targetThree: Vec3Schema.nullable().optional(),
  color: z.string(),
  intensity: z.number().nonnegative(),
  distance: z.number().positive(),
  angle: z.number().positive().optional(),
  penumbra: z.number().min(0).max(1).optional(),
});
export type SpecularLightSpec = z.infer<typeof SpecularLightSpecSchema>;

/** Optional hero material names and detail-texture folders for table, chairs, and floor. */
export const RoomHeroConfigSchema = z.object({
  floorMaterialNames: z.array(z.string()).default(["Ground-2"]),
  tableMaterialNames: z.array(z.string()).default(["Table2-16"]),
  chairMaterialNames: z.array(z.string()).default(["Table2-17"]),
  chairNodePattern: z.string().default("dinnerchair"),
  floorTextureDir: z.string().optional(),
  tableTextureDir: z.string().optional(),
});
export type RoomHeroConfig = z.infer<typeof RoomHeroConfigSchema>;

/** Manifest describing one baked Blender Cycles room pack. */
export const RoomManifestSchema = z
  .object({
    id: z.string().optional(),
    name: z.string().optional(),
    sceneName: z.string().optional(),
    tableMode: z.enum(["native", "replaced"]).default("native"),
    maxSeats: z.number().int().min(2).max(8).optional(),
    maxPlayers: z.number().int().min(2).max(8).optional(),
    glbFile: z.string().min(1),
    glbSizeMB: z.number().nonnegative().default(0),
    probeFile: z.string().min(1),
    tableObject: z.string().optional(),
    tableMeshName: z.string().optional(),
    tableDimensionsMeters: Vec3Schema.optional(),
    tableCenterThree: Vec3Schema,
    recommendedYawRad: z.number().default(0),
    lightmapHeadroom: z.number().positive().default(1.0),
    lightmapSpace: z.string().optional(),
    atlases: z.record(z.string(), z.string()),
    meshToAtlas: z.record(z.string(), z.number().int().nonnegative()),
    specularLights: z.array(SpecularLightSpecSchema).default([]),
    worldScale: z.number().positive().default(24.5),
    overheadCutawayY: z.number().positive().default(17.0),
    chairSpan: z.number().positive().default(1.68),
    chairNearLocalX: z.number().default(-0.868),
    chairFarLocalX: z.number().default(1.026),
    hero: RoomHeroConfigSchema.optional(),
  })
  .transform((raw) => ({
    ...raw,
    sceneName: raw.sceneName ?? raw.name ?? raw.id ?? "Baked Room",
    maxSeats: raw.maxSeats ?? raw.maxPlayers ?? 6,
    tableObject: raw.tableObject ?? raw.tableMeshName,
  }));
export type RoomManifest = z.infer<typeof RoomManifestSchema>;

/** One room entry exposed by a scene asset host's catalog.json. */
export const RoomCatalogEntrySchema = z.object({
  id: z.string().min(1),
  name: z.string().min(1),
  maxSeats: z.number().int().min(2).max(8).default(6),
  tableMode: z.enum(["native", "replaced"]).default("native"),
  manifestPath: z.string().min(1),
  dracoPath: z.string().optional(),
  texturesBasePath: z.string().optional(),
  tags: z.array(z.string()).optional(),
  thumbnailPath: z.string().optional(),
});
export type RoomCatalogEntry = z.infer<typeof RoomCatalogEntrySchema>;

/** Catalog listing all rooms hosted at a scene asset base URL. */
export const RoomCatalogSchema = z.object({
  version: z.number().int().positive().default(1),
  defaultRoomId: z.string().optional(),
  dracoPath: z.string().optional(),
  texturesBasePath: z.string().optional(),
  rooms: z.array(RoomCatalogEntrySchema),
});
export type RoomCatalog = z.infer<typeof RoomCatalogSchema>;

/** Zero-asset fallback room entry always available even with no room packs hosted. */
export const PROCEDURAL_FELT_CATALOG_ENTRY: RoomCatalogEntry = {
  id: PROCEDURAL_FELT_ROOM_ID,
  name: "Classic Felt Tabletop",
  maxSeats: 6,
  tableMode: "replaced",
  manifestPath: "",
};

/** Normalize a base URL and relative path without duplicate slashes. */
export function joinAssetUrl(baseUrl: string, relativePath: string): string {
  if (/^https?:\/\//i.test(relativePath) || relativePath.startsWith("/")) {
    return relativePath;
  }
  const cleanBase = baseUrl.replace(/\/+$/, "");
  const cleanRel = relativePath.replace(/^\/+/, "");
  return cleanBase ? `${cleanBase}/${cleanRel}` : `/${cleanRel}`;
}

/** Resolve the parent directory URL of a manifest URL for relative GLB/HDR loading. */
export function dirnameUrl(url: string): string {
  const clean = url.split("?")[0] ?? url;
  const idx = clean.lastIndexOf("/");
  return idx >= 0 ? clean.slice(0, idx) : "";
}

/**
 * Fetch and Zod-validate the room catalog at `assetBaseUrl/catalog.json`.
 * Never throws; returns a typed `SceneResult<RoomCatalog>`.
 */
export async function fetchRoomCatalog(
  assetBaseUrl: string,
  signal?: AbortSignal,
): Promise<SceneResult<RoomCatalog>> {
  const trimmed = assetBaseUrl.trim();
  if (!trimmed) {
    return {
      status: "success",
      data: {
        version: 1,
        defaultRoomId: PROCEDURAL_FELT_ROOM_ID,
        rooms: [PROCEDURAL_FELT_CATALOG_ENTRY],
      },
    };
  }
  const url = joinAssetUrl(trimmed, "catalog.json");
  try {
    const response = await fetch(url, {
      cache: "default",
      ...(signal ? { signal } : {}),
    });
    if (!response.ok) {
      return {
        status: "fail",
        reason: `Room catalog request failed (${response.status})`,
      };
    }
    const raw: unknown = await response.json();
    const parsed = RoomCatalogSchema.safeParse(raw);
    if (!parsed.success) {
      return {
        status: "fail",
        reason: `Invalid room catalog schema: ${parsed.error.issues[0]?.message ?? "malformed JSON"}`,
      };
    }
    const hasFallback = parsed.data.rooms.some(
      (room) => room.id === PROCEDURAL_FELT_ROOM_ID,
    );
    return {
      status: "success",
      data: {
        ...parsed.data,
        rooms: hasFallback
          ? parsed.data.rooms
          : [...parsed.data.rooms, PROCEDURAL_FELT_CATALOG_ENTRY],
      },
    };
  } catch (error: unknown) {
    const message =
      error instanceof Error ? error.message : "Unable to load room catalog";
    return { status: "fail", reason: message };
  }
}

/**
 * Fetch and Zod-validate a single room's `manifest.json`.
 * Never throws; returns a typed `SceneResult<RoomManifest>`.
 */
export async function fetchRoomManifest(
  manifestUrl: string,
  signal?: AbortSignal,
): Promise<SceneResult<RoomManifest>> {
  try {
    const response = await fetch(manifestUrl, {
      cache: "default",
      ...(signal ? { signal } : {}),
    });
    if (!response.ok) {
      return {
        status: "fail",
        reason: `Room manifest request failed (${response.status})`,
      };
    }
    const raw: unknown = await response.json();
    const parsed = RoomManifestSchema.safeParse(raw);
    if (!parsed.success) {
      return {
        status: "fail",
        reason: `Invalid room manifest schema: ${parsed.error.issues[0]?.message ?? "malformed JSON"}`,
      };
    }
    return { status: "success", data: parsed.data };
  } catch (error: unknown) {
    const message =
      error instanceof Error ? error.message : "Unable to load room manifest";
    return { status: "fail", reason: message };
  }
}
