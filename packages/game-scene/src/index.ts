export {
  CAMERA_ANGLE_OPTIONS,
  GRAPHICS_QUALITY_OPTIONS,
  parseCameraAngleMode,
  parseGraphicsQuality,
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
  type RoomCatalog,
  type RoomCatalogEntry,
  type RoomHeroConfig,
  type RoomManifest,
  type SceneResult,
  type SpecularLightSpec,
} from "./room-manifest";

export type { LoadedRoomInstance, LoadRoomOptions } from "./room-loader";

export {
  createNeopreneRubberNormalMap,
  createTabletopMicroDetailSet,
  type TabletopMicroDetailSet,
} from "./micro-detail-maps";

export type {
  BoardWipeVariant,
  ImpactSeam,
  SceneEffectEvent,
  TablePoint,
  VfxImpactTier,
} from "./vfx";
export {
  strikeDelay,
  strikeProfile,
  strikeSchedule,
  strikeTier,
  type StrikeProfile,
  type StrikeScheduleEntry,
  type StrikeTier,
} from "./combat-motion";

export {
  DEPARTURE_ACCENT,
  DEPARTURE_DURATION,
  DEPARTURE_SWEEP_SECONDS,
  departureSchedule,
  departureStagger,
  type DepartureKind,
  type DepartureTiming,
} from "./card-departure";

export type {
  TabletopDeckBoxColor,
  TabletopDiceStyle,
  TabletopDieSides,
  TabletopPropsOptions,
} from "./tabletop-props";

export type {
  LiveSceneSeatSeal,
  LiveSealGemAttachment,
  LiveSealPortraitCrop,
  SeatPlaymatWorldPose,
  SeatSealWorldAnchor,
} from "./seat-seals-3d";

export type { OpeningGrip } from "./opening-roll";

export {
  mountLiveMatchScene,
  type CameraEventCue,
  type LiveCameraSnapshot,
  type LiveCameraTuning,
  type LiveCardFallback,
  type LiveCardRim,
  type LiveDraggedCard,
  type LiveDepartureItem,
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
  parseHarnessScreenshotRequest,
  registerWindowSceneHarness,
  type HarnessScreenshotRequest,
  type HarnessViewState,
  type SceneHarnessBridge,
  type SceneHarnessObservation,
} from "./harness";

export {
  CARD_DIAGNOSTICS_WINDOW_KEY,
  getCardDiagnosticsSnapshot,
  getFoilStageDiagnostics,
  getLibraryBackDiagnostics,
  isCardDiagnosticsEnabled,
  registerLiveSceneDiagnostics,
  resetCardDiagnosticsCounters,
  resetFoilStageDiagnostics,
  resetLibraryBackDiagnostics,
  setCardDiagnosticsEnabled,
  type CardActorDiagnosticSnapshot,
  type CardDiagnosticsSnapshot,
  type FoilStageDiagnostics,
  type LibraryBackDiagnostics,
  type LiveSceneDiagnosticsProvider,
  type LiveSceneDiagnosticsSnapshot,
  type SpellwakeCardDiagnosticsBridge,
} from "./card-diagnostics";

export {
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

export { createDicePreview, type DicePreviewInput } from "./dice-preview";
export type { PlanarOutcome } from "./planar-die";
