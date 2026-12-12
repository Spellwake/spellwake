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

export {
  dirnameUrl,
  fetchRoomCatalog,
  fetchRoomManifest,
  joinAssetUrl,
  PROCEDURAL_FELT_CATALOG_ENTRY,
  PROCEDURAL_FELT_ROOM_ID,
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
  createFeltWeaveNormalMap,
  createMatteSleeveMicroMaps,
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
  type LiveTargetingFocus,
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
  mountCosmeticDice3D,
  paintCosmeticDice2D,
  renderCosmeticDiceTile3D,
  resolveDice3DSpec,
  type BuildDice3DAssemblyOptions,
  type BuiltDice3DAssembly,
  type CosmeticDice3DHandle,
  type CosmeticDice3DSpec,
  type Dice3DArchetype,
  type Dice3DCategory,
  type Dice3DEmblemKind,
  type MountCosmeticDice3DOptions,
} from "./cosmetic-dice-3d";

export { petForId, type PetSpec } from "./pets";
