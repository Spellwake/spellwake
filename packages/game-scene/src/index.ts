export {
  CAMERA_ANGLE_OPTIONS,
  CameraAngleModeSchema,
  GRAPHICS_QUALITY_OPTIONS,
  GraphicsQualitySchema,
  parseCameraAngleMode,
  parseGraphicsQuality,
  RenderLightingModeSchema,
  resolveGraphicsProfile,
  type CameraAngleMode,
  type GraphicsProfile,
  type GraphicsQuality,
  type RenderLightingMode,
  type SceneMetrics,
} from "./graphics";
export { tableInk } from "./table-ink";
export { usesFlame } from "./playable-rim";

export {
  dirnameUrl,
  fetchRoomCatalog,
  fetchRoomManifest,
  joinAssetUrl,
  RoomCatalogEntrySchema,
  RoomCatalogSchema,
  RoomHeroConfigSchema,
  RoomManifestSchema,
  SpecularLightSpecSchema,
  type RoomCatalog,
  type RoomCatalogEntry,
  type RoomHeroConfig,
  type RoomManifest,
  type SceneResult,
  type SpecularLightSpec,
} from "./room-manifest";

export {
  loadBakedRoom,
  type LoadedRoomInstance,
  type LoadRoomOptions,
} from "./room-loader";

export {
  createDeckStackEdgeNormalMap,
  createNeopreneRubberNormalMap,
  createTabletopMicroDetailSet,
  type TabletopMicroDetailSet,
} from "./micro-detail-maps";

export {
  SceneVfxManager,
  type SceneEffectEvent,
  type TablePoint,
  type VfxImpactTier,
} from "./vfx";

export {
  TabletopPropsRig,
  type TabletopDeckBoxColor,
  type TabletopDiceStyle,
  type TabletopDieSides,
  type TabletopPropsOptions,
} from "./tabletop-props";

export {
  SeatSeals3DRig,
  type LiveSceneSeatSeal,
  type LiveSealGemAttachment,
  type LiveSealPortraitCrop,
  type SeatPlaymatWorldPose,
  type SeatSealWorldAnchor,
} from "./seat-seals-3d";

export type { OpeningGrip } from "./opening-roll";

export {
  cardTargetQuaternion,
  mountLiveMatchScene,
  stageToHandLocal,
  stageToTableWorld,
  tableCameraDistance,
  type CameraEventCue,
  type LiveCameraSnapshot,
  type LiveCameraTuning,
  type LiveCardFallback,
  type LiveCardRim,
  type LiveDraggedCard,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type LiveMatchSceneOptions,
  type LiveMatchSceneState,
  type LiveSceneCard,
  type LiveScenePlaymat,
  type ProjectedCardRect,
  type RoomMountRequest,
  type SceneScreenshotOptions,
  type SceneScreenshotResult,
} from "./live-match-scene";

export {
  compactFan,
  compactFanSpan,
  foldedFan,
  type FanPose,
  type FoldedFanPose,
} from "./folded-fan";

export {
  HarnessScreenshotRequestSchema,
  parseHarnessScreenshotRequest,
  readWindowSceneHarness,
  registerWindowSceneHarness,
  type HarnessScreenshotRequest,
  type HarnessViewState,
  type SceneHarnessBridge,
  type SceneHarnessObservation,
} from "./harness";

export {
  PATREON_SLEEVE_CONFIGS,
  PREMIUM_SLEEVE_CONFIGS,
  isPatreonTierSlug,
  mountCosmeticSleeve3D,
  paintCosmeticSleeve2D,
  renderCosmeticSleeveTile3D,
  sleeveFilmKind,
  sleevePigment,
  type CardBack3DStyle,
  type CosmeticSleeve3DHandle,
  type CosmeticSleeve3DSpec,
  type MountCosmeticSleeve3DOptions,
  type PaintCosmeticSleeve2DOptions,
  type PatreonSleeveMaterialConfig,
  type PatreonTierSlug,
  type PremiumSleeveSlug,
  type Sleeve3DCameraPreset,
  type Sleeve3DFinishKind,
} from "./cosmetic-sleeve-3d";

export {
  ALL_COSMETIC_DICE_3D_SPECS,
  STORE_DICE_CANONICAL_IDS,
  buildDice3DAssembly,
  createCosmeticDiceTileSubject,
  createBeveledD20Geometry,
  createBeveledD6Geometry,
  createDoubleSidedCoinGeometry,
  dieLanding,
  type DieSides,
  resolveDice3DSpec,
  type BuildDice3DAssemblyOptions,
  type BuiltDice3DAssembly,
  type CosmeticDice3DSpec,
  type Dice3DArchetype,
  type Dice3DCategory,
  type Dice3DEmblemKind,
} from "./cosmetic-dice-3d";

export { petForId, type PetSpec } from "./pets";

export {createDicePreview,type DicePreviewInput} from "./dice-preview";
export { createPlanarDie, mountPlanarDie, type PlanarOutcome } from "./planar-die";
