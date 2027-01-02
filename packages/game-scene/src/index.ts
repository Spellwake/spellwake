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
export { projectedFacePoint, type ProjectedCorners } from "./projected-face";
export { usesFlame } from "./playable-rim";
export type { TableDiceRoll } from "./seat-dice";
export type { TablePetInteraction } from "./seat-pets";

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
  VfxDiagnosticsSnapshot,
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
  type LivePhysicalInspectionState,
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
  PHYSICAL_PILE_VISIBLE_SLOTS,
  PHYSICAL_PILE_WINDOW_HALF,
  clampPhysicalPileScroll,
  computePhysicalPileLayout,
  computePhysicalPileWindow,
  computePileEmergeStaggerSec,
  exposedPhysicalPileIndex,
  maxPhysicalPileScroll,
  physicalPileCenter,
  sanitizePhysicalPileCard,
  type LivePhysicalPileCard,
  type LivePhysicalPileKind,
  type LivePhysicalPileState,
  type PhysicalPileLayout,
  type PhysicalPileSlotPose,
} from "./physical-pile-fan";

export {
  PHYSICAL_CASTING_Z_OFFSET,
  PHYSICAL_STACK_HOVER_Z_OFFSET,
  PHYSICAL_STACK_INSPECT_Z_OFFSET,
  PHYSICAL_STACK_Z_MAX,
  PHYSICAL_STACK_Z_MIN,
  areCastingAndStackDistinct,
  clampPhysicalStackScroll,
  computePhysicalStackLayout,
  maxPhysicalStackScroll,
  type LivePhysicalCastingCard,
  type LivePhysicalStackItem,
  type LivePhysicalStackItemKind,
  type LivePhysicalStackState,
  type PhysicalStackLayout,
  type PhysicalStackSlotPose,
} from "./physical-casting-stack";

export {
  MovementLifecycleBus,
  computeBatchStaggerSec,
  computeCombatPostureOffset,
  planAuthoritativeJourneys,
  type LiveCombatAttackerEntry,
  type LiveCombatBlockerEntry,
  type LiveCombatState,
  type LiveMovementContinuityMode,
  type LiveMovementEndpoint,
  type LiveMovementEvent,
  type LiveMovementFrame,
  type LiveMovementZone,
  type PlannedMovementFrame,
  type PlannedZoneJourney,
  type PlannedZoneJourneyKind,
} from "./physical-zone-travel";

export {
  PHYSICAL_DECISION_DRAG_Z,
  PHYSICAL_DECISION_HOVER_Z,
  PHYSICAL_DECISION_Z_BASE,
  PHYSICAL_DECISION_Z_STEP,
  PHYSICAL_OPENING_DRAG_Z,
  PHYSICAL_OPENING_HOVER_Z,
  PHYSICAL_OPENING_Z_BASE,
  PHYSICAL_OPENING_Z_STEP,
  computeDecisionTrayLayout,
  computeOpeningHandLayout,
  resolveDecisionDropTarget,
  type LivePhysicalDecisionCard,
  type LivePhysicalDecisionDrag,
  type LivePhysicalDecisionTrayBounds,
  type LivePhysicalDecisionTrayState,
  type LivePhysicalDecisionZone,
  type LivePhysicalOpeningHandCard,
  type LivePhysicalOpeningHandDrag,
  type LivePhysicalOpeningHandState,
  type PhysicalDecisionSlotPose,
  type PhysicalDecisionTrayLayout,
  type PhysicalDecisionZoneRect,
  type PhysicalOpeningHandLayout,
  type PhysicalOpeningSlotPose,
} from "./physical-opening-decision";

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
  type CardTravelDiagnosticEvent,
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
  renderCosmeticSleeveTileBitmap3D,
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

export {
  createDicePreview,
  type DicePreviewInput,
  type DicePreviewPiece,
} from "./dice-preview";
export type { PlanarOutcome } from "./planar-die";

export {
  CARD_MOTION_PROFILES,
  CardActorPool,
  CardInteractionController,
  INPUT_PRIORITY_LEVELS,
  MAX_BATCH_DEPARTURE_VFX,
  MAX_BATCH_DEPARTURE_VOICES,
  MAX_DRAW_POLYPHONY,
  MAX_ENTER_POLYPHONY,
  MAX_STRIKE_POLYPHONY,
  MAX_TAP_POLYPHONY,
  MovementLifecycleFxCoordinator,
  applyPoseToObject,
  cloneCardPose,
  cloneCardVelocity,
  computeForegroundPlanePose,
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  computeWorldMatrixForSpacePose,
  copyCardPose,
  copyCardVelocity,
  createCardDragGripState,
  createCardPose,
  createCardSpaceRig,
  createZeroVelocity,
  getSpaceRoot,
  maxMatrixElementDelta,
  normalizeCardPointer,
  readPoseFromObject,
  reparentCardPreservingWorldPose,
  resolveCardCursor,
  resolveInputPriority,
  springOmegaForProfile,
  stepCriticallyDampedSpringScalar,
  stepCriticallyDampedSpringVec3,
  transferPoseBetweenSpaces,
  transferPoseWithMatrices,
  updateCardDragGrip,
  type CardActiveFace,
  type CardActorPoolMetrics,
  type CardActorPoolOptions,
  type CardCoordinateSpace,
  type CardCursorKind,
  type CardCursorState,
  type CardDragGripState,
  type CardDragReleaseResult,
  type CardDragUpdateResult,
  type CardInputEventKind,
  type CardMotionProfile,
  type CardMotionProfileKey,
  type CardPose,
  type CardPoseInput,
  type CardRectLike,
  type CardSpaceRig,
  type CardSpaceRoots,
  type CardTiltMode,
  type CardTiltOptions,
  type CardVelocity,
  type CreateCardSpaceRigOptions,
  type CriticallyDampedSpringOptions,
  type CriticallyDampedSpringStepResult,
  type InputArbitrationDecision,
  type InputArbitrationState,
  type InputPriorityLevel,
  type LifecycleAudioCue,
  type LifecycleAudioListener,
  type LifecycleCameraImpulseSink,
  type LifecycleFxConfig,
  type LifecycleFxSource,
  type LifecycleVfxSink,
  type MatrixTransferInput,
  type MovementLifecycleEvent,
  type MovementLifecycleFxOptions,
  type MovementLifecycleImpactSeam,
  type MovementLifecycleListener,
  type MovementLifecycleMetadata,
  type MovementLifecyclePhase,
  type MovementLifecycleVelocitySnapshot,
  type NormalizedCardPointer,
  type PhysicalCardTiltPose,
  type PhysicalFlipPose,
  type PointerTargetKind,
  type PoolableCardActor,
  type SpaceTransferOptions,
  type SpaceTransferResult,
  type VisualCardId,
} from "./physical-card";
