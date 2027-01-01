import { loadSleeveFilm, type SleeveFilm, type SleeveFilmKind } from "spellwake-renderer-benchmark/sleeve-film";
import { isCardBackPrint } from "./card-back-prints";
import { TableAtmosphere } from "./table-atmosphere";
import { CardLayers } from "./card-layers";
import { OpeningRoll, type OpeningDie, type OpeningGesture, type OpeningGrip } from "./opening-roll";
import { playmatDataMaps } from "./playmat-data-maps";
import { drainUploads, hasPendingPrograms, preparePrograms, prepareSurfaces } from "./first-table-frame";
import {
  edgeClearance,
  recoilPose,
  strikeContactSeconds,
  strikePose,
  strikeSchedule,
  strikeTotalSeconds,
  thumpOffset,
  type StrikeProfile,
} from "./combat-motion";
import { HAND_LIFT_SECONDS, handLiftAlpha, handPreviewWidth, handPreviewY } from "./hand-preview";
import { tableShadowUpdates } from "./table-shadows";
import { ROOM_SCALE } from "./room-table";
import { loadWick } from "./wick";
import { seatPets } from "./seat-pets";
import { seatDice } from "./seat-dice";
import { alignedRowDepth, alignPileBases, type PileRow, dragTable, frameTable, planGlide, sampleGlide, tablePoint, type CameraDrag, type Glide, type TablePose } from "./table-camera";
/**
 * Live Three.js 3D match tabletop & baked room renderer connected to accepted PlayerSnapshot layouts.
 *
 * Supports hot-swappable Cycles Hybrid Lightmap 3D rooms, 4-tier Graphics Quality presets,
 * developer Free-Look camera inspection, pooled gameplay VFX, and on-demand seat-perspective
 * screenshot capture without permanent `preserveDrawingBuffer` GPU overhead.
 */
import * as THREE from "three";
import { attachTableFoil, type TablePrint } from "@spellwake/booster-pack/table-foil";
import {
  cleanThreeTextureCorners,
} from "@spellwake/stage-3d";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { advanceFlame, cardLight, createLightGeometry, usesFlame } from "./playable-rim";
import {
  isCardDiagnosticsEnabled,
  registerLiveSceneDiagnostics,
  type CardActorDiagnosticSnapshot,
  type CardTravelDiagnosticEvent,
  type LiveSceneDiagnosticsSnapshot,
} from "./card-diagnostics";
import { CardActorPool } from "./physical-card/actor-pool";
import {
  createCardPose,
  createCardSpaceRig,
  reparentCardPreservingWorldPose,
  transferPoseBetweenSpaces,
  type CardCoordinateSpace,
  type CardSpaceRig,
} from "./physical-card/coordinate-spaces";
import {
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  createCardDragGripState,
  updateCardDragGrip,
  type CardDragGripState,
} from "./physical-card/interaction-controller";
import {
  CARD_MOTION_PROFILES,
  springOmegaForProfile,
  stepCriticallyDampedSpringVec3,
  type MovementLifecycleListener,
  type MovementLifecycleMetadata,
  type MovementLifecyclePhase,
} from "./physical-card/motion-engine";
import {
  MovementLifecycleFxCoordinator,
  type LifecycleAudioListener,
} from "./physical-card/lifecycle-fx";
import {
  MovementLifecycleBus,
  computeCombatPostureOffset,
  planAuthoritativeJourneys,
  type LiveCombatState,
  type LiveMovementEndpoint,
  type LiveMovementFrame,
} from "./physical-zone-travel";
import {
  computeDecisionTrayLayout,
  decisionTrayMotion,
  computeOpeningHandLayout,
  type LivePhysicalDecisionCard,
  type LivePhysicalDecisionDrag,
  type LivePhysicalDecisionTrayState,
  type LivePhysicalOpeningHandCard,
  type LivePhysicalOpeningHandDrag,
  type LivePhysicalOpeningHandState,
  type PhysicalDecisionSlotPose,
  type PhysicalOpeningSlotPose,
} from "./physical-opening-decision";
import {
  clampPhysicalPileScroll,
  computePhysicalPileLayout,
  computePileEmergeStaggerSec,
  sanitizePhysicalPileCard,
  type LivePhysicalPileCard,
  type LivePhysicalPileKind,
  type LivePhysicalPileState,
  type PhysicalPileSlotPose,
} from "./physical-pile-fan";
import {
  PHYSICAL_CASTING_Z_OFFSET,
  PHYSICAL_STACK_INSPECT_Z_OFFSET,
  clampPhysicalStackScroll,
  computePhysicalStackLayout,
  type LivePhysicalCastingCard,
  type LivePhysicalStackItem,
  type LivePhysicalStackState,
  type PhysicalStackSlotPose,
} from "./physical-casting-stack";
import { createExileMarker, LIP_X, LIP_Y } from "./exile-marker";
import {
  CARD_HEIGHT,
  CARD_THICKNESS_SCALE,
  CARD_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createDeckStackBandGeometry,
  createMappedFaceGeometry,
  createRimGeometry,
  createSoftSleeveGeometries,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "spellwake-renderer-benchmark/card-geometry";
import {
  createPlaymatBackingMaterial,
  createPlaymatGeometry,
  type PlaymatGeometry,
} from "spellwake-renderer-benchmark/playmat-geometry";
import { createSceneLifecycle } from "spellwake-renderer-benchmark/scene-lifecycle";
import {
  attachPlaymatFinish,
  positionPlaymatLibrary,
  type PlaymatFinish,
  bakedPlaymatMaterial,
  createPlaymatThreeTexture,
  resolvePlaymat,
  resolvePlaymatPbrProfile,
  type PlaymatEdgeStyle,
  type PlaymatPbrEdgeFamily,
  type PlaymatPbrProfile,
  type PlaymatPbrSurfaceFamily,
} from "spellwake-renderer-benchmark/playmats";
import type { PlaymatEffectSelection } from "spellwake-renderer-benchmark/playmat-effects";
import {
  cardWearTierSpec,
  createCardWearProfile,
  applyWear,
  configureWearMap,
  createWearCardGeometry,
  createNestedSleeveStackPlate,
  createSleeveWearProfile,
  filmWear,
  createWornSleeveGeometries,
  normalizeWearSeed,
  paperWear,
  wearMapUrl,
  sleeveWearTierSpec,
  type WearStock,
  type WearSurface,
  type WearEffectSelection,
} from "spellwake-renderer-benchmark/wear-effects";
import {
  resolveGraphicsProfile,
  type CameraAngleMode,
  type GraphicsQuality,
  type RenderLightingMode,
  type SceneMetrics,
} from "./graphics";
import {
  dirnameUrl,
  joinAssetUrl,
  type SceneResult,
} from "./room-manifest";
import { loadBakedRoom, type LoadedRoomInstance } from "./room-loader";
import { ISLAND_HORIZON } from "./room-effects";
import { createTabletopMicroDetailSet } from "./micro-detail-maps";
import { SceneVfxManager, type ImpactSeam, type SceneEffectEvent, type VfxImpactTier } from "./vfx";
import {
  CardDepartures,
  DEPARTURE_ACCENT,
  departureSchedule,
  type DepartureGlide,
  type DepartureKind,
  type DepartureSheet,
  type DepartureTiming,
} from "./card-departure";
import {
  PATREON_SLEEVE_CONFIGS,
  PREMIUM_SLEEVE_CONFIGS,
  applyCardBackPrint,
  applyCollectorPbr,
  createSeamlessRigidToploaderGroup,
  isPatreonTierSlug,
  applyOpaqueSleeve,
  applyPatreonPrint,
  applyMidnightPrint,
  sleeveFilmKind,
  paintCosmeticSleeve2D,
  type CosmeticSleeve3DSpec,
} from "./cosmetic-sleeve-3d";
import { specialtyFinish, specialtyMaterial } from "./specialty-sleeve";
import { d6HalfSize } from "./table-dice-layout";
import { tablePlanarDie, type PlanarOutcome } from "./planar-die";
import {
  TabletopPropsRig,
  type TabletopDeckBoxColor,
  type TabletopDiceStyle,
} from "./tabletop-props";
import {
  seatLanes,
  SeatSeals3DRig,
  type LiveSceneSeatSeal,
  type LiveSealGemAttachment,
  type SeatPlaymatWorldPose,
} from "./seat-seals-3d";

export type LiveCardRim =
  | "playable"
  | "offered"
  | "teal"
  | "eligible"
  | "command"
  | "exile"
  | "copper"
  | "ivory"
  | "gold";

export type LiveCardFallback = {
  name: string;
  typeLine?: string | undefined;
  rulesText?: string | undefined;
  stats?: string | undefined;
};

export type LiveSceneCard = {
  /** The travelling inspection face temporarily owns this actor’s slot. */
  inspecting?: boolean;
  /** Current view's handle, also used for projection and hit testing. */
  key: string;
  /** Viewer-safe presentation VisualCardId from MovementReconciler (survives handle rotations). */
  visualId?: string | undefined;
  /** Last painted bounds of a resolving spell or a land released over the table. */
  arrival?: { x: number; y: number; width?: number } | undefined;
  kind: "card" | "back" | "library" | "graveyard" | "exile";
  /** Only compress the local depth of cards in crowded battlefield rows. */
  thickness?: number | undefined;
  /** Group the library, graveyard and exile by their shared physical baseline. */
  pileSeatId?: string | undefined;
  /** Back-row permanents share the library's projected centerline. */
  rearRow?: boolean | undefined;
  zone: "battlefield" | "hand" | "pile";
  /** Center X in stage CSS pixels from left. */
  x: number;
  /** Center Y in stage CSS pixels from top. */
  y: number;
  /** Target width in stage CSS pixels. */
  width: number;
  /** Clockwise rotation in degrees (90 for tapped, small lean for hand fan). */
  rotateDeg: number;
  /** Monotonic layering index for overlapping cards. */
  order: number;
  /** Pile depth for 3D library/graveyard stacks. */
  count?: number | undefined;
  /** A projected pile can have a hidden top face independent of its size. */
  faceDown?: boolean | undefined;
  /** The accepted deck travels with the owner even after control changes. */
  deck?: {
    sleeve: CosmeticSleeve3DSpec | null;
    back: CosmeticSleeve3DSpec | null;
    /** The actual print beneath a torn opaque sleeve. */
    printedBack?: CosmeticSleeve3DSpec | null | undefined;
    finish: "matte" | "smooth";
    viewer: boolean;
    cardEffect?: WearEffectSelection | undefined;
    sleeveEffect?: WearEffectSelection | undefined;
  } | undefined;
  /** Dynamic card face image URL from catalogue/Scryfall, loaded on demand. */
  faceUrl?: string | undefined;
  /** Optional reverse face URL for double-faced cards (enables physical 180° 3D flip during inspection). */
  backFaceUrl?: string | undefined;
  /** Optional authorized known face URL for viewer-owned face-down permanents when physically inspected. */
  inspectFaceUrl?: string | undefined;
  /** Optional translucent Scryfall reminder-token image layered over a face-down card back (e.g. Manifest / Morph / Disguise). */
  faceDownOverlayUrl?: string | undefined;
  /** Text fallback when faceUrl is absent or unavailable. */
  fallback?: LiveCardFallback | undefined;
  /** Active interaction highlight rim rendered directly in 3D (marks, offered, playable). */
  rim?: LiveCardRim | null | undefined;
  /** Default non-mana activatable rim overridden by gold payment preview on hover. */
  activatableRim?: LiveCardRim | null | undefined;
  /** Optional rim activated only while this card is hovered (avoids full scene rebuilds on hover). */
  hoverRim?: LiveCardRim | null | undefined;
  /** Optional mana-source keys highlighted gold while this card is hovered or dragged. */
  hoverPaySources?: readonly string[] | undefined;
  /** Folded copy keys represented by a land stack so hover payment preview highlights the stack. */
  foldedKeys?: readonly string[] | undefined;
  /** Landscape card face (e.g. planar cards) held at 90° during foreground inspection. */
  landscape?: boolean | undefined;
  /** A persistent zone glow, independent of whether the player may act. */
  sourceZone?: "command" | "exile" | undefined;
  /** Treatment of the actual visible printing, independent of card type. */
  print?: TablePrint | undefined;
  /** Optional authoritative color hex for restrained tabletop VFX & audio. */
  colorHex?: number | undefined;
  /** True when the card is a non-creature land (soft tabletop placement contact). */
  isLand?: boolean | undefined;
  /** True when the card is a permanent on or entering the battlefield. */
  isPermanent?: boolean | undefined;
  /** Impact tier for restrained enter/departure VFX & audio scaling. */
  impactTier?: VfxImpactTier | undefined;
  /** True when owned/controlled by the local viewer seat. */
  isViewer?: boolean | undefined;
};

export type LivePhysicalInspectionState = {
  /** Key of the existing 3D card actor lifted into Foreground inspection space. */
  key: string;
  /** True when the player flipped a double-faced card to inspect its reverse face. */
  flipped: boolean;
  /** Horizontal pixel shift (leftward) to leave room for the side action panel on wide screens. */
  shiftLeftPx: number;
  /** Vertical pixel shift (upward) to leave room for stacked controls on narrow screens. */
  shiftUpPx: number;
  /** Target inspected card width in stage CSS pixels. */
  targetWidthPx: number;
};

export type LiveScenePlaymat = {
  seatId: string;
  diceId?: string | undefined;
  /** Omitted by legacy views. Null explicitly selects the standard seat mat. */
  playmatId?: string | null | undefined;
  /** Optional per-seat playmat effect (overrides viewer default when supplied). */
  playmatEffect?: PlaymatEffectSelection | undefined;
  /** Center X in stage CSS pixels. */
  x: number;
  /** Center Y in stage CSS pixels. */
  y: number;
  width: number;
  height: number;
  isViewer: boolean;
  seatIndex: number;
};

export type LiveDraggedCard = {
  key: string;
  /** Live pointer X in stage CSS pixels. */
  x: number;
  /** Live pointer Y in stage CSS pixels. */
  y: number;
  /** Pointer grab offset from card center in stage CSS pixels (preserves grip point). */
  gripOffsetX?: number | undefined;
  gripOffsetY?: number | undefined;
  /** Smoothed horizontal drag velocity in px/frame for tactile card tilt. */
  velocityX: number;
  /** Smoothed vertical drag velocity in px/frame. */
  velocityY?: number | undefined;
  /** True once dragged past the play/cast threshold over the battlefield. */
  overPlayZone: boolean;
};

export type CameraEventCue =
  | "idle"
  | "mulligan"
  | "casting"
  | "stack"
  | "combat-attackers"
  | "combat-blockers"
  | "damage"
  | "inspect"
  | "victory"
  | "defeat";

export type LiveCameraTuning = {
  pitchOffsetRad?: number | undefined;
  distScaleMult?: number | undefined;
  fovDeg?: number | undefined;
  lookXOffset?: number | undefined;
  lookZOffset?: number | undefined;
};

export type LiveCameraSnapshot = {
  pitchDeg: number;
  distScale: number;
  fovDeg: number;
  lookX: number;
  lookZ: number;
  cue: CameraEventCue;
  angleMode: CameraAngleMode;
  freeLook: boolean;
};

export type LiveMatchCosmeticsUpdate = {
  backSpec?: CosmeticSleeve3DSpec | null | undefined;
  sleeveFinish?: "matte" | "smooth" | undefined;
  sleeveSpec?: CosmeticSleeve3DSpec | null | undefined;
  playmatId?: string | null | undefined;
  playmatEffect?: PlaymatEffectSelection | undefined;
  playmatAssetBaseUrl?: string | undefined;
  deckBoxColors?: readonly TabletopDeckBoxColor[] | undefined;
  diceStyle?: TabletopDiceStyle | undefined;
};

export type LiveMatchSceneState = {
  planarDie?: {
    x: number; y: number; key: string;
    outcome: PlanarOutcome | null; index: number;
  } | undefined;
  stage: { width: number; height: number };
  tilted: boolean;
  cards: readonly LiveSceneCard[];
  /** Physical 3D playmat bounds on the tabletop aligned with each visible seat. */
  playmats?: readonly LiveScenePlaymat[] | undefined;
  /** View the same room from a seat on the other side of the table. */
  roomReversed?: boolean | undefined;
  /** Physical 3D portrait seals resting on the tabletop for each player seat. */
  seatSeals?: readonly LiveSceneSeatSeal[] | undefined;
  seatPets?: ReadonlyMap<string, string> | undefined;
  /** The seat whose physical playmat the camera pans/zooms onto (null in whole-table overview). */
  focusedSeatId?: string | null | undefined;
  /** Include opponents in the tilted home view before the first local play. */
  openingFrame?: boolean;
  /** Currently grabbed hand card tracking the pointer in real time. */
  draggedCard?: LiveDraggedCard | null | undefined;
  /** Explicit drag of the board in CSS pixels. Hovering never moves the camera. */
  cameraDrag?: CameraDrag | null | undefined;
  /** Reserved HUD and hand space in stage CSS pixels. */
  clearTop?: number | undefined;
  clearBottom?: number | undefined;
  /** Space occupied by the action rail beside the local hand. */
  handRightInset?: number | undefined;
  handBottomInset?: number | undefined;
  /** Shorter, lower flight when holding a seat button to peek. */
  quickCamera?: boolean | undefined;
  /** Active gameplay event cue for camera choreography. */
  cameraCue?: CameraEventCue | undefined;
  /** Optional DEV-mode live camera framing overrides. */
  cameraTuning?: LiveCameraTuning | null | undefined;
  hoveredKey: string | null;
  /** Active physical 3D foreground inspection state for an existing tabletop or pile actor. */
  inspection?: LivePhysicalInspectionState | null | undefined;
  /** Active physical 3D pile fan expansion (graveyard, exile, or library). */
  pile?: LivePhysicalPileState | null | undefined;
  /** Active physical 3D spell/ability card currently in Foreground Casting space. */
  casting?: LivePhysicalCastingCard | null | undefined;
  /** Active physical 3D spell/ability stack in Foreground Stack space. */
  stack?: LivePhysicalStackState | null | undefined;
  /** Authoritative Phase 1 movement continuity frame for zone travel & resolution. */
  movementFrame?: LiveMovementFrame | null | undefined;
  /** Active combat attacker/blocker choreography state. */
  combat?: LiveCombatState | null | undefined;
  /** Active physical 3D opening hand / London mulligan / companion reveal in Foreground space. */
  openingHand?: LivePhysicalOpeningHandState | null | undefined;
  /** Active physical 3D decision card tray (Scry, Surveil, Ordering, Search, Partition, etc.). */
  decisionTray?: LivePhysicalDecisionTrayState | null | undefined;
  reducedMotion: boolean;
  /** Spike Fast Mode: trims card travel, camera transitions, and VFX durations. */
  fastMode?: boolean | undefined;
  /** Total active seats at the table (aligns dynamic 3D room chairs cleanly). */
  seatCount?: number | undefined;
  /** Player-selected graphics preset (defaults to high). */
  graphicsQuality?: GraphicsQuality | undefined;
  /** Player-selected camera angle preset (classic overhead-tilt vs deeper room view). */
  cameraAngle?: CameraAngleMode | undefined;
  /** Non-prod developer option: unlock 3D OrbitControls free-look camera. */
  freeLook?: boolean | undefined;
  /** Non-prod developer option: compare Cycles baked lightmaps vs raw GLB lighting. */
  lightingMode?: RenderLightingMode | undefined;
};

export type ProjectedCardRect = {
  left: number;
  top: number;
  width: number;
  height: number;
  centerX: number;
  centerY: number;
  /** Projected printed bottom-right P/T anchor in stage CSS pixels. */
  brX?: number | undefined;
  brY?: number | undefined;
  /** Screen-space card bottom-edge rotation in degrees (0° upright, +90° tapped CW). */
  angleDeg?: number | undefined;
};

/** Options for synchronous on-demand screenshot capture (for bots or QA). */
export type SceneScreenshotOptions = {
  format?: "image/png" | "image/webp" | "image/jpeg" | undefined;
  quality?: number | undefined;
  maxWidth?: number | undefined;
  /** Optional temporary pitch override during the capture pass (restored immediately). */
  tiltedOverride?: boolean | undefined;
};

export type SceneScreenshotResult = {
  dataUrl: string;
  mimeType: string;
  width: number;
  height: number;
  capturedAt: string;
};

export type RoomMountRequest = {
  roomId: string;
  manifestUrl: string;
  dracoPath?: string | undefined;
  texturesBaseUrl?: string | undefined;
};

export type LiveMatchSceneOptions = {
  /** For hosts with a required room, skip the disposable studio preview. */
  waitForRoom?: boolean;
  magicBackUrl: string;
  backSpec: CosmeticSleeve3DSpec | null;
  /** Optional equipped Card Effect (defaults to Near Mint / bypassed). */
  cardEffect?: WearEffectSelection | undefined;
  /** Optional equipped Sleeve Effect (defaults to Near Mint / bypassed). */
  sleeveEffect?: WearEffectSelection | undefined;
  /** Physical sleeve surface finish: "matte" applies pebbled micro-detail; "smooth" keeps glossy/smooth sleeves grain-free. Defaults to "matte". */
  sleeveFinish?: "matte" | "smooth" | undefined;
  /** Optional locked 3D cosmetic sleeve spec for procedural/flat-texture tabletop rendering. */
  sleeveSpec?: CosmeticSleeve3DSpec | null | undefined;
  /** Optional equipped Playmat ID, slug, or asset ref (null/undefined = bare tabletop). */
  playmatId?: string | null | undefined;
  /** Optional equipped Playmat Effect (Clean = zero overhead / bypassed). */
  playmatEffect?: PlaymatEffectSelection | undefined;
  /** Base URL prefix where raster playmat artwork (`playmats/<slug>.webp`) and 3D props live. */
  playmatAssetBaseUrl?: string | undefined;
  /** Optional mana colors for the viewer's unified 3D leather deck box. */
  deckBoxColors?: readonly TabletopDeckBoxColor[] | undefined;
  /** Optional dice/coin tabletop style. */
  diceStyle?: TabletopDiceStyle | undefined;
  /** Base URL serving the 27 locked 3D portrait seal GLBs (`<sealId>.glb`). */
  sealGlbBaseUrl?: string | undefined;
  /** Optional gemstone overlay builder (`buildSealGemOverlays` from `@spellwake/rank-emblem`). */
  buildSealGems?:
    | ((sealId: string) => LiveSealGemAttachment | null)
    | undefined;
  /** Emitted whenever rendered 3D card screen projections change. */
  onProject?: (rects: ReadonlyMap<string, ProjectedCardRect>) => void;
  /** Emitted once active seat playmat artwork textures have finished decoding and painting. */
  onPlaymatsReady?: () => void;
  /** Emitted as the 3D room bundle loads (0..1) for the match loading screen progress bar. */
  onLoadProgress?: (fraction: number) => void;
  /** Optional live performance telemetry callback (typically enabled in dev perf HUD). */
  onMetrics?: (metrics: SceneMetrics) => void;
  /** Optional abort signal bound to host lifecycle. */
  signal?: AbortSignal;
};

export type LiveDepartureItem = {
  /** Scene card key (object handle) that just left the battlefield. */
  key: string;
  kind: DepartureKind;
  /** Owner seat: the hand or library the card returns to. */
  seatId?: string | undefined;
};

export type LiveMatchSceneHandle = {
  update(state: LiveMatchSceneState): void;
  /** Hot-swap equipped cosmetics (sleeves, playmats, effects, deck box, dice) without tearing down WebGL. */
  setCosmetics(next: LiveMatchCosmeticsUpdate): void;
  setRoom(request: RoomMountRequest): Promise<SceneResult<{ roomId: string }>>;
  triggerEffect(event: SceneEffectEvent): boolean;
  /** Prepare equipped d20s, supply a callback to play, or pass null to clear.
   * A callback on clear runs after the camera reaches the gameplay layout. */
  setOpeningRoll(dice: readonly OpeningDie[] | null, onSettled?: () => void,
    onReady?: (grip: OpeningGrip) => void, onDeal?: () => void,
    onToss?: (contact: number, settle: number) => void): void;
  openingGesture(gesture: OpeningGesture): boolean;
  /** Roll the real 3D polyhedral d20 seated beside the viewer's playmat. */
  rollDice(seedValue?: number): number;
  /** Roll any die from the player's equipped 3D polyhedral set (d4, d6, d8, d10, d12, d20). */
  rollDie(sides: 4 | 6 | 8 | 10 | 12 | 20, seedValue?: number): number;
  /** Flip the real 3D milled d2 coin seated beside the viewer's playmat. */
  flipCoin(forced?: "heads" | "tails"): "heads" | "tails";
  /** Inspect current camera framing state (used by DEV camera inspector). */
  getCameraState(): LiveCameraSnapshot;
  /** Pick a playmat at a stage-local CSS coordinate using the rendered pose. */
  seatAt(x: number, y: number): string | null;
  /** Update live normalized pointer coordinates `[-1, 1]` for physical 3D inspection tilt without React re-renders. */
  setInspectionPointer(nx: number, ny: number): void;
  /** Update normalized cursor hover tilt `[-1, 1]` for an in-game tabletop 3D seat badge without React re-renders. */
  setSeatSealHover(
    seatId: string,
    tilt: { readonly x: number; readonly y: number } | null,
  ): void;
  /** Continuously scrub the active physical 3D pile fan without rebuilding the tabletop scene. */
  setPileScroll(scrollPosition: number): void;
  /** Update the hovered card index inside the active physical 3D pile fan without rebuilding the scene. */
  setPileHover(index: number | null): void;
  /** Update the hovered stack item handle in the physical 3D stack without rebuilding the scene. */
  setStackHover(stackHandle: string | null): void;
  /** Update the scroll offset of a tall physical 3D stack without rebuilding the scene. */
  setStackScroll(scrollOffset: number): void;
  /** Subscribe to all typed card movement lifecycle hooks (`pickup -> leave -> travel -> impact -> settle`). */
  onMovementLifecycle(listener: MovementLifecycleListener): () => void;
  /** Subscribe to a specific movement lifecycle phase (`pickup`, `leave`, `travel`, `impact`, or `settle`). */
  onMovementPhase(
    phase: MovementLifecyclePhase,
    listener: MovementLifecycleListener,
  ): () => void;
  /** Subscribe to coordinated, polyphony-capped physical card audio cues driven by the lifecycle bus. */
  onLifecycleAudio(listener: LifecycleAudioListener): () => void;
  /** Only committed local interactions, never hover, aiming, or drag previews. */
  playCardInteraction(action: "target" | "reorder" | "mana"): void;
  /** Update hovered card inside the physical 3D opening hand without rebuilding the scene. */
  setOpeningHandHover(key: string | null): void;
  /** Update dragged card pose inside the physical 3D opening hand without rebuilding the scene. */
  setOpeningHandDrag(drag: LivePhysicalOpeningHandDrag | null): void;
  /** Update hovered card inside the physical 3D decision tray without rebuilding the scene. */
  setDecisionHover(key: string | null): void;
  /** Update keyboard-focused card inside the physical 3D decision tray without rebuilding the scene. */
  setDecisionFocus(key: string | null): void;
  /** Update dragged card pose inside the physical 3D decision tray without rebuilding the scene. */
  setDecisionDrag(drag: LivePhysicalDecisionDrag | null): void;
  /** Returns true when a live 3D card actor currently exists for `key` (tabletop, pile, casting, or stack). */
  hasCardActor(key: string, visualId?: string | null): boolean;
  /** Returns the latest projected stage-space rect for `key`, or null. */
  getProjectedCardRect(key: string): ProjectedCardRect | null;
  captureScreenshot(
    options?: SceneScreenshotOptions,
  ): SceneResult<SceneScreenshotResult>;
  playAttacks(
    strikes: readonly {
      attacker: string;
      target: { seat: string } | { card: string };
      power?: number | undefined;
    }[],
  ): void;
  getCardWorldPosition(key: string): { x: number; z: number } | null;
  /**
   * Animate battlefield cards that left in the latest update: `rip` (to the
   * graveyard), `burn` (exile), `hand` or `library`. Cards sweep across the
   * table in a short stagger. Returns the exact timeline in sweep order so
   * audio can land on each tear, ignition, lift and landing.
   */
  playDepartures(items: readonly LiveDepartureItem[]): DepartureTiming[];
  getLibraryWorldPosition(seatId: string): { x: number; y: number; z: number } | null;
  getSeatWorldPosition(seatId: string): { x: number; z: number } | null;
  getTableCenter(): { x: number; z: number };
  prepareFace(url: string): void;
  dispose(): void;
  readonly disposed: boolean;
};

const FOV_DEG = 24;
const WORLD_TABLE_HEIGHT = 32;
const HAND_DEPTH = 3.2;
const FOREGROUND_DEPTH = 2.38;
const INSPECT_SCRIM_DEPTH = 2.92;
const MAX_STACK_PLATES = 56;
const MAX_VISUAL_STACK_BANDS = 10;
const MAX_WORN_STACK_PLATES = 16;
const BOARD_Y = 0.175;
const faceOffset = (faceDown: boolean) => (faceDown ? -0.0265 : 0.015) * CARD_THICKNESS_SCALE;
// Keep the top of a full deck clear of the far mat's stitched edge while
// preserving the height change as the library thins.
const STACK_LAYER_STEP = 0.0095 * CARD_THICKNESS_SCALE;

/**
 * Inject live metallic gold/silver/copper foil glints onto Brand playmats and
 * Obsidian & Gold Marble (driven by `metalnessFactor` and shared playmat clock).
 */
function patchPlaymatFoilGlintShader(
  material: THREE.MeshPhysicalMaterial,
  tint: readonly [number, number, number],
  sharedTime: { value: number },
  cacheKey: string,
): void {
  const tintVec = new THREE.Vector3(tint[0], tint[1], tint[2]);
  material.customProgramCacheKey = () => `spellwake-playmat-glint-${cacheKey}`;
  material.onBeforeCompile = (shader) => {
    shader.uniforms.uTime = sharedTime;
    shader.uniforms.uPmGlintTint = { value: tintVec };
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
varying vec2 vPmUv;
varying vec3 vPmWorldPos;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
vPmUv = uv;
vPmWorldPos = (modelMatrix * vec4(transformed, 1.0)).xyz;`,
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
uniform float uTime;
uniform vec3 uPmGlintTint;
varying vec2 vPmUv;
varying vec3 vPmWorldPos;
`,
      )
      .replace(
        "#include <dithering_fragment>",
        `vec3 Vp = normalize(cameraPosition - vPmWorldPos);
vec3 Np = normalize(vNormal);
float ndv = clamp(abs(dot(Np, Vp)), 0.0, 1.0);
float foil = smoothstep(0.45, 0.85, metalnessFactor);
float sweep = pow(max(0.0, sin(vPmUv.x * 7.5 + vPmUv.y * 4.5 - uTime * 1.4 + ndv * 6.0)), 4.0);
// Keep the metallic sweep continuous even at close range.
gl_FragColor.rgb += foil * uPmGlintTint * (0.14 * sweep);
#include <dithering_fragment>`,
      );
  };
}

/**
 * Composite a universal playmat surface map (normal, roughness, or AO) with a
 * merrowed or saddle-stitched border overlay map into a single cached CanvasTexture.
 */
function compositePlaymatEdgeCanvas(
  surfaceImg: HTMLImageElement,
  edgeImg: HTMLImageElement,
  edgeNormalImg: HTMLImageElement,
  channel: "normal" | "roughness" | "ao",
): HTMLCanvasElement {
  const w = surfaceImg.naturalWidth || 1280;
  const h = surfaceImg.naturalHeight || 750;
  const out = document.createElement("canvas");
  out.width = w;
  out.height = h;
  const ctx = out.getContext("2d")!;
  ctx.drawImage(surfaceImg, 0, 0, w, h);
  const surfData = ctx.getImageData(0, 0, w, h);

  const tmp = document.createElement("canvas");
  tmp.width = w;
  tmp.height = h;
  const tctx = tmp.getContext("2d")!;
  tctx.drawImage(edgeImg, 0, 0, w, h);
  const edgeData = tctx.getImageData(0, 0, w, h);

  let maskData = edgeData;
  if (channel !== "normal") {
    tctx.clearRect(0, 0, w, h);
    tctx.drawImage(edgeNormalImg, 0, 0, w, h);
    maskData = tctx.getImageData(0, 0, w, h);
  }

  const sd = surfData.data;
  const ed = edgeData.data;
  const md = maskData.data;
  for (let i = 0; i < sd.length; i += 4) {
    if (channel === "ao") {
      // Multiply crevice AO from both surface and border.
      sd[i] = Math.round((sd[i]! * ed[i]!) / 255);
      sd[i + 1] = Math.round((sd[i + 1]! * ed[i + 1]!) / 255);
      sd[i + 2] = Math.round((sd[i + 2]! * ed[i + 2]!) / 255);
      continue;
    }
    const dev =
      Math.abs(md[i]! - 127) +
      Math.abs(md[i + 1]! - 127) +
      Math.abs(md[i + 2]! - 255);
    if (dev > 6) {
      const alpha = Math.min(1, (dev - 6) / 18);
      sd[i] = Math.round(sd[i]! * (1 - alpha) + ed[i]! * alpha);
      sd[i + 1] = Math.round(sd[i + 1]! * (1 - alpha) + ed[i + 1]! * alpha);
      sd[i + 2] = Math.round(sd[i + 2]! * (1 - alpha) + ed[i + 2]! * alpha);
    }
  }
  ctx.putImageData(surfData, 0, 0);
  return out;
}

const RIM_COLORS: Record<LiveCardRim, number> = {
  playable: 0x55caff,
  offered: 0x7fe9e0,
  teal: 0x7fe9e0,
  eligible: 0xf4ead2,
  command: 0xffd587,
  exile: 0xd1aaff,
  copper: 0xff7946,
  ivory: 0x9cd8d4,
  gold: 0xe7cf9f,
};

/** Pure helper: compute camera distance for the table plane at `y = 0`. */
export function tableCameraDistance(fovDeg = FOV_DEG): number {
  return (
    WORLD_TABLE_HEIGHT / 2 / Math.tan(THREE.MathUtils.degToRad(fovDeg / 2))
  );
}

/** Pure helper: map a stage CSS pixel placement onto world coordinates at `y = 0`. */
export function stageToTableWorld(
  px: number,
  py: number,
  cardWidthPx: number,
  stage: { width: number; height: number },
): { x: number; z: number; scale: number } {
  const safeW = Math.max(1, stage.width);
  const safeH = Math.max(1, stage.height);
  const aspect = safeW / safeH;
  const worldW = WORLD_TABLE_HEIGHT * aspect;
  return {
    x: (px / safeW - 0.5) * worldW,
    z: (py / safeH - 0.5) * WORLD_TABLE_HEIGHT,
    scale: (cardWidthPx / safeH) * (WORLD_TABLE_HEIGHT / SLEEVE_WIDTH),
  };
}

/** Pure helper: map a stage CSS pixel placement into camera-local hand coordinates. */
export function stageToHandLocal(
  px: number,
  py: number,
  cardWidthPx: number,
  stage: { width: number; height: number },
  fovDeg = FOV_DEG,
  depth = HAND_DEPTH,
): { x: number; y: number; scale: number } {
  const safeW = Math.max(1, stage.width);
  const safeH = Math.max(1, stage.height);
  const aspect = safeW / safeH;
  const handH = 2 * depth * Math.tan(THREE.MathUtils.degToRad(fovDeg / 2));
  const handW = handH * aspect;
  return {
    x: (px / safeW - 0.5) * handW,
    y: (0.5 - py / safeH) * handH,
    scale: (cardWidthPx / safeH) * (handH / SLEEVE_WIDTH),
  };
}

const AXIS_X = new THREE.Vector3(1, 0, 0);
const AXIS_Y = new THREE.Vector3(0, 1, 0);
const AXIS_Z = new THREE.Vector3(0, 0, 1);
const _scratchFlip = new THREE.Quaternion();
const _scratchTurn = new THREE.Quaternion();
const _stackDummy = new THREE.Object3D();

/** Pure helper: compute target quaternion for a card on the table or in hand. */
export function cardTargetQuaternion(
  zone: LiveSceneCard["zone"],
  faceDown: boolean,
  rotateDeg: number,
): THREE.Quaternion {
  if (faceDown) {
    _scratchFlip.setFromAxisAngle(AXIS_Y, Math.PI);
  } else {
    _scratchFlip.identity();
  }
  _scratchTurn.setFromAxisAngle(AXIS_Z, THREE.MathUtils.degToRad(-rotateDeg));
  const out = new THREE.Quaternion().setFromAxisAngle(
    AXIS_X,
    zone === "hand" ? 0 : -Math.PI / 2,
  );
  return out.multiply(_scratchTurn).multiply(_scratchFlip);
}

/** Deterministic subtle per-layer jitter for instanced 3D deck stacks. */
function stackJitter(index: number): { dx: number; dz: number; rot: number } {
  const a = Math.sin(index * 12.9898 + 1.23) * 43758.5453;
  const b = Math.sin(index * 78.233 + 4.56) * 43758.5453;
  const c = Math.sin(index * 37.719 + 7.89) * 43758.5453;
  const frac = (n: number) => n - Math.floor(n) - 0.5;
  return {
    dx: frac(a) * 0.028,
    dz: frac(b) * 0.028,
    rot: frac(c) * 0.018,
  };
}

/** Programmatic card-face fallback texture when no printing image is available. */
function createFallbackCardTexture(
  fallback: LiveCardFallback,
): THREE.CanvasTexture {
  const width = 400;
  const height = 560;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (ctx && /\btoken\b/i.test(fallback.typeLine ?? "") && !fallback.rulesText?.trim()) {
    // Unprinted tokens have no scan. Use the public name and stats as the
    // face so identical combatants remain readable at tabletop scale.
    const enamel = ctx.createRadialGradient(200, 220, 0, 200, 250, 360);
    enamel.addColorStop(0, "#46403a");
    enamel.addColorStop(0.64, "#272122");
    enamel.addColorStop(1, "#100e11");
    ctx.fillStyle = enamel;
    ctx.fillRect(0, 0, width, height);
    const brass = ctx.createLinearGradient(0, 0, width, height);
    brass.addColorStop(0, "#ab7848");
    brass.addColorStop(0.48, "#ffe6ad");
    brass.addColorStop(1, "#966237");
    ctx.strokeStyle = brass;
    ctx.lineWidth = 6;
    ctx.strokeRect(17, 17, width - 34, height - 34);
    ctx.lineWidth = 2;
    ctx.strokeRect(28, 28, width - 56, height - 56);
    ctx.beginPath();
    ctx.arc(200, 282, 122, 0, Math.PI * 2);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#fff3da";
    ctx.font = "bold 56px Georgia, serif";
    ctx.fillText(fallback.name.replace(/ Token$/i, ""), 200, 96, 310);
    ctx.font = "bold 82px Georgia, serif";
    ctx.fillText(fallback.stats ?? "Token", 200, 281, 206);
    ctx.fillStyle = brass;
    ctx.font = "600 32px system-ui, sans-serif";
    ctx.fillText("TOKEN", 200, 470);
  } else if (ctx) {
    ctx.fillStyle = "#0b0d11";
    ctx.fillRect(0, 0, width, height);
    const grad = ctx.createLinearGradient(0, 14, 0, height - 14);
    grad.addColorStop(0, "#efe6cf");
    grad.addColorStop(1, "#ddd2b6");
    ctx.fillStyle = grad;
    ctx.fillRect(14, 14, width - 28, height - 28);

    ctx.fillStyle = "#1b1710";
    ctx.font = "600 28px Georgia, serif";
    ctx.fillText(fallback.name.slice(0, 26), 28, 56, width - 56);

    if (fallback.typeLine) {
      ctx.fillStyle = "#4d4536";
      ctx.font = "500 18px system-ui, sans-serif";
      ctx.fillText(fallback.typeLine.slice(0, 38), 28, 88, width - 56);
    }

    if (fallback.rulesText) {
      ctx.fillStyle = "#2b2419";
      ctx.font = "400 17px Georgia, serif";
      const words = fallback.rulesText.split(/\s+/);
      let line = "";
      let y = 300;
      for (const word of words) {
        const test = line ? `${line} ${word}` : word;
        if (ctx.measureText(test).width > width - 56 && line) {
          ctx.fillText(line, 28, y, width - 56);
          line = word;
          y += 24;
          if (y > height - 76) break;
        } else {
          line = test;
        }
      }
      if (line && y <= height - 76) ctx.fillText(line, 28, y, width - 56);
    }

    if (fallback.stats) {
      ctx.fillStyle = "#1b1710";
      ctx.font = "700 26px system-ui, sans-serif";
      ctx.textAlign = "right";
      ctx.fillText(fallback.stats, width - 28, height - 30);
    }
  }
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
}

function applyCardScale({ group, currentScale, thickness }: CardActor) {
  group.scale.set(currentScale, currentScale, currentScale * thickness);
}

const strikeAxis = new THREE.Vector3();
const strikeTilt = new THREE.Quaternion();
const cardAxisX = new THREE.Vector3();
const cardAxisY = new THREE.Vector3();

/** Half of a flat card's footprint measured along a horizontal direction. */
function cardHalfExtent(actor: CardActor, dirX: number, dirZ: number): number {
  cardAxisX.set(1, 0, 0).applyQuaternion(actor.targetQuaternion);
  cardAxisY.set(0, 1, 0).applyQuaternion(actor.targetQuaternion);
  const width = actor.cardWidth * actor.targetScale;
  const height = actor.cardHeight * actor.targetScale;
  return (
    Math.abs(cardAxisX.x * dirX + cardAxisX.z * dirZ) * width / 2 +
    Math.abs(cardAxisY.x * dirX + cardAxisY.z * dirZ) * height / 2
  );
}

/**
 * Advance a combat strike's local timeline while capping per-frame jumps to
 * 100ms so software-rendered or hitched frames still show contact and return.
 * When a single step would jump straight past the contact instant, clamp once
 * onto contact so the collision pose and impact always render before departure.
 */
function advanceStrikeSeconds(
  strike: NonNullable<CardActor["strike"]>,
  now: number,
): number {
  if (strike.waitForStrike && !strike.waitForStrike.abandoned) {
    const dep = strike.waitForStrike;
    if ((dep.elapsed ?? 0) < strikeTotalSeconds(dep.profile)) {
      return 0;
    }
  }
  if (now <= strike.start) return 0;
  const rawDelta =
    strike.lastNow === undefined
      ? (now - strike.start) * 0.001
      : Math.max(0, (now - strike.lastNow) * 0.001);
  strike.lastNow = now;
  const prev = strike.elapsed ?? 0;
  const contact = strikeContactSeconds(strike.profile);
  let next = prev + Math.min(rawDelta, 0.1) / strike.speed;
  if (prev < contact && next > contact) {
    next = contact;
  }
  strike.elapsed = next;
  return next;
}

/**
 * Advance a defender's recoil timeline on the same hitch-capped clock as
 * strikes, waiting until the triggering strike has visually passed hit-stop.
 */
function advanceRecoilSeconds(
  recoil: NonNullable<CardActor["recoil"]>,
  now: number,
): number {
  if (recoil.afterStrike && !recoil.afterStrike.abandoned) {
    const dep = recoil.afterStrike;
    const releaseAt = strikeContactSeconds(dep.profile) + dep.profile.hitstop;
    if ((dep.elapsed ?? 0) < releaseAt) {
      return 0;
    }
  }
  if (now <= recoil.start) return 0;
  const rawDelta =
    recoil.lastNow === undefined
      ? (now - recoil.start) * 0.001
      : Math.max(0, (now - recoil.lastNow) * 0.001);
  recoil.lastNow = now;
  const next = (recoil.elapsed ?? 0) + Math.min(rawDelta, 0.1) / recoil.speed;
  recoil.elapsed = next;
  return next;
}

/**
 * Mark any active strike/recoil on an actor as abandoned before clearing it so
 * dependent counter-strikes, recoils, and pending impacts never stall.
 */
function abandonCombatMotion(actor: CardActor): void {
  if (actor.strike) {
    actor.strike.abandoned = true;
    actor.strike = undefined;
  }
  if (actor.recoil) {
    actor.recoil.abandoned = true;
    actor.recoil = undefined;
  }
}

/**
 * Pose a battlefield card along a strike line. `along` and `lift` are in card
 * widths; positive `pitch` dips the edge facing along the strike direction.
 */
function placeStrikeActor(
  actor: CardActor,
  motion: { dirX: number; dirZ: number; unit: number; halfAlong: number },
  along: number,
  lift: number,
  pitch: number,
): void {
  const home = actor.targetPosition;
  const height = Math.max(lift, edgeClearance(motion.halfAlong, pitch)) * motion.unit;
  actor.group.position.set(
    home.x + motion.dirX * along * motion.unit,
    home.y + height,
    home.z + motion.dirZ * along * motion.unit,
  );
  // up x dir: a positive turn about it lowers the leading edge.
  strikeAxis.set(motion.dirZ, 0, -motion.dirX);
  strikeTilt.setFromAxisAngle(strikeAxis, pitch);
  actor.group.quaternion.copy(actor.targetQuaternion).premultiply(strikeTilt);
}

type CardActor = {
  actorInstanceId: number;
  materialInstanceId: number;
  key: string;
  visualId?: string | undefined;
  zone: LiveSceneCard["zone"] | "casting" | "stack" | "opening" | "decision" | "travel";
  stackSourceHandle?: string | null | undefined;
  motionMode?: "normal" | "releaseToCasting" | "castingToStack" | "stackToDestination" | "zoneTravel" | undefined;
  travelLifecycle?: {
    reason: string;
    batchId?: string | undefined;
    category?: string | undefined;
    fromSpace: CardCoordinateSpace;
    toSpace: CardCoordinateSpace;
    totalDistance: number;
    impactEmitted: boolean;
    lastTravelQuarter?: number | undefined;
    startPos?: THREE.Vector3 | undefined;
    arcHeight?: number | undefined;
    flipFaceUp?: boolean | undefined;
    meta?: MovementLifecycleMetadata | undefined;
  } | undefined;
  tappingReason?: "tap" | "untap" | undefined;
  group: THREE.Group;
  surfaceId: string;
  poolBucketKey: string;
  layers: THREE.Mesh[];
  shadowMesh: THREE.Mesh;
  backLayer: THREE.Mesh | null;
  backingLayer: THREE.Mesh | null;
  frontFilmLayer: THREE.Mesh | null;
  faceMesh: THREE.Mesh;
  faceMaterial: THREE.MeshStandardMaterial;
  backFaceMesh: THREE.Mesh | null;
  backFaceMaterial: THREE.MeshStandardMaterial | null;
  backFaceSourceKey: string;
  releaseBackFoil?: (() => void) | undefined;
  faceDownOverlayMesh: THREE.Mesh | null;
  faceDownOverlayMaterial: THREE.MeshStandardMaterial | null;
  faceDownOverlayUrl: string;
  rimMesh: THREE.Mesh;
  sourceGlow: THREE.Mesh;
  raised: boolean;
  hoverAge: number;
  currentSpace: CardCoordinateSpace;
  homeSpace: CardCoordinateSpace;
  inspected: boolean;
  inspectReturning: boolean;
  inspectAge: number;
  flipTarget: boolean;
  flipProgress: number;
  tapping: boolean;
  lastRotateDeg: number | null;
  /** Physical pile fan emergence stagger remaining (seconds); 0 for top card and normal actors. */
  emergeDelaySec?: number | undefined;
  /** Display index inside an expanded physical pile fan, if this actor belongs to one. */
  pileIndex?: number | undefined;
  /** Captured origin pile key when this actor entered the decision tray. */
  decisionOriginKey?: string | null | undefined;
  /** Live combat strike. Times in ms on the frame clock; lengths in world units. */
  strike?: {
    start: number;
    /** Frame-clock ms of the hit-stop contact. */
    contactAt?: number | undefined;
    /** Optional prerequisite strike that must settle before this counter-strike launches. */
    waitForStrike?: NonNullable<CardActor["strike"]> | undefined;
    /** True if this strike was cancelled (e.g. inspection/disposal) so dependents unblock. */
    abandoned?: boolean | undefined;
    /** True once this strike's pending impact has been emitted. */
    impactFired?: boolean | undefined;
    /** True if this strike queued a pending impact that must emit before departure. */
    hasImpact?: boolean | undefined;
    elapsed?: number | undefined;
    lastNow?: number | undefined;
    speed: number;
    profile: StrikeProfile;
    dirX: number;
    dirZ: number;
    distance: number;
    unit: number;
    halfAlong: number;
  } | undefined;
  /** Defender reaction released after the attacker's hit-stop. */
  recoil?: {
    start: number;
    /** Optional triggering strike whose hit-stop must visually finish before recoil starts. */
    afterStrike?: NonNullable<CardActor["strike"]> | undefined;
    abandoned?: boolean | undefined;
    elapsed?: number | undefined;
    lastNow?: number | undefined;
    speed: number;
    profile: StrikeProfile;
    dirX: number;
    dirZ: number;
    unit: number;
    halfAlong: number;
  } | undefined;
  stackMesh: THREE.InstancedMesh | null;
  stackCount: number;
  stackFaceDown: boolean;
  faceSourceKey: string;
  releaseFoil?: (() => void) | undefined;
  targetPosition: THREE.Vector3;
  posVel: THREE.Vector3;
  targetQuaternion: THREE.Quaternion;
  targetScale: number;
  currentScale: number;
  thickness: number;
  faceDown: boolean;
  cardWidth: number;
  cardHeight: number;
  initialized: boolean;
  /** Cached board resting pose without hover lift so hover-only updates stay O(1). */
  baseBoardY: number;
  baseBoardPos: THREE.Vector3;
  baseBoardQuat: THREE.Quaternion;
  baseBoardScale: number;
};

/**
 * Mount the live Three.js 3D match tabletop & required baked Cycles room onto `canvas`.
 * Rendering is strictly on-demand: once camera, cards, hover lift, VFX, and textures
 * settle, the animation loop pauses until the next state update, room load, or orbit input.
 */
export function mountLiveMatchScene(
  canvas: HTMLCanvasElement,
  options: LiveMatchSceneOptions,
): LiveMatchSceneHandle {
  const lifetime = createSceneLifecycle(options.signal);
  const ownedGeometries = new Set<THREE.BufferGeometry>();
  const ownedMaterials = new Set<THREE.Material>();
  const ownedTextures = new Set<THREE.Texture>();
  let nextActorInstanceId = 0;
  let nextMaterialInstanceId = 0;
  let diagFullSceneRebuilds = 0;
  let diagHoverFastPathUpdates = 0;
  let diagLastMovementContinuityMode: "forward" | "snapshot-reset" | "replay-seek" | null = null;
  let diagLastMovementSequence: string | null = null;
  let diagLastMovementEventCount = 0;
  let diagForwardMovementFrames = 0;
  let diagResetMovementFrames = 0;
  let diagTransientTravelLaunched = 0;
  let diagLifecycleEventsEmitted = 0;
  const diagRecentTravelEvents: CardTravelDiagnosticEvent[] = [];

  const ownGeo = <T extends THREE.BufferGeometry>(g: T): T => {
    ownedGeometries.add(g);
    return g;
  };
  const ownMat = <T extends THREE.Material>(m: T): T => {
    ownedMaterials.add(m);
    return m;
  };
  const ownTex = <T extends THREE.Texture>(t: T): T => {
    ownedTextures.add(t);
    return t;
  };

  let activeQuality: GraphicsQuality = "high";
  let activeLightingMode: RenderLightingMode = "baked";
  let activeCameraAngle: CameraAngleMode = "classic";
  let activeSeatCount = 2;
  let freeLookEnabled = false;
  let activeProfile = resolveGraphicsProfile(
    activeQuality,
    window.devicePixelRatio || 1,
  );

  const renderer = new THREE.WebGLRenderer({
    canvas,
    antialias: true,
    powerPreference: "high-performance",
  });
  renderer.debug.checkShaderErrors = false;
  // Three's setPixelRatio also resizes the drawing buffer, even at the
  // current ratio. Avoid reallocating it when the room finishes loading.
  function syncPixelRatio() {
    if (renderer.getPixelRatio() !== activeProfile.effectivePixelRatio)
      renderer.setPixelRatio(activeProfile.effectivePixelRatio);
  }
  syncPixelRatio();
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping =
    THREE.AgXToneMapping ?? THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 0.96;
  renderer.shadowMap.enabled = activeProfile.shadowsEnabled;
  renderer.shadowMap.type = THREE.PCFShadowMap;

  const scene = new THREE.Scene();
  const backdrop = new THREE.Color(0x0c0a08);
  scene.background = backdrop;

  // Generating the studio probe renders an entire scene. Baked rooms have
  // their own probe and never need that first pass behind the loading screen.
  let waitingForRoom = options.waitForRoom === true;
  let studioEnvTarget: THREE.WebGLRenderTarget | undefined;
  function studioTexture() {
    if (!studioEnvTarget) {
      const pmrem = new THREE.PMREMGenerator(renderer);
      const roomEnv = new RoomEnvironment();
      try {
        studioEnvTarget = pmrem.fromScene(roomEnv, 0.04);
      } finally {
        roomEnv.dispose();
        pmrem.dispose();
      }
    }
    return studioEnvTarget.texture;
  }
  scene.environment = waitingForRoom ? null : studioTexture();
  scene.environmentIntensity = 0.34;

  // A tall, narrow overview can put the far edge hundreds of units away.
  // Preserve the near plane for the screen-anchored hand at HAND_DEPTH.
  const camera = new THREE.PerspectiveCamera(FOV_DEG, 1, 1.5, 1024);
  // Cards continue naturally behind the HUD, including the far-side hand.
  const handGroup = new THREE.Group();
  camera.add(handGroup);
  scene.add(camera);

  // Developer Free-Look OrbitControls (disabled unless dev Free-Look is toggled on).
  const orbitControls = new OrbitControls(camera, canvas);
  orbitControls.enabled = false;
  orbitControls.enableDamping = true;
  orbitControls.dampingFactor = 0.08;
  orbitControls.maxPolarAngle = Math.PI * 0.49;
  orbitControls.minDistance = 8;
  orbitControls.maxDistance = 150;

  const atmosphere = new TableAtmosphere();
  const boardGroup = new THREE.Group();
  scene.add(boardGroup);

  const spaceRig: CardSpaceRig = createCardSpaceRig({
    scene,
    camera,
    worldRoot: boardGroup,
    cameraRoot: handGroup,
    foregroundDistance: FOREGROUND_DEPTH,
  });
  const foregroundGroup = spaceRig.foreground;

  // Reusable camera-attached radial-vignette scrim rendered strictly behind
  // Foreground inspection & decision actors and in front of hand/battlefield so
  // lifted 3D cards stay crisply lit with a rich darkened backdrop behind them.
  const inspectScrimGeo = ownGeo(new THREE.PlaneGeometry(16, 12));
  const inspectScrimMat = ownMat(
    new THREE.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: {
        uOpacity: { value: 0 },
      },
      vertexShader: `
        varying vec2 vUv;
        void main() {
          vUv = uv;
          gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
        }
      `,
      fragmentShader: `
        uniform float uOpacity;
        varying vec2 vUv;
        void main() {
          vec2 d = (vUv - 0.5) * 2.0;
          float radial = clamp(dot(d, d) * 0.42, 0.0, 1.0);
          float alpha = clamp(uOpacity * (0.86 + radial * 0.36), 0.0, 0.88);
          vec3 col = mix(vec3(0.031, 0.039, 0.059), vec3(0.012, 0.015, 0.024), radial);
          gl_FragColor = vec4(col, alpha);
        }
      `,
    }),
  );
  const inspectScrimMesh = new THREE.Mesh(inspectScrimGeo, inspectScrimMat);
  inspectScrimMesh.name = "spellwake-inspect-scrim";
  // Mount in foregroundGroup (Pass 2 / CardLayers) at camera depth -INSPECT_SCRIM_DEPTH
  // so it dims BOTH the Pass-1 battlefield AND Pass-2 hand cards + hand rims while
  // staying strictly behind foreground inspect/decision/stack/pile actors.
  inspectScrimMesh.position.set(0, 0, FOREGROUND_DEPTH - INSPECT_SCRIM_DEPTH);
  inspectScrimMesh.renderOrder = 10;
  inspectScrimMesh.frustumCulled = false;
  inspectScrimMesh.visible = false;
  foregroundGroup.add(inspectScrimMesh);
  let inspectScrimOpacity = 0;
  let activeInspection: LivePhysicalInspectionState | null = null;
  let activePile: LivePhysicalPileState | null = null;
  let activePileScroll = 0;
  let activePileHoverIndex: number | null = null;
  let hiddenOriginPileKey: string | null = null;
  const inspectPointer = { x: 0, y: 0 };
  const lastProjectedRects = new Map<string, ProjectedCardRect>();
  const pileActors = new Map<string, CardActor>();
  const pileCardsByKey = new Map<string, LivePhysicalPileCard>();
  type CollapsingPileEntry = {
    actor: CardActor;
    originKey: string;
    pileKey: string;
    startedAtMs: number;
  };
  const collapsingPileActors = new Map<string, CollapsingPileEntry>();
  let activeCasting: LivePhysicalCastingCard | null = null;
  let castingActor: CardActor | null = null;
  let castingOriginPileKey: string | null = null;
  let castingSubmittedFromKey: string | null = null;
  let castingVisualId: string | null = null;
  let castingFaceUrl: string | undefined = undefined;
  let castingFallbackName: string | undefined = undefined;
  type PendingCastingHandoff = {
    actor: CardActor;
    key: string;
    visualId: string | null;
    submittedFromKey: string | null;
    originPileKey: string | null;
    remainingUpdates: number;
    expiresAtMs: number;
  };
  let pendingCastingHandoff: PendingCastingHandoff | null = null;
  type PendingHandHandoff = {
    actor: CardActor;
    key: string;
    visualId: string | null;
    remainingUpdates: number;
    expiresAtMs: number;
  };
  const pendingHandHandoffs = new Map<string, PendingHandHandoff>();
  let activeStack: LivePhysicalStackState | null = null;
  let activeStackHoverHandle: string | null = null;
  let activeStackScrollOffset = 0;
  const stackActors = new Map<string, CardActor>();
  const stackItemsByHandle = new Map<string, LivePhysicalStackItem>();
  let stackAnimateRims = false;

  // Phase 6: Authoritative movement lifecycle bus, transient zone-travel actors,
  // library shuffle pulses, physical 3D opening hand, and physical 3D decision tray.
  const lifecycleBus = new MovementLifecycleBus();
  if (isCardDiagnosticsEnabled()) {
    lifecycleBus.onLifecycle(() => {
      diagLifecycleEventsEmitted += 1;
    });
  }
  let lastMovementFrame: LiveMovementFrame | null = null;
  let forceImmediateReconcile = false;
  let hasHydratedInitialScene = false;
  type PendingAuthoritativeArrival = {
    sourceWorldPos: THREE.Vector3 | null;
    sourceWorldQuat: THREE.Quaternion | null;
    sourceScale: number | null;
    sourceSpace: CardCoordinateSpace;
    delaySec: number;
    flipFaceUp: boolean;
    tokenSpawn: boolean;
    reason: string;
    batchId: string;
    batchIndex: number;
    batchSize: number;
    category: string;
    visualId: string | null;
  };
  const pendingArrivalsByKey = new Map<string, PendingAuthoritativeArrival>();
  const pendingArrivalsByVisual = new Map<string, PendingAuthoritativeArrival>();
  const pendingAnonymousHandArrivals = new Map<string, PendingAuthoritativeArrival[]>();
  const deferredAnonymousHandDepartures: Array<{
    seatId: string;
    launch: (waitForTravelId?: string) => boolean;
  }> = [];
  type PlannedBattlefieldDeparture = {
    destination: LiveMovementEndpoint;
    flipFaceDown: boolean;
    breaksContinuity: boolean;
    reason: string;
    batchId: string;
    batchIndex: number;
    batchSize: number;
    category: string;
    delaySec: number;
  };
  const plannedBattlefieldDepartures = new Map<string, PlannedBattlefieldDeparture>();
  type TransientTravelEntry = {
    id: string;
    actor: CardActor;
    fromPos: THREE.Vector3;
    fromQuat: THREE.Quaternion;
    fromScale: number;
    toPos: THREE.Vector3;
    toQuat: THREE.Quaternion;
    toScale: number;
    fromSpace: CardCoordinateSpace;
    toSpace: CardCoordinateSpace;
    delayRemainingSec: number;
    elapsedSec: number;
    durationSec: number;
    arcHeight: number;
    flipFaceDown: boolean;
    flipFaceUp: boolean;
    ceaseShrink: boolean;
    breaksContinuity: boolean;
    reason: string;
    batchId: string;
    category: string;
    visualId: string;
    pickupEmitted: boolean;
    waitForTravelId?: string | undefined;
    leftEmitted: boolean;
    impactEmitted: boolean;
    lastTravelQuarter: number;
    meta?: MovementLifecycleMetadata | undefined;
  };
  const transientTravelActors = new Map<string, TransientTravelEntry>();
  let transientTravelSeq = 0;
  const libraryShufflePulses = new Map<string, { startedAtMs: number; durationMs: number }>();

  let activeOpeningHand: LivePhysicalOpeningHandState | null = null;
  let activeOpeningHoverKey: string | null = null;
  let activeOpeningDrag: LivePhysicalOpeningHandDrag | null = null;
  let handDragGrip: CardDragGripState | null = null;
  let openingDragGrip: CardDragGripState | null = null;
  let decisionDragGrip: CardDragGripState | null = null;
  const _dragSwayEuler = new THREE.Euler(0, 0, 0, "ZYX");
  const _dragSwayQuat = new THREE.Quaternion();
  const _dragForwardPitchQuat = new THREE.Quaternion().setFromAxisAngle(
    new THREE.Vector3(1, 0, 0),
    -0.12,
  );
  const openingActors = new Map<string, CardActor>();
  const openingCardsByKey = new Map<string, LivePhysicalOpeningHandCard>();
  let openingAnimateRims = false;

  let activeDecisionTray: LivePhysicalDecisionTrayState | null = null;
  let activeDecisionHoverKey: string | null = null;
  let activeDecisionFocusKey: string | null = null;
  let activeDecisionDrag: LivePhysicalDecisionDrag | null = null;
  const decisionActors = new Map<string, CardActor>();
  const decisionCardsByKey = new Map<string, LivePhysicalDecisionCard>();
  let decisionAnimateRims = false;
  type DecisionZoneBackdropPanel = {
    group: THREE.Group;
    fill: THREE.Mesh<THREE.ShapeGeometry, THREE.MeshBasicMaterial>;
    border: THREE.LineLoop<THREE.BufferGeometry, THREE.LineBasicMaterial>;
    width: number;
    height: number;
    radius: number;
  };
  const decisionZonePanels = new Map<string, DecisionZoneBackdropPanel>();
  function disposeDecisionZonePanel(panel: DecisionZoneBackdropPanel): void {
    panel.group.parent?.remove(panel.group);
    ownedGeometries.delete(panel.fill.geometry);
    ownedMaterials.delete(panel.fill.material);
    ownedGeometries.delete(panel.border.geometry);
    ownedMaterials.delete(panel.border.material);
    panel.fill.geometry.dispose();
    panel.fill.material.dispose();
    panel.border.geometry.dispose();
    panel.border.material.dispose();
  }
  function createRoundedRectShape(width: number, height: number, radius: number): THREE.Shape {
    const hw = width * 0.5;
    const hh = height * 0.5;
    const r = Math.min(radius, hw * 0.45, hh * 0.45);
    const shape = new THREE.Shape();
    shape.moveTo(-hw + r, -hh);
    shape.lineTo(hw - r, -hh);
    shape.quadraticCurveTo(hw, -hh, hw, -hh + r);
    shape.lineTo(hw, hh - r);
    shape.quadraticCurveTo(hw, hh, hw - r, hh);
    shape.lineTo(-hw + r, hh);
    shape.quadraticCurveTo(-hw, hh, -hw, hh - r);
    shape.lineTo(-hw, -hh + r);
    shape.quadraticCurveTo(-hw, -hh, -hw + r, -hh);
    return shape;
  }
  function buildDecisionZonePanel(
    width: number,
    height: number,
    radius: number,
  ): DecisionZoneBackdropPanel {
    const shape = createRoundedRectShape(width, height, radius);
    const fillGeo = ownGeo(new THREE.ShapeGeometry(shape, 10));
    const fillMat = ownMat(
      new THREE.MeshBasicMaterial({
        color: 0x0c1018,
        transparent: true,
        opacity: 0.56,
        depthWrite: false,
        toneMapped: false,
      }),
    );
    const fill = new THREE.Mesh(fillGeo, fillMat);
    fill.renderOrder = 11;
    const pts = shape.getPoints(10);
    const borderGeo = ownGeo(
      new THREE.BufferGeometry().setFromPoints(
        pts.map((p) => new THREE.Vector3(p.x, p.y, 0.001)),
      ),
    );
    const borderMat = ownMat(
      new THREE.LineBasicMaterial({
        color: 0xd4c39e,
        transparent: true,
        opacity: 0.24,
        depthWrite: false,
        toneMapped: false,
      }),
    );
    const border = new THREE.LineLoop(borderGeo, borderMat);
    border.renderOrder = 12;
    const group = new THREE.Group();
    group.name = "spellwake-decision-zone-backdrop";
    group.add(fill, border);
    foregroundGroup.add(group);
    return { group, fill, border, width, height, radius };
  }
  function clearDecisionZonePanels(): void {
    for (const panel of decisionZonePanels.values()) {
      disposeDecisionZonePanel(panel);
    }
    decisionZonePanels.clear();
  }

  let prevDeclaredAttackers = new Set<string>();
  let prevDeclaredBlockers = new Map<string, string>();

  const roomContainer = new THREE.Group();
  roomContainer.name = "spellwake-room-container";
  roomContainer.scale.setScalar(ROOM_SCALE);
  roomContainer.updateMatrixWorld(true);
  scene.add(roomContainer);

  const vfx = new SceneVfxManager();
  boardGroup.add(vfx.group);
  boardGroup.add(vfx.lights);
  // Stage 7: Unified lifecycle-driven VFX & audio coordinator subscribed ONLY
  // to `lifecycleBus` so movement physics stays 100% independent of FX state.
  const lifecycleFx = new MovementLifecycleFxCoordinator({
    vfx: {
      trigger(event) {
        const ok = vfx.trigger(event);
        if (ok) scheduleRender();
        return ok;
      },
      impact(seam) {
        const ok = vfx.impact(seam);
        if (ok) scheduleRender();
        return ok;
      },
    },
    cameraImpulse: {
      onCameraImpulse: (strength, duration, delaySec) => {
        triggerCameraImpulse(strength, duration, delaySec ?? 0);
        if (!reducedMotion) scheduleRender();
      },
    },
    getTableCenter: () => getTableCenter(),
    vfxEnabled: activeProfile.vfxEnabled,
    audioEnabled: true,
    reducedMotion: false,
    fastMode: false,
  });
  lifecycleFx.attach(lifecycleBus);
  // Card departures (rip, burn, return home). Fire lights mount dark with the
  // board so a burn never changes the light count or relinks a program.
  const departures = new CardDepartures();
  departures.configure({ floorY: BOARD_Y });
  boardGroup.add(departures.group);
  boardGroup.add(departures.lights);

  // Studio tabletop lighting tuned so card art and rules text stay crisp without washout.
  const hemiLight = new THREE.HemisphereLight(0xfff7e7, 0x1c2028, 0.85);
  scene.add(hemiLight);

  const keyLight = new THREE.DirectionalLight(0xfff1d6, 1.08);
  keyLight.position.set(-8, 42, 16);
  keyLight.castShadow = activeProfile.shadowsEnabled;
  keyLight.shadow.mapSize.set(2048, 2048);
  keyLight.shadow.camera.left = -36;
  keyLight.shadow.camera.right = 36;
  keyLight.shadow.camera.top = 26;
  keyLight.shadow.camera.bottom = -26;
  keyLight.shadow.camera.near = 10;
  keyLight.shadow.camera.far = 90;
  keyLight.shadow.bias = -0.0003;
  keyLight.shadow.normalBias = 0.02;
  keyLight.shadow.radius = 2.5;
  const cardLayers = new CardLayers(new Set([handGroup, foregroundGroup]));
  // Static room geometry and transient additive VFX never cast board shadows.
  const updateShadow = tableShadowUpdates(
    scene,
    new Set<THREE.Object3D>([camera, roomContainer, vfx.group, vfx.lights]),
  );
  let boardShadowCheckNeeded = true;
  let handOnlySync = false;
  let forceProject = true;
  keyLight.shadow.autoUpdate = false;
  scene.onBeforeRender = () => {
    cardLayers.sync(handOnlySync ? handGroup : undefined);
    if (boardShadowCheckNeeded && keyLight.castShadow) {
      if (updateShadow()) keyLight.shadow.needsUpdate = true;
      boardShadowCheckNeeded = false;
    }
  };
  scene.add(keyLight);

  const fillLight = new THREE.DirectionalLight(0xc8dcf0, 0.32);
  fillLight.position.set(14, 22, -18);
  scene.add(fillLight);

  // Shadow-catcher plane on y = 0.004 when a baked 3D room provides the tabletop mesh.
  const shadowCatcherGeo = ownGeo(new THREE.PlaneGeometry(76, 46));
  const shadowCatcherMat = ownMat(
    new THREE.ShadowMaterial({ opacity: 0.36 }),
  );
  const shadowCatcher = new THREE.Mesh(shadowCatcherGeo, shadowCatcherMat);
  shadowCatcher.rotation.x = -Math.PI / 2;
  shadowCatcher.position.y = 0.004;
  shadowCatcher.receiveShadow = true;
  shadowCatcher.visible = false;
  scene.add(shadowCatcher);

  const microDetail = createTabletopMicroDetailSet();
  ownTex(microDetail.deckStackEdgeNormal);
  ownTex(microDetail.neopreneRubberNormal);

  // Equipped playmat spec & cosmetics (mutable so `setCosmetics` updates in place without tearing down WebGL).
  let equippedPlaymat = resolvePlaymat(options.playmatId);
  let activePlaymatEffect = options.playmatEffect;
  let activePlaymatAssetBaseUrl = options.playmatAssetBaseUrl;
  let activeBackSpec = options.backSpec;
  let activeSleeveFinish: "matte" | "smooth" = options.sleeveFinish ?? "matte";
  let activeSleeveSpec: CosmeticSleeve3DSpec | null = options.sleeveSpec ?? null;
  let playmatCosmeticVersion = 0;

  const cardShape = createCardSilhouette();
  const squareCardShape = createCardSilhouette(CARD_WIDTH, CARD_HEIGHT, 0.012);
  const faceGeo = ownGeo(
    createMappedFaceGeometry(cardShape, CARD_WIDTH, CARD_HEIGHT, 6),
  );
  const squareFaceGeo = ownGeo(
    createMappedFaceGeometry(squareCardShape, CARD_WIDTH, CARD_HEIGHT, 2),
  );
  const bareBackGeo = ownGeo(
    faceGeo
      .clone()
      .rotateY(Math.PI)
      .translate(0, 0, -0.0096 * CARD_THICKNESS_SCALE),
  );
  const squareBareBackGeo = ownGeo(
    squareFaceGeo
      .clone()
      .rotateY(Math.PI)
      .translate(0, 0, -0.0096 * CARD_THICKNESS_SCALE),
  );
  const faceDownOverlayGeo = ownGeo(
    faceGeo
      .clone()
      .rotateY(Math.PI)
      .translate(0, 0, -0.0295 * CARD_THICKNESS_SCALE),
  );
  const stockGeo = ownGeo(createCardStockGeometry(cardShape, "table"));
  const sleeveGeos = createSoftSleeveGeometries("table");
  sleeveGeos.backFace.rotateY(Math.PI);
  sleeveGeos.backFace.translate(0, 0, -0.0265 * CARD_THICKNESS_SCALE);
  sleeveGeos.frontFilm.translate(0, 0, 0.024 * CARD_THICKNESS_SCALE);
  ownGeo(sleeveGeos.backFace);
  ownGeo(sleeveGeos.stock);
  ownGeo(sleeveGeos.seam);
  ownGeo(sleeveGeos.frontFilm);
  const deckBandGeo = ownGeo(createDeckStackBandGeometry(5));
  const rimGeo = ownGeo(createRimGeometry(0.056, 6));
  const decisionRimGeo = ownGeo(createRimGeometry(0.044, 6));
  const sourceRimGeo = ownGeo(createLightGeometry(6));
  const decisionSelectedRimMat = ownMat(
    new THREE.MeshBasicMaterial({
      color: 0xf2deb0,
      depthWrite: false,
      transparent: true,
      opacity: 0.98,
      side: THREE.DoubleSide,
      toneMapped: false,
    }),
  );
  const decisionHoverRimMat = ownMat(
    new THREE.MeshBasicMaterial({
      color: 0xe7cf9f,
      depthWrite: false,
      transparent: true,
      opacity: 0.56,
      side: THREE.DoubleSide,
      toneMapped: false,
    }),
  );
  const decisionFocusRimMat = ownMat(
    new THREE.MeshBasicMaterial({
      color: 0x7cc4ff,
      depthWrite: false,
      transparent: true,
      opacity: 0.94,
      side: THREE.DoubleSide,
      toneMapped: false,
    }),
  );
  const sharedRimMaterials = Object.fromEntries(
    (Object.entries(RIM_COLORS) as Array<[LiveCardRim, number]>).map(
      ([rimKey, hex]) => [
        rimKey,
        ownMat(
          new THREE.MeshBasicMaterial({
            color: hex,
            depthWrite: false,
            transparent: true,
            opacity: 0.92,
            side: THREE.DoubleSide,
            toneMapped: false,
          }),
        ),
      ],
    ),
  ) as Record<LiveCardRim, THREE.MeshBasicMaterial>;
  function makeLight(mode: Parameters<typeof cardLight>[0]) {
    const light = cardLight(mode);
    ownTex(light.map);
    ownMat(light.material);
    return light;
  }
  const commandGlow = makeLight("command").material;
  const exileGlow = makeLight("exile").material;
  const staticLight = makeLight("light").material;
  const selectedLight = ownMat(commandGlow.clone());
  selectedLight.color.setRGB(1.9, 0.72, 0.22);
  let flameLight: ReturnType<typeof cardLight> | undefined;
  let boardAnimateRims = false;
  let pileAnimateRims = false;
  let animateRims = false;
  let rimTimer: number | undefined;

  const textureLoader = new THREE.TextureLoader();
  textureLoader.setCrossOrigin("anonymous");
  const maxAnisotropy = Math.min(8, renderer.capabilities.getMaxAnisotropy());
  const acquireDataMap = playmatDataMaps(renderer, maxAnisotropy);

  let dirty = true;
  // Server snapshots, art and cosmetic models can arrive after room load.
  // Coalesce changes into one link pass, never one per card or animation tick.
  let materialsChanged = false;
  let linkingMaterials = false;
  let rafId = 0;
  let lastTick = 0;
  let cameraPose: TablePose = { x:0, z:0, distance:tableCameraDistance(), pitch:0.45, overview:false };
  let destination: TablePose | null = null;
  let glide: Glide | null = null;
  let dragOrigin: TablePose | null = null;
  let matPoses: readonly SeatPlaymatWorldPose[] = [];
  let currentStage = { width: 0, height: 0 };
  let reducedMotion = false;
  let fastMode = false;
  let activeCameraCue: CameraEventCue = "idle";
  let activeFovDeg = FOV_DEG;
  let shakeAge = 0;
  let shakeDuration = 0;
  let shakeStrength = 0;
  const pendingImpulses: { delay: number; strength: number; duration: number }[] = [];
  // Directional camera thumps keyed to strike contact (frame-clock ms).
  const thumps: { start: number; strength: number; dirX: number; dirZ: number }[] = [];
  // Strike contacts waiting for their frame (shared hitch-capped strike clock).
  const pendingImpacts: {
    at: number;
    strikeRef?: NonNullable<CardActor["strike"]> | undefined;
    seam: ImpactSeam;
    thump: number;
    visualId?: string | undefined;
    actorInstanceId?: number | undefined;
    power?: number | undefined;
    batchIndex?: number | undefined;
    batchSize?: number | undefined;
    targetIsSeat?: boolean | undefined;
  }[] = [];
  const recentCardPositions = new Map<string, { x: number; z: number }>();
  let latestState: LiveMatchSceneState | null = null;
  let openingRoll: OpeningRoll | null = null;
  let reveal: {
    roll: OpeningRoll | null;
    phase: "prepare" | "ready" | "moving";
    onRevealed: () => void;
    onDeal: (() => void) | undefined;
    backs?: { actor: CardActor; pile: CardActor; slot: number }[];
  } | null = null;
  let loadedRoom: LoadedRoomInstance | null = null;
  let roomStartedAt = 0;
  let roomLoadAbort: AbortController | null = null;
  let pendingPlaymatLoads = 0;
  let reportedPlaymatsReady = false;
  function reportPlaymatsReady(): void {
    if (pendingPlaymatLoads || reportedPlaymatsReady || lifetime.disposed) return;
    reportedPlaymatsReady = true;
    options.onPlaymatsReady?.();
  }

  // Real approved 3D tabletop props (Unified Leather Deck Box + Polyhedral d20 + d2 Coin).
  const tabletopProps = new TabletopPropsRig({
    assetBaseUrl: activePlaymatAssetBaseUrl ?? "/",
    deckBoxColors: options.deckBoxColors,
    diceStyle: options.diceStyle ?? "cream",
    onMount: root => atmosphere.attachGroup(root),
    onUpdate: () => {
      materialsChanged = true;
      boardShadowCheckNeeded = true;
      scheduleRender();
    },
  });
  boardGroup.add(tabletopProps.group);
  let planar: ReturnType<typeof tablePlanarDie> | undefined;
  const diceSets = seatDice(
    boardGroup, canvas, camera, scheduleRender,
    () => !openingRoll && !reveal && !waitingForRoom && !freeLookEnabled &&
      !latestState?.draggedCard && !latestState?.cameraDrag,
    () => fastMode,
    root => atmosphere.attachGroup(root),
  );
  function syncDice(roll?: OpeningRoll | null) {
    if (!loadedRoom || !latestState || openingRoll) return;
    if (diceSets.sync(matPoses, latestState.playmats ?? [], loadedRoom.roomId,
      !!latestState.roomReversed, roll)) materialsChanged = true;
  }
  const companions = seatPets(
    boardGroup,
    canvas,
    camera,
    activePlaymatAssetBaseUrl ?? "/",
    () => {
      materialsChanged = true;
      boardShadowCheckNeeded = true;
      scheduleRender();
    },
    root => atmosphere.attachGroup(root),
  );

  // Real 3D portrait seals resting directly on the walnut tabletop (zero pedestals/auras).
  const seatSealsRig = options.sealGlbBaseUrl
    ? new SeatSeals3DRig({
        glbBaseUrl: options.sealGlbBaseUrl,
        buildGems: options.buildSealGems,
        onDirty: () => {
          if (seatSealsRig) atmosphere.attachGroup(seatSealsRig.group);
          materialsChanged = true;
          boardShadowCheckNeeded = true;
          forceProject = true;
          scheduleRender();
        },
      })
    : null;
  if (seatSealsRig) {
    boardGroup.add(seatSealsRig.group);
  }

  // Lightweight smoothed telemetry counters
  let metricsFrameCount = 0;
  let metricsCpuSum = 0;
  let metricsWindowStart = performance.now();

  const urlTextures = new Map<string, THREE.Texture>();
  const urlPending = new Map<string, Promise<THREE.Texture | null>>();
  const fallbackTextures = new Map<string, THREE.Texture>();
  const actors = new Map<string, CardActor>();
  // Battlefield actors that left in the latest update. They stay exactly as
  // they were (pose, tap, face, sleeve) until feedback claims them for a
  // departure in the same task; unclaimed ones go before the next frame.
  const leaving = new Map<string, { actor: CardActor; card: LiveSceneCard | undefined }>();
  type HeldDeparture = {
    actor: CardActor;
    card: LiveSceneCard | undefined;
    item: LiveDepartureItem;
    at: number;
    density: number;
    seed: number;
    batchId?: string | undefined;
    batchIndex?: number | undefined;
    batchSize?: number | undefined;
    reason?: string | undefined;
    accentDelaySec?: number | undefined;
  };
  // Claimed cards keep their real mesh until their turn in the sweep (or
  // until a combat hit lands), then hand over to the departure.
  const heldDepartures: HeldDeparture[] = [];
  // Real actors still drawn outside `actors`: held and gliding home.
  const departing = new Set<CardActor>();
  const markerGeometry = new THREE.PlaneGeometry(1, 1);
  const exileMarkers = new Map<string, ReturnType<typeof createExileMarker>>();
  const seatPlaymatGroup = new THREE.Group();
  seatPlaymatGroup.name = "spellwake-seat-playmats";
  boardGroup.add(seatPlaymatGroup);
  const PLAYMAT_UNIT_W = 24 / 14;
  const PLAYMAT_UNIT_H = 1;
  // Preserve the contact plane used by the cards, pets and seat props.
  const seatShapes = new Map<PlaymatEdgeStyle["kind"], PlaymatGeometry>();
  function seatShape(kind: PlaymatEdgeStyle["kind"]): PlaymatGeometry {
    const cached = seatShapes.get(kind);
    if (cached) return cached;
    const shape = createPlaymatGeometry(PLAYMAT_UNIT_W, PLAYMAT_UNIT_H, 0.076, kind);
    ownGeo(shape.face);
    ownGeo(shape.backing);
    seatShapes.set(kind, shape);
    return shape;
  }
  const seatMatBaseMat = ownMat(
    createPlaymatBackingMaterial(microDetail.neopreneRubberNormal),
  );
  const playmatGlintTime = { value: 0 };
  const playmatPbrLoader = new THREE.TextureLoader();
  playmatPbrLoader.setCrossOrigin("anonymous");
  const playmatRawImgCache = new Map<string, Promise<HTMLImageElement | null>>();
  const playmatPbrTexCache = new Map<string, THREE.Texture>();
  const playmatCompositeCache = new Map<
    string,
    Promise<{
      normalMap: THREE.Texture | null;
      roughnessMap: THREE.Texture | null;
      aoMap: THREE.Texture | null;
    } | null>
  >();

  const loadPlaymatImage = (url: string): Promise<HTMLImageElement | null> => {
    const existing = playmatRawImgCache.get(url);
    if (existing) return existing;
    const p = new Promise<HTMLImageElement | null>((resolve) => {
      if (typeof Image === "undefined") {
        resolve(null);
        return;
      }
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => resolve(img);
      img.onerror = () => resolve(null);
      img.src = url;
    });
    playmatRawImgCache.set(url, p);
    return p;
  };

  const loadPlaymatDirectTex = (url: string, isColor: boolean): THREE.Texture => {
    const key = `${url}|${isColor ? "c" : "l"}`;
    const cached = playmatPbrTexCache.get(key);
    if (cached) return cached;
    const tex = ownTex(
      playmatPbrLoader.load(url, () => {
        if (!lifetime.disposed) scheduleRender();
      }),
    );
    tex.colorSpace = isColor ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    tex.anisotropy = Math.min(8, maxAnisotropy);
    playmatPbrTexCache.set(key, tex);
    return tex;
  };

  const resolvePlaymatPbrMaps = (
    surface: PlaymatPbrSurfaceFamily,
    edge: PlaymatPbrEdgeFamily | null,
    baseUrl: string,
  ): Promise<{
    normalMap: THREE.Texture | null;
    roughnessMap: THREE.Texture | null;
    aoMap: THREE.Texture | null;
  } | null> => {
    const key = `${baseUrl}|${surface}|${edge ?? "none"}`;
    const existing = playmatCompositeCache.get(key);
    if (existing) return existing;
    const p = (async () => {
      if (!edge) {
        return {
          normalMap: loadPlaymatDirectTex(
            `${baseUrl}materials/playmats/${surface}_normal.png`,
            false,
          ),
          roughnessMap: loadPlaymatDirectTex(
            `${baseUrl}materials/playmats/${surface}_roughness.png`,
            false,
          ),
          aoMap: loadPlaymatDirectTex(
            `${baseUrl}materials/playmats/${surface}_ao.png`,
            false,
          ),
        };
      }
      const [sNorm, sRough, sAo, eNorm, eRough, eAo] = await Promise.all([
        loadPlaymatImage(`${baseUrl}materials/playmats/${surface}_normal.png`),
        loadPlaymatImage(`${baseUrl}materials/playmats/${surface}_roughness.png`),
        loadPlaymatImage(`${baseUrl}materials/playmats/${surface}_ao.png`),
        loadPlaymatImage(`${baseUrl}materials/playmats/${edge}_normal.png`),
        loadPlaymatImage(`${baseUrl}materials/playmats/${edge}_roughness.png`),
        loadPlaymatImage(`${baseUrl}materials/playmats/${edge}_ao.png`),
      ]);
      if (lifetime.disposed) return null;
      if (!sNorm || !sRough || !sAo || !eNorm || !eRough || !eAo) {
        console.error("Missing playmat maps", surface, edge);
        return null;
      }
      const makeLinearCanvasTex = (c: HTMLCanvasElement): THREE.Texture => {
        const t = ownTex(new THREE.CanvasTexture(c));
        t.colorSpace = THREE.NoColorSpace;
        t.anisotropy = Math.min(8, maxAnisotropy);
        t.needsUpdate = true;
        return t;
      };
      return {
        normalMap: makeLinearCanvasTex(
          compositePlaymatEdgeCanvas(sNorm, eNorm, eNorm, "normal"),
        ),
        roughnessMap: makeLinearCanvasTex(
          compositePlaymatEdgeCanvas(sRough, eRough, eNorm, "roughness"),
        ),
        aoMap: makeLinearCanvasTex(
          compositePlaymatEdgeCanvas(sAo, eAo, eNorm, "ao"),
        ),
      };
    })();
    playmatCompositeCache.set(key, p);
    return p;
  };

  const seatPlaymats = new Map<
    string,
    {
      group: THREE.Group;
      mat: THREE.MeshPhysicalMaterial;
      tex: THREE.Texture;
      metallicTex?: THREE.Texture;
      cancel: () => void;
      seatIndex: number;
      isViewer: boolean;
      playmatId: string | null | undefined;
      playmatEffectId: string | undefined;
      playmatEffectSeed: number | undefined;
      finish: PlaymatFinish | undefined;
      cosmeticVersion: number;
    }
  >();

  function removeSeatPlaymat(seatId: string): void {
    const entry = seatPlaymats.get(seatId);
    if (!entry) return;
    seatPlaymats.delete(seatId);
    entry.cancel();
    entry.group.removeFromParent();
    ownedMaterials.delete(entry.mat);
    entry.mat.dispose();
    ownedTextures.delete(entry.tex);
    entry.tex.dispose();
    if (entry.metallicTex) {
      ownedTextures.delete(entry.metallicTex);
      entry.metallicTex.dispose();
    }
  }

  function scheduleRender(): void {
    if (lifetime.disposed) return;
    window.clearTimeout(rimTimer);
    dirty = true;
    if (rafId !== 0) return;
    lastTick = performance.now();
    rafId = requestAnimationFrame(renderFrame);
  }

  orbitControls.addEventListener("change", () => {
    if (freeLookEnabled && !lifetime.disposed) {
      scheduleRender();
    }
  });

  function syncAtmosphere() {
    atmosphere.sync(
      activeLightingMode === "baked" ? loadedRoom?.roomId : undefined,
      matPoses,
      latestState?.roomReversed,
    );
  }

  function syncEnvironmentAndLighting(): void {
    syncAtmosphere();
    backdrop.setHex(loadedRoom?.roomId === "floating-islands" ? ISLAND_HORIZON : 0x0c0a08);
    keyLight.shadow.needsUpdate = true;
    const hasRoom = loadedRoom !== null;
    const isBaked = activeLightingMode === "baked";

    shadowCatcher.visible = hasRoom && isBaked && activeProfile.shadowsEnabled;

    syncPixelRatio();
    renderer.shadowMap.enabled = activeProfile.shadowsEnabled;
    keyLight.castShadow = activeProfile.shadowsEnabled;
    if (
      activeProfile.shadowMapSize > 0 &&
      keyLight.shadow.mapSize.x !== activeProfile.shadowMapSize
    ) {
      keyLight.shadow.mapSize.set(
        activeProfile.shadowMapSize,
        activeProfile.shadowMapSize,
      );
      keyLight.shadow.map?.dispose();
      keyLight.shadow.map = null;
    }

    if (hasRoom && loadedRoom) {
      scene.environment =
        isBaked
          ? loadedRoom.envTexture
          : studioTexture();
      scene.environmentRotation.set(0, loadedRoom.envRotationY + roomContainer.rotation.y, 0);
      scene.environmentIntensity = isBaked ? 0.65 : 0.4;
      hemiLight.visible = !isBaked;
      fillLight.visible = !isBaked;
      keyLight.intensity = isBaked ? 1.15 : 1.45;
      renderer.toneMapping = isBaked
        ? (THREE.AgXToneMapping ?? THREE.ACESFilmicToneMapping)
        : THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = isBaked ? 1.02 : 0.96;
      loadedRoom.applySettings(activeProfile, activeLightingMode);
      loadedRoom.alignChairsToSeatCount(activeSeatCount);
    } else {
      scene.environment = waitingForRoom ? null : studioTexture();
      scene.environmentRotation.set(0, 0, 0);
      scene.environmentIntensity = activeProfile.quality === "potato" ? 0 : 0.34;
      hemiLight.visible = true;
      fillLight.visible = true;
      keyLight.intensity = 1.05;
      renderer.toneMapping = THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = 0.9;
    }

    vfx.configure({
      enabled: activeProfile.vfxEnabled,
      reducedMotion,
    });
    lifecycleFx.configure({
      vfxEnabled: activeProfile.vfxEnabled,
      reducedMotion,
      fastMode,
    });
  }

  function resolveSleeveTintHex(spec: CosmeticSleeve3DSpec | null): number {
    if (!spec) return 0x182233;
    switch (spec.finishKind) {
      case "solid-color-matte":
      case "solid-color-gloss":
        return spec.solidHex ?? 0x88101c;
      case "charcoal-default-matte":
      case "charcoal-default-gloss":
        return 0x171a21;
      case "premium-pbr":
        return spec.premiumSlug
          ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug].stockHex
          : 0x11141d;
      case "patreon-print":
        return spec.patreonTier
          ? PATREON_SLEEVE_CONFIGS[spec.patreonTier].stockHex
          : 0x171d2c;
      case "bare-card":
        return isPatreonTierSlug(spec.defaultBackStyle)
          ? PATREON_SLEEVE_CONFIGS[spec.defaultBackStyle].stockHex
          : 0x182233;
      case "clear-rigid-toploader":
        return 0xdceeff;
      default:
        return 0x182233;
    }
  }

  let holderTemplate: THREE.Group | null = null;
  const collectorLight = { uTime: { value: 0 } };
  const panelLoader = new THREE.TextureLoader(new THREE.LoadingManager(
    () => scheduleRender(),
    undefined,
    (url) => console.error("Unable to load sleeve texture", url),
  ));

  // Each match owns one texture pair per equipped finish, across all seats and wear seeds.
  const films = new Map<SleeveFilmKind, SleeveFilm>();
  function filmFor(kind: SleeveFilmKind) {
    const cached = films.get(kind);
    if (cached) return cached;
    const film = loadSleeveFilm(kind, (url) => ownTex(panelLoader.load(url)));
    films.set(kind, film);
    return film;
  }

  const printTextures = new Map<string, THREE.Texture>();
  function loadPrint(url: string) {
    const cached = printTextures.get(url);
    if (cached) return cached;
    const texture = ownTex(panelLoader.load(url));
    texture.anisotropy = maxAnisotropy;
    printTextures.set(url, texture);
    return texture;
  }

  const wearMaps = new Map<WearStock, THREE.Texture>();
  function wearMap(stock: WearStock) {
    const cached = wearMaps.get(stock);
    if (cached) return cached;
    const texture = ownTex(panelLoader.load(wearMapUrl(stock), configureWearMap));
    wearMaps.set(stock, texture);
    return texture;
  }

  // Share the expensive textures and material programs within a deck.
  function createDeckSurface(deck: LiveSceneCard["deck"]) {
    const viewer = deck?.viewer ?? true;
    const holder = deck ? deck.sleeve : activeSleeveSpec;
    const bare = holder === null;
    const spec = deck ? deck.back : activeBackSpec;
    const isToploader = holder?.finishKind === "clear-rigid-toploader";
    const finish = deck?.finish ?? activeSleeveFinish;
    // Resolve equipped Card Effect and Sleeve Effect (Near Mint bypasses wear cleanly).
    const resolvedCardEffect =
      deck?.cardEffect ?? (viewer ? options.cardEffect : undefined);
    const resolvedSleeveEffect =
      deck?.sleeveEffect ?? (viewer ? options.sleeveEffect : undefined);
    const cardSpec = cardWearTierSpec(resolvedCardEffect?.tier ?? "nm");
    const sleeveSpec = sleeveWearTierSpec(
      !bare ? (resolvedSleeveEffect?.tier ?? "nm") : "nm",
    );
    const hasCardWear = cardSpec.wear > 0.001 || cardSpec.bend > 0.001;
    const hasSleeveWear =
      sleeveSpec.cornerBend > 0.001 ||
      sleeveSpec.grimeHaze > 0.001 ||
      sleeveSpec.lipWave > 0.001;
    const cardWearSeed = normalizeWearSeed(
      resolvedCardEffect?.seed,
      cardSpec.defaultSeed || 456,
    );
    const sleeveWearSeed = normalizeWearSeed(
      resolvedSleeveEffect?.seed,
      sleeveSpec.defaultSeed || 523,
    );
    const effectiveStackLayerStep =
      STACK_LAYER_STEP * (1 + (hasSleeveWear ? sleeveSpec.lipWave * 0.22 : 0));

    const sleeveWearProfile = hasSleeveWear
      ? createSleeveWearProfile(sleeveWearSeed)
      : null;
    const wornBoardSleeveGeos = sleeveWearProfile
      ? createWornSleeveGeometries(
          sleeveWearProfile,
          sleeveSpec.cornerBend,
          sleeveSpec.lipWave,
          false,
        )
      : null;
    const wornDeckSleeveGeos = sleeveWearProfile
      ? createWornSleeveGeometries(
          sleeveWearProfile,
          sleeveSpec.cornerBend,
          sleeveSpec.lipWave,
          true,
        )
      : null;
    if (wornBoardSleeveGeos) {
      ownGeo(wornBoardSleeveGeos.frontFilm);
      ownGeo(wornBoardSleeveGeos.backFace);
      ownGeo(wornBoardSleeveGeos.seam);
    }
    if (wornDeckSleeveGeos) {
      ownGeo(wornDeckSleeveGeos.frontFilm);
      ownGeo(wornDeckSleeveGeos.backFace);
      ownGeo(wornDeckSleeveGeos.seam);
    }
    const isBandStack = !sleeveWearProfile;
    const deckLayerGeo = sleeveWearProfile
      ? ownGeo(
          createNestedSleeveStackPlate(
            sleeveWearProfile,
            sleeveSpec.cornerBend,
            sleeveSpec.lipWave,
          ),
        )
      : deckBandGeo;

    const cardProfile = hasCardWear ? createCardWearProfile(cardWearSeed) : null;
    const cardWear = cardProfile ? paperWear(wearMap("paper"), cardProfile, cardSpec) : null;
    const sleeveWear = sleeveWearProfile
      ? filmWear(wearMap("film"), sleeveWearProfile, sleeveSpec)
      : null;
    // The table compresses the physical curl to keep adjacent cards stackable.
    // The surface still gets the full crease depth at every grade.
    const folded = bare && cardProfile && cardSpec.bend
      ? createWearCardGeometry(cardProfile, cardSpec.bend * 0.06, 0.0096 * CARD_THICKNESS_SCALE, true)
      : null;
    if (folded) {
      ownGeo(folded.front);
      ownGeo(folded.back);
      if (folded.edge) ownGeo(folded.edge);
    }

    const stockMat = ownMat(
      new THREE.MeshStandardMaterial({
        color: hasCardWear
          ? new THREE.Color(
              0.55 + cardSpec.wear * 0.14,
              0.54 + cardSpec.wear * 0.08,
              0.49 + cardSpec.wear * 0.01,
            )
          : 0x8c8a7d,
        roughness: 0.92,
      }),
    );
    const kind = sleeveFilmKind(holder);
    const isMatte = kind ? kind === "matte" : finish === "matte";
    const sleeveTintHex = resolveSleeveTintHex(holder);
    const sleeveStockMat = ownMat(
      new THREE.MeshStandardMaterial({
        color: sleeveTintHex,
        roughness: isMatte ? 0.68 : 0.36,
        normalMap: kind ? filmFor(kind).normal : null,
        normalScale: new THREE.Vector2().setScalar(isMatte ? 0.14 : 0.05),
      }),
    );
    const sleeveSeamColor = new THREE.Color(sleeveTintHex).multiplyScalar(1.1);
    if (hasSleeveWear) {
      sleeveSeamColor.lerp(
        new THREE.Color(0x4a525c),
        sleeveSpec.grimeHaze * 0.25,
      );
    }
    const sleeveSeamMat = ownMat(
      new THREE.MeshPhysicalMaterial({
        color: sleeveSeamColor,
        roughness: isMatte ? 0.54 : 0.22,
        specularIntensity: 0.35,
        side: THREE.DoubleSide,
      }),
    );
    const sleeveFrontMat = ownMat(
      new THREE.MeshPhysicalMaterial({
        color: hasSleeveWear ? 0xf4f8ff : 0xffffff,
        transparent: true,
        opacity: hasSleeveWear ? 0.04 : 0.035,
        roughness: hasSleeveWear ? 0.1 : 0.22,
        clearcoat: hasSleeveWear ? 0.85 : 0.22,
        clearcoatRoughness: hasSleeveWear ? 0.1 : 0.24,
        depthWrite: false,
      }),
    );
    if (sleeveWear) applyWear(sleeveFrontMat, sleeveWear, false);
    const deckLayerColor = new THREE.Color(bare ? 0x8c8a7d : sleeveTintHex);
    if (hasSleeveWear) {
      deckLayerColor.lerp(
        new THREE.Color(0x3a434f),
        sleeveSpec.grimeHaze * 0.45,
      );
    }
    const deckLayerMat = ownMat(
      new THREE.MeshStandardMaterial({
        color: deckLayerColor,
        roughness: 0.72,
        normalMap: microDetail.deckStackEdgeNormal,
        normalScale: new THREE.Vector2(0.45, 0.45),
      }),
    );

    // The printed back is only 0.0003 units above the opaque sleeve stock.
    // Separate the surfaces by depth-buffer steps even at full-table distance.
    const printedBackDepth = {
      polygonOffset: true,
      polygonOffsetFactor: -1,
      polygonOffsetUnits: -4,
    };
    const sleeveBackMat = ownMat(
      new THREE.MeshPhysicalMaterial({
        ...printedBackDepth,
        color: 0x192538,
        specularIntensity: 0.3,
      }),
    );
    const fk = spec?.finishKind;
    if (!bare) deckLayerMat.color.setHex(sleeveTintHex);
    const premiumCfg =
      fk === "premium-pbr" && spec?.premiumSlug
        ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug]
        : null;
    const patreonCfg =
      fk === "patreon-print" && spec?.patreonTier
        ? PATREON_SLEEVE_CONFIGS[spec.patreonTier]
        : fk === "bare-card" && isPatreonTierSlug(spec?.defaultBackStyle)
          ? PATREON_SLEEVE_CONFIGS[spec.defaultBackStyle]
          : null;
    const isHolo =
      spec?.premiumSlug === "prismatic_holo" ||
      spec?.premiumSlug === "opaline_nacre" ||
      spec?.premiumSlug === "cathedral_stained" ||
      spec?.premiumSlug === "prism_mosaic" ||
      Boolean(patreonCfg?.isHolo);
    const isMetallic =
      fk === "premium-pbr" ||
      fk === "patreon-print" ||
      spec?.defaultBackStyle === "spellwake-gilded-store" ||
      isPatreonTierSlug(spec?.defaultBackStyle);
    const isGloss =
      !isMatte ||
      (premiumCfg !== null && !premiumCfg.isMatte) ||
      (patreonCfg !== null && !patreonCfg.isMatte);

    sleeveBackMat.roughness = sleeveWear
      ? 0.58
      : isMetallic
        ? 0.28
        : isGloss
          ? 0.16
          : 0.64;
    sleeveBackMat.metalness = isMetallic ? 0.45 : isHolo ? 0.35 : 0.02;
    sleeveBackMat.clearcoat = isToploader
      ? 1.0
      : isGloss || isHolo
        ? 0.92
        : isMetallic
          ? 0.52
          : 0.12;
    sleeveBackMat.clearcoatRoughness = isGloss || isToploader ? 0.06 : 0.42;
    sleeveBackMat.iridescence = isHolo ? 0.95 : 0;
    sleeveBackMat.iridescenceIOR = 1.48;
    sleeveBackMat.iridescenceThicknessRange = [200, 640];
    sleeveBackMat.envMapIntensity = isMetallic || isHolo ? 0.85 : 0.34;
    sleeveBackMat.needsUpdate = true;

    sleeveFrontMat.clearcoat = isToploader
      ? 1.0
      : hasSleeveWear
        ? 0.85
        : 0.28;
    sleeveFrontMat.opacity = isToploader
      ? 0.14
      : hasSleeveWear
        ? 0.04
        : 0.035;
    sleeveFrontMat.color.setHex(
      isToploader ? 0xeef6ff : hasSleeveWear ? 0xf4f8ff : 0xffffff,
    );
    sleeveFrontMat.needsUpdate = true;

    // The visible reverse and the physical sleeve are independent for clear holders.
    // Keep the wear shader and its uniforms scoped to this deck.
    const cancelPaints: Array<() => void> = [];
    function reverseMaterial(
      spec: CosmeticSleeve3DSpec | null,
      sleeveBackMat: THREE.MeshPhysicalMaterial,
      wear: WearSurface | null,
    ) {
      let reverse: THREE.Material = sleeveBackMat;
      const filmKind = sleeveFilmKind(spec);
      const pressed = specialtyFinish(spec?.premiumSlug);
      const collector = spec?.defaultBackStyle === "spellwake-gilded-store"
        ? "spellwake_gilded_flagship"
        : spec?.premiumSlug;
      if (!spec) {
        sleeveBackMat.visible = false;
      } else if (filmKind) {
        sleeveBackMat.iridescence = 0;
        applyOpaqueSleeve(sleeveBackMat, spec, filmFor(filmKind), collectorLight, loadPrint);
      } else if (pressed) {
        const load = (url: string) => {
          const texture = ownTex(panelLoader.load(url));
          texture.anisotropy = maxAnisotropy;
          return texture;
        };
        reverse = ownMat(specialtyMaterial(
          pressed.mode,
          load(pressed.ink),
          load(pressed.relief),
          wear,
        ));
        Object.assign(reverse, printedBackDepth);
      } else if (spec.defaultBackStyle === "spellwake-midnight-default") {
        applyMidnightPrint(sleeveBackMat, "back", loadPrint);
      } else if (isPatreonTierSlug(spec.defaultBackStyle)) {
        applyPatreonPrint(sleeveBackMat, spec.defaultBackStyle, "back", loadPrint, collectorLight);
      } else if (isCardBackPrint(spec.defaultBackStyle)) {
        applyCardBackPrint(sleeveBackMat, spec.defaultBackStyle, panelLoader, ownTex);
      } else if (collector) {
        const material = ownMat(new THREE.MeshPhysicalMaterial(printedBackDepth));
        applyCollectorPbr(material, collector, panelLoader, ownTex, collectorLight);
        reverse = material;
      } else {
        const panel = document.createElement("canvas");
        panel.width = 600;
        panel.height = 840;
        const ctx = panel.getContext("2d");
        if (ctx) {
          const texture = ownTex(new THREE.CanvasTexture(panel));
          texture.colorSpace = THREE.SRGBColorSpace;
          texture.anisotropy = maxAnisotropy;
          sleeveBackMat.color.setHex(0xffffff);
          sleeveBackMat.map = texture;
          cancelPaints.push(paintCosmeticSleeve2D(ctx, panel.width, panel.height, spec, {
            magicBackUrl: options.magicBackUrl,
            onReady: () => {
              if (lifetime.disposed) return;
              texture.needsUpdate = true;
              scheduleRender();
            },
          }));
        }
      }
      if (wear && reverse instanceof THREE.MeshPhysicalMaterial) applyWear(reverse, wear, true);
      return reverse;
    }

    const print = reverseMaterial(spec, sleeveBackMat, bare || isToploader ? cardWear : sleeveWear);
    let reverse = print;
    let backing: THREE.Material | null = null;
    if (isToploader && sleeveWear) {
      const clearFilm = ownMat(new THREE.MeshPhysicalMaterial({
        transparent: true, depthWrite: false, roughness: 0.1, clearcoat: 0.85,
      }));
      applyWear(clearFilm, sleeveWear, true);
      reverse = clearFilm;
      backing = print;
    } else if (!bare && !isToploader && sleeveSpec.id === "unplayable" && deck?.printedBack) {
      backing = reverseMaterial(
        deck.printedBack,
        ownMat(new THREE.MeshPhysicalMaterial({ roughness: 0.38 })),
        cardWear,
      );
    }
    // Leave the printed face and its transparent front film in neutral light.
    for (const layer of [stockMat, sleeveSeamMat, sleeveStockMat, print, backing]) {
      if (layer) atmosphere.attach(layer, true);
    }
    atmosphere.attach(deckLayerMat);
    return {
      bare,
      isToploader,
      stockMat,
      sleeveSeamMat,
      sleeveStockMat,
      sleeveBackMat: reverse,
      sleeveFrontMat,
      wornDeckSleeveGeos,
      wornBoardSleeveGeos,
      isBandStack,
      deckLayerGeo,
      deckLayerMat,
      folded,
      cardWear,
      backing,
      hasCardWear,
      hasSleeveWear,
      sleeveSpec,
      effectiveStackLayerStep,
      cancel: () => cancelPaints.forEach((cancel) => cancel()),
    };
  }
  type DeckSurface = ReturnType<typeof createDeckSurface>;
  const deckSurfaces = new Map<string, DeckSurface>();
  function surfaceFor(deck: LiveSceneCard["deck"]) {
    const id = deck
      ? [
          deck.viewer,
          deck.sleeve?.id,
          deck.back?.id,
          deck.printedBack?.id,
          deck.finish,
          deck.cardEffect?.tier,
          deck.cardEffect?.seed,
          deck.sleeveEffect?.tier,
          deck.sleeveEffect?.seed,
        ].join("|")
      : ["default", activeSleeveSpec?.id, activeBackSpec?.id, activeSleeveFinish].join("|");
    let surface = deckSurfaces.get(id);
    if (!surface) {
      surface = createDeckSurface(deck);
      deckSurfaces.set(id, surface);
    }
    return { id, surface };
  }
  const MAX_URL_TEXTURES = 240;
  const MAX_FALLBACK_TEXTURES = 120;

  function isLiveActor(actor: CardActor): boolean {
    return (
      actors.get(actor.key) === actor ||
      pileActors.get(actor.key) === actor ||
      castingActor === actor ||
      pendingCastingHandoff?.actor === actor ||
      Array.from(pendingHandHandoffs.values()).some((e) => e.actor === actor) ||
      stackActors.get(actor.key) === actor ||
      openingActors.get(actor.key) === actor ||
      decisionActors.get(actor.key) === actor ||
      Array.from(transientTravelActors.values()).some((e) => e.actor === actor) ||
      Array.from(collapsingPileActors.values()).some((e) => e.actor === actor)
    );
  }

  function evictOldestUnusedTexture(
    cache: Map<string, THREE.Texture>,
    maxEntries: number,
  ): void {
    if (cache.size < maxEntries) return;
    const inUse = new Set<THREE.Texture>();
    const collect = (actor: CardActor) => {
      if (actor.faceMaterial.map) inUse.add(actor.faceMaterial.map);
      if (actor.backFaceMaterial?.map) inUse.add(actor.backFaceMaterial.map);
      if (actor.faceDownOverlayMaterial?.map) inUse.add(actor.faceDownOverlayMaterial.map);
    };
    for (const actor of actors.values()) collect(actor);
    for (const actor of pileActors.values()) collect(actor);
    if (castingActor) collect(castingActor);
    if (pendingCastingHandoff) collect(pendingCastingHandoff.actor);
    for (const entry of pendingHandHandoffs.values()) collect(entry.actor);
    for (const actor of stackActors.values()) collect(actor);
    for (const actor of openingActors.values()) collect(actor);
    for (const actor of decisionActors.values()) collect(actor);
    for (const entry of transientTravelActors.values()) collect(entry.actor);
    for (const entry of collapsingPileActors.values()) collect(entry.actor);
    for (const actor of departing) collect(actor);
    for (const { actor } of leaving.values()) collect(actor);
    for (const [key, tex] of cache.entries()) {
      if (cache.size < maxEntries) break;
      if (inUse.has(tex)) continue;
      cache.delete(key);
      ownedTextures.delete(tex);
      tex.dispose();
    }
  }

  function pruneUnusedBlobTextures(): void {
    let hasBlob = false;
    for (const key of urlTextures.keys()) {
      if (key.startsWith("blob:")) {
        hasBlob = true;
        break;
      }
    }
    if (!hasBlob) return;
    const inUse = new Set<THREE.Texture>();
    const collect = (actor: CardActor) => {
      if (actor.faceMaterial.map) inUse.add(actor.faceMaterial.map);
      if (actor.backFaceMaterial?.map) inUse.add(actor.backFaceMaterial.map);
      if (actor.faceDownOverlayMaterial?.map) inUse.add(actor.faceDownOverlayMaterial.map);
    };
    for (const actor of actors.values()) collect(actor);
    for (const actor of pileActors.values()) collect(actor);
    if (castingActor) collect(castingActor);
    for (const actor of stackActors.values()) collect(actor);
    for (const actor of openingActors.values()) collect(actor);
    for (const actor of decisionActors.values()) collect(actor);
    for (const entry of transientTravelActors.values()) collect(entry.actor);
    for (const entry of collapsingPileActors.values()) collect(entry.actor);
    for (const actor of departing) collect(actor);
    for (const { actor } of leaving.values()) collect(actor);
    for (const [key, tex] of urlTextures.entries()) {
      if (!key.startsWith("blob:") || inUse.has(tex)) continue;
      urlTextures.delete(key);
      ownedTextures.delete(tex);
      tex.dispose();
    }
  }

  function fallbackTextureFor(fallback: LiveCardFallback): THREE.Texture {
    const cacheKey = `${fallback.name}|${fallback.typeLine ?? ""}|${fallback.rulesText ?? ""}|${fallback.stats ?? ""}`;
    const existing = fallbackTextures.get(cacheKey);
    if (existing) {
      fallbackTextures.delete(cacheKey);
      fallbackTextures.set(cacheKey, existing);
      return existing;
    }
    evictOldestUnusedTexture(fallbackTextures, MAX_FALLBACK_TEXTURES);
    const created = ownTex(createFallbackCardTexture(fallback));
    created.anisotropy = maxAnisotropy;
    fallbackTextures.set(cacheKey, created);
    return created;
  }

  function requestFaceTexture(
    url: string,
    actor: CardActor,
    sourceKey: string,
    print: TablePrint | undefined,
    fallback: LiveCardFallback | undefined,
  ): void {
    const bind = (texture: THREE.Texture | null): void => {
      if (lifetime.disposed || !isLiveActor(actor) ||
          actor.faceSourceKey !== sourceKey) return;
      const face = texture ?? (fallback && fallbackTextureFor(fallback));
      if (!face || actor.faceMaterial.map === face) return;
      actor.faceMaterial.map = face;
      materialsChanged = true;
      actor.faceMaterial.color.setHex(0xffffff);
      actor.faceMaterial.needsUpdate = true;
      if (texture && print && print.finish !== "nonfoil") {
        actor.releaseFoil = attachTableFoil(actor.faceMaterial, texture, print, scheduleRender);
      }
      scheduleRender();
    };
    const cached = urlTextures.get(url);
    if (cached) {
      urlTextures.delete(url);
      urlTextures.set(url, cached);
      bind(cached);
      return;
    }
    void loadFaceTexture(url).then(bind);
  }

  function loadFaceTexture(url: string) {
    let promise = urlPending.get(url);
    if (!promise) {
      const attemptLoad = async (triesLeft: number): Promise<THREE.Texture | null> => {
        try {
          const rawTex = await textureLoader.loadAsync(url);
          if (lifetime.disposed) {
            rawTex.dispose();
            return null;
          }
          evictOldestUnusedTexture(urlTextures, MAX_URL_TEXTURES);
          const tex = cleanThreeTextureCorners(rawTex);
          tex.colorSpace = THREE.SRGBColorSpace;
          tex.anisotropy = maxAnisotropy;
          ownTex(tex);
          urlTextures.set(url, tex);
          return tex;
        } catch (error: unknown) {
          if (lifetime.disposed) return null;
          if (triesLeft > 0) {
            const delayMs = triesLeft === 2 ? 500 : 1500;
            await new Promise((resolve) => setTimeout(resolve, delayMs));
            if (lifetime.disposed) return null;
            return attemptLoad(triesLeft - 1);
          }
          console.error("Card face failed to load", error);
          return null;
        }
      };
      promise = attemptLoad(2).finally(() => urlPending.delete(url));
      urlPending.set(url, promise);
    }
    return promise;
  }

  function syncActorRenderOrders(actor: CardActor): void {
    const fg = actor.currentSpace === "foreground";
    actor.rimMesh.renderOrder = fg ? 13 : 1;
    if (actor.frontFilmLayer) {
      actor.frontFilmLayer.renderOrder = fg ? 14 : 2;
    }
    if (actor.faceDownOverlayMesh) {
      actor.faceDownOverlayMesh.renderOrder = fg ? 15 : 3;
    }
  }

  function syncActorShadows(actor: CardActor): void {
    const onTable = actor.currentSpace === "world";
    actor.shadowMesh.castShadow = onTable;
    actor.shadowMesh.receiveShadow = onTable;
    syncActorRenderOrders(actor);
  }

  function clearCastingState(): void {
    castingActor = null;
    activeCasting = null;
    castingOriginPileKey = null;
    castingSubmittedFromKey = null;
    castingVisualId = null;
    castingFaceUrl = undefined;
    castingFallbackName = undefined;
  }

  function syncDragGripState(
    current: CardDragGripState | null,
    key: string | null,
    x: number,
    y: number,
  ): CardDragGripState | null {
    if (!key) return null;
    if (current && current.visualId === key) {
      return current;
    }
    const created = createCardDragGripState({
      visualId: key,
      pointerId: 0,
      clientX: x,
      clientY: y,
    });
    created.held = true;
    return created;
  }

  function applyDragGripOrientation(
    targetQuat: THREE.Quaternion,
    baseQuat: THREE.Quaternion,
    grip: CardDragGripState | null,
    overPlayZone = false,
  ): void {
    targetQuat.copy(baseQuat);
    if (!reducedMotion && grip) {
      _dragSwayEuler.set(grip.pitchRad, grip.yawRad, grip.rollRad, "ZYX");
      _dragSwayQuat.setFromEuler(_dragSwayEuler);
      targetQuat.multiply(_dragSwayQuat);
    }
    if (overPlayZone) {
      targetQuat.multiply(_dragForwardPitchQuat);
    }
    targetQuat.normalize();
  }

  function actorHasLiveInspectEffect(actor: CardActor): boolean {
    return Boolean(
      actor.releaseFoil ||
        actor.releaseBackFoil ||
        (animateRims && actor.rimMesh.visible),
    );
  }

  function resetActorForPool(actor: CardActor): void {
    actor.group.removeFromParent();
    actor.group.visible = false;
    actor.group.position.set(0, 0, 0);
    actor.group.quaternion.identity();
    actor.group.scale.set(1, 1, 1);
    if (actor.stackMesh) {
      actor.stackMesh.removeFromParent();
      actor.stackMesh.dispose();
      actor.stackMesh = null;
    }
    actor.stackCount = 0;
    actor.stackFaceDown = false;
    actor.releaseFoil?.();
    actor.releaseFoil = undefined;
    actor.releaseBackFoil?.();
    actor.releaseBackFoil = undefined;
    if (actor.backFaceMaterial) {
      actor.backFaceMaterial.map = null;
      ownedMaterials.delete(actor.backFaceMaterial);
      actor.backFaceMaterial.dispose();
      actor.backFaceMaterial = null;
    }
    if (actor.backFaceMesh) {
      actor.backFaceMesh.removeFromParent();
      actor.backFaceMesh = null;
    }
    actor.backFaceSourceKey = "";
    if (actor.faceDownOverlayMaterial) {
      actor.faceDownOverlayMaterial.map = null;
      ownedMaterials.delete(actor.faceDownOverlayMaterial);
      actor.faceDownOverlayMaterial.dispose();
      actor.faceDownOverlayMaterial = null;
    }
    if (actor.faceDownOverlayMesh) {
      actor.faceDownOverlayMesh.removeFromParent();
      actor.faceDownOverlayMesh = null;
    }
    actor.faceDownOverlayUrl = "";
    actor.faceMaterial.map = null;
    actor.faceMaterial.color.setHex(0xd8d0be);
    actor.faceMaterial.needsUpdate = true;
    if (actor.faceMesh.geometry === squareFaceGeo) {
      actor.faceMesh.geometry = faceGeo;
    }
    actor.faceMesh.visible = true;
    actor.faceSourceKey = "";
    actor.rimMesh.visible = false;
    actor.sourceGlow.visible = false;
    if (actor.frontFilmLayer) actor.frontFilmLayer.visible = true;
    if (actor.backLayer) actor.backLayer.visible = true;
    if (actor.backingLayer) actor.backingLayer.visible = true;
    actor.key = "";
    actor.visualId = undefined;
    actor.stackSourceHandle = undefined;
    actor.decisionOriginKey = undefined;
    actor.motionMode = "normal";
    actor.travelLifecycle = undefined;
    actor.tappingReason = undefined;
    actor.raised = false;
    actor.hoverAge = 1;
    actor.inspected = false;
    actor.inspectReturning = false;
    actor.inspectAge = 0;
    actor.flipTarget = false;
    actor.flipProgress = 0;
    actor.tapping = false;
    actor.lastRotateDeg = null;
    actor.emergeDelaySec = undefined;
    actor.pileIndex = undefined;
    abandonCombatMotion(actor);
    actor.targetPosition.set(0, 0, 0);
    actor.posVel.set(0, 0, 0);
    actor.targetQuaternion.identity();
    actor.targetScale = 1;
    actor.currentScale = 1;
    actor.thickness = 1;
    actor.faceDown = false;
    actor.initialized = false;
    actor.baseBoardY = BOARD_Y;
    actor.baseBoardPos.set(0, 0, 0);
    actor.baseBoardQuat.identity();
    actor.baseBoardScale = 1;
    pruneUnusedBlobTextures();
  }

  function permanentlyDisposeActor(actor: CardActor): void {
    abandonCombatMotion(actor);
    actor.group.removeFromParent();
    if (actor.stackMesh) {
      actor.stackMesh.removeFromParent();
      actor.stackMesh.dispose();
      actor.stackMesh = null;
    }
    actor.releaseFoil?.();
    actor.releaseFoil = undefined;
    actor.releaseBackFoil?.();
    actor.releaseBackFoil = undefined;
    if (actor.backFaceMaterial) {
      actor.backFaceMaterial.map = null;
      ownedMaterials.delete(actor.backFaceMaterial);
      actor.backFaceMaterial.dispose();
      actor.backFaceMaterial = null;
      actor.backFaceMesh = null;
    }
    if (actor.faceDownOverlayMaterial) {
      actor.faceDownOverlayMaterial.map = null;
      ownedMaterials.delete(actor.faceDownOverlayMaterial);
      actor.faceDownOverlayMaterial.dispose();
      actor.faceDownOverlayMaterial = null;
      actor.faceDownOverlayMesh = null;
    }
    actor.faceMaterial.map = null;
    ownedMaterials.delete(actor.faceMaterial);
    actor.faceMaterial.dispose();
    pruneUnusedBlobTextures();
  }

  const actorPool = new CardActorPool<CardActor>({
    maxPoolSize: 48,
    getSurfaceKey: (actor) => actor.poolBucketKey,
    resetForPool: resetActorForPool,
    disposeActor: permanentlyDisposeActor,
  });

  function disposeActor(actor: CardActor): void {
    actorPool.release(actor);
  }

  function rehydratePooledActor(actor: CardActor, card: LiveSceneCard): void {
    actor.actorInstanceId = ++nextActorInstanceId;
    actor.key = card.key;
    actor.visualId = card.visualId;
    actor.zone = card.zone;
    actor.currentSpace = card.zone === "hand" ? "camera" : "world";
    actor.homeSpace = actor.currentSpace;
    actor.faceDown = card.kind === "back" || card.kind === "library";
    actor.shadowMesh.castShadow = card.zone !== "hand";
    actor.shadowMesh.receiveShadow = card.zone !== "hand";
    actor.group.visible = true;
  }

  function allocateFreshActor(
    card: LiveSceneCard,
    surfaceId: string,
    poolBucketKey: string,
    surface: DeckSurface,
  ): CardActor {
    const {
      bare,
      stockMat,
      sleeveSeamMat,
      sleeveStockMat,
      sleeveBackMat,
      sleeveFrontMat,
      wornDeckSleeveGeos,
      wornBoardSleeveGeos,
      folded,
      cardWear,
      backing,
      hasCardWear,
      hasSleeveWear,
    } = surface;
    const group = new THREE.Group();
    const layers: THREE.Mesh[] = [];
    let shadowMesh: THREE.Mesh;
    let backLayer: THREE.Mesh;
    let frontFilmLayer: THREE.Mesh | null = null;

    const activeWornSleeve =
      card.kind === "library" ? wornDeckSleeveGeos : wornBoardSleeveGeos;
    if (bare) {
      const stockMesh = new THREE.Mesh(folded?.edge ?? stockGeo, stockMat);
      stockMesh.castShadow = card.zone !== "hand";
      stockMesh.receiveShadow = card.zone !== "hand";
      layers.push(stockMesh);
      shadowMesh = stockMesh;

      const printedBack = new THREE.Mesh(folded?.back ?? bareBackGeo, sleeveBackMat);
      layers.push(printedBack);
      backLayer = printedBack;
    } else if (activeWornSleeve) {
      const sleeveSeamMesh = new THREE.Mesh(
        activeWornSleeve.seam,
        sleeveSeamMat,
      );
      layers.push(sleeveSeamMesh);

      const sleeveBackMesh = new THREE.Mesh(
        activeWornSleeve.backFace,
        sleeveBackMat,
      );
      sleeveBackMesh.castShadow = card.zone !== "hand";
      sleeveBackMesh.receiveShadow = card.zone !== "hand";
      layers.push(sleeveBackMesh);
      shadowMesh = sleeveBackMesh;
      backLayer = sleeveBackMesh;
    } else {
      const sleeveStockMesh = new THREE.Mesh(sleeveGeos.stock, sleeveStockMat);
      sleeveStockMesh.castShadow = card.zone !== "hand";
      sleeveStockMesh.receiveShadow = card.zone !== "hand";
      layers.push(sleeveStockMesh);
      shadowMesh = sleeveStockMesh;

      const sleeveSeamMesh = new THREE.Mesh(sleeveGeos.seam, sleeveSeamMat);
      layers.push(sleeveSeamMesh);

      const sleeveBackMesh = new THREE.Mesh(sleeveGeos.backFace, sleeveBackMat);
      layers.push(sleeveBackMesh);
      backLayer = sleeveBackMesh;
    }

    const backingLayer = backing ? new THREE.Mesh(bareBackGeo, backing) : null;
    if (backingLayer) layers.push(backingLayer);

    if (surface.isToploader) {
      holderTemplate ??= createSeamlessRigidToploaderGroup(ownGeo, ownMat);
      const holder = holderTemplate.clone();
      holder.scale.set(1.03, 1.03, CARD_THICKNESS_SCALE);
      group.add(holder);
    }

    // Use MeshStandardMaterial for clean Near Mint faces (matching the subtle clear
    // sleeve sheen in roughness/envMap) and upgrade to MeshPhysicalMaterial when
    // card wear is active.
    const needsSleeveFilm = !bare && (hasSleeveWear || surface.isToploader);
    const faceMaterial: THREE.MeshStandardMaterial = ownMat(
      hasCardWear
        ? new THREE.MeshPhysicalMaterial({
            color: 0xd8d0be,
            roughness: 0.48,
            metalness: 0,
            specularIntensity: 0.24,
            clearcoat: 0.1,
            clearcoatRoughness: 0.34,
            envMapIntensity: 0.3,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          })
        : new THREE.MeshStandardMaterial({
            color: 0xd8d0be,
            roughness: !bare && !needsSleeveFilm ? 0.66 : 0.78,
            metalness: 0,
            envMapIntensity: !bare && !needsSleeveFilm ? 0.2 : 0.12,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          }),
    );
    if (cardWear && faceMaterial instanceof THREE.MeshPhysicalMaterial) {
      applyWear(faceMaterial, cardWear, false);
    }
    const faceMesh = new THREE.Mesh(folded?.front ?? faceGeo, faceMaterial);
    if (!folded) faceMesh.position.z = 0.0096 * CARD_THICKNESS_SCALE;
    group.add(faceMesh);

    if (needsSleeveFilm) {
      const frontFilmMesh = new THREE.Mesh(
        activeWornSleeve ? activeWornSleeve.frontFilm : sleeveGeos.frontFilm,
        sleeveFrontMat,
      );
      if (activeWornSleeve) {
        frontFilmMesh.renderOrder = 2;
      }
      layers.push(frontFilmMesh);
      frontFilmLayer = frontFilmMesh;
    }

    const rimMesh = new THREE.Mesh(rimGeo, sharedRimMaterials.playable);
    rimMesh.position.z = -0.022 * CARD_THICKNESS_SCALE;
    rimMesh.visible = false;
    rimMesh.renderOrder = 1;
    group.add(rimMesh);
    const sourceGlow = new THREE.Mesh(sourceRimGeo, commandGlow);
    sourceGlow.position.z = rimMesh.position.z;
    sourceGlow.visible = false;
    group.add(sourceGlow);
    const actorInstanceId = ++nextActorInstanceId;
    const materialInstanceId = ++nextMaterialInstanceId;
    return {
      actorInstanceId,
      materialInstanceId,
      layers,
      shadowMesh,
      backLayer,
      backingLayer,
      frontFilmLayer,
      sourceGlow,
      key: card.key,
      visualId: card.visualId,
      zone: card.zone,
      motionMode: "normal",
      group,
      surfaceId,
      poolBucketKey,
      faceMesh,
      faceMaterial,
      backFaceMesh: null,
      backFaceMaterial: null,
      backFaceSourceKey: "",
      faceDownOverlayMesh: null,
      faceDownOverlayMaterial: null,
      faceDownOverlayUrl: "",
      rimMesh,
      raised: false,
      hoverAge: 1,
      currentSpace: card.zone === "hand" ? "camera" : "world",
      homeSpace: card.zone === "hand" ? "camera" : "world",
      inspected: false,
      inspectReturning: false,
      inspectAge: 0,
      flipTarget: false,
      flipProgress: 0,
      tapping: false,
      lastRotateDeg: null,
      stackMesh: null,
      stackCount: 0,
      stackFaceDown: false,
      faceSourceKey: "",
      targetPosition: new THREE.Vector3(),
      posVel: new THREE.Vector3(),
      targetQuaternion: new THREE.Quaternion(),
      targetScale: 1,
      currentScale: 1,
      thickness: 1,
      faceDown: card.kind === "back" || card.kind === "library",
      cardWidth: SLEEVE_WIDTH,
      cardHeight: SLEEVE_HEIGHT,
      initialized: false,
      baseBoardY: BOARD_Y,
      baseBoardPos: new THREE.Vector3(),
      baseBoardQuat: new THREE.Quaternion(),
      baseBoardScale: 1,
    };
  }

  function createActor(
    card: LiveSceneCard,
    surfaceId: string,
    surface: DeckSurface,
  ): CardActor {
    const poolBucketKey =
      card.kind === "library" && surface.wornDeckSleeveGeos
        ? `${surfaceId}:worn-library`
        : surfaceId;
    return actorPool.acquire(
      poolBucketKey,
      () => allocateFreshActor(card, surfaceId, poolBucketKey, surface),
      (recycled) => rehydratePooledActor(recycled, card),
    );
  }

  function syncStack(
    actor: CardActor,
    card: LiveSceneCard,
    surface: DeckSurface,
  ): void {
    const {
      isBandStack,
      deckLayerGeo,
      deckLayerMat,
      effectiveStackLayerStep,
      hasSleeveWear,
      sleeveSpec,
    } = surface;
    const desiredPlates =
      (card.kind === "library" || card.kind === "graveyard") &&
      (card.count ?? 1) > 1
        ? Math.min(Math.max(0, (card.count ?? 1) - 1), MAX_STACK_PLATES)
        : 0;
    const faceDown = actor.faceDown;
    if (desiredPlates === actor.stackCount && faceDown === actor.stackFaceDown)
      return;

    actor.stackCount = desiredPlates;
    actor.stackFaceDown = faceDown;

    if (desiredPlates <= 0) {
      if (actor.stackMesh) {
        actor.stackMesh.visible = false;
        actor.stackMesh.count = 0;
      }
      return;
    }

    const maxVisual = isBandStack
      ? MAX_VISUAL_STACK_BANDS
      : MAX_WORN_STACK_PLATES;
    const visualCount = Math.min(desiredPlates, maxVisual);
    let inst = actor.stackMesh;
    if (!inst) {
      inst = new THREE.InstancedMesh(deckLayerGeo, deckLayerMat, maxVisual);
      if (surface.bare)
        inst.scale.set(
          CARD_WIDTH / SLEEVE_WIDTH,
          CARD_HEIGHT / SLEEVE_HEIGHT,
          1,
        );
      inst.castShadow = true;
      inst.receiveShadow = true;
      actor.group.add(inst);
      actor.stackMesh = inst;
    }
    inst.visible = true;
    inst.count = visualCount;

    const stackDir = faceDown ? 1 : -1;
    const jitterScale = hasSleeveWear ? 1 + sleeveSpec.cornerBend * 1.15 : 1;
    const totalHeight = desiredPlates * effectiveStackLayerStep;
    const stepH = totalHeight / visualCount;
    const bandScaleZ = isBandStack ? stepH * 1.04 : 1;
    for (let i = 0; i < visualCount; i++) {
      const j = stackJitter(i);
      const zOffset = isBandStack
        ? (i + 0.5) * stepH
        : (i + 1) * stepH;
      _stackDummy.position.set(
        j.dx * jitterScale,
        j.dz * jitterScale,
        stackDir * (zOffset + 0.024),
      );
      _stackDummy.rotation.set(0, 0, j.rot * jitterScale);
      _stackDummy.scale.set(1, 1, bandScaleZ);
      _stackDummy.updateMatrix();
      inst.setMatrixAt(i, _stackDummy.matrix);
    }
    _stackDummy.scale.set(1, 1, 1);
    inst.instanceMatrix.needsUpdate = true;
    inst.computeBoundingSphere();
  }

  // Keep the resting row in mat space. Camera movement adjusts the 3D meshes
  // and their projected hit areas together, without restarting card motion.
  const rearFaces: {
    rowZ: number; faceY: number; halfDepth: number; offsetZ?: number | undefined;
    position: THREE.Vector3; target?: THREE.Vector3 | undefined;
    extraTarget?: THREE.Vector3 | undefined;
    skipPosition?: (() => boolean) | undefined;
    snap?: boolean | undefined;
  }[] = [];
  function alignRearFaces(pose: TablePose | null, syncing = false) {
    for (const face of rearFaces) {
      const center = pose
        ? alignedRowDepth(pose, face.rowZ, BOARD_Y, face.faceY, face.halfDepth)
        : face.rowZ;
      const z = center + (face.offsetZ ?? 0);
      if (face.target) {
        if (face.target.z === z) continue;
        const delta = z - face.target.z;
        face.target.z = z;
        if (face.extraTarget) face.extraTarget.z += delta;
        // On a state change let the card spring to its new target. A camera
        // change instead moves both positions, keeping any motion in flight.
        if (!face.skipPosition?.() && (!syncing || face.snap)) {
          face.position.z += delta;
        }
        handOnlySync = false;
        boardShadowCheckNeeded = true;
      } else {
        face.position.z = z;
      }
    }
  }

  function applyCamera(pose: TablePose, shakeX = 0, shakeY = 0): void {
    camera.position.set(
      pose.x + shakeX,
      pose.distance * Math.cos(pose.pitch) + shakeY,
      pose.z + pose.distance * Math.sin(pose.pitch),
    );
    camera.up.set(0, 1, 0);
    camera.lookAt(pose.x + shakeX * 0.35, 0, pose.z);
    camera.updateMatrixWorld(true);
  }

  // Input updates often arrive while a glide is running. Only a new frame
  // destination can restart the flight. A grab interrupts it at the visible pose.
  function syncCamera(state: LiveMatchSceneState, cut: boolean): void {
    const next = openingRoll
      ? openingRoll.frame(currentStage.width, currentStage.height, activeFovDeg)
      : frameTable(matPoses, state, activeFovDeg, loadedRoom?.roomId, state.roomReversed);
    const prior = destination;
    destination = next;
    if (openingRoll || cut || reducedMotion || !prior) {
      glide = dragOrigin = null;
      cameraPose = openingRoll
        ? openingRoll.camera(next, activeFovDeg)
        : next;
    } else if (state.cameraDrag && state.tilted) {
      glide = null;
      dragOrigin ??= cameraPose;
      cameraPose = dragTable(
        dragOrigin,
        matPoses,
        currentStage,
        activeFovDeg,
        state.cameraDrag,
      );
    } else if (
      dragOrigin ||
      next.overview !== prior.overview ||
      next.x !== prior.x ||
      next.z !== prior.z ||
      next.distance !== prior.distance ||
      next.pitch !== prior.pitch
    ) {
      const quick = fastMode || Boolean(state.quickCamera);
      glide = planGlide(cameraPose, next, performance.now(), quick);
      dragOrigin = null;
    }
    if (!freeLookEnabled) applyCamera(cameraPose);
  }

  function seatAt(x: number, y: number): string | null {
    if (freeLookEnabled || lifetime.disposed || !currentStage.height)
      return null;
    const point = tablePoint(cameraPose, currentStage, activeFovDeg, x, y);
    return (
      matPoses.find(
        (mat) =>
          Math.abs(point.x - mat.cx) <= mat.mw / 2 &&
          Math.abs(point.z - mat.cz) <= mat.mh / 2,
      )?.seatId ?? null
    );
  }
  let lastChairTargetKey = "";
  let lastHandCount = 0;
  const lastHandIndexByKey = new Map<string, number>();
  let lastHandKeysByIndex: string[] = [];
  const lastCardsByKey = new Map<string, LiveSceneCard>();
  let lastHoverPayingKeys = new Set<string>();
  const _bfTiltQuat = new THREE.Quaternion();
  const _inspectBaseQuat = new THREE.Quaternion();
  const _pileWingQuat = new THREE.Quaternion();
  const _pileZQuat = new THREE.Quaternion();
  const _pileFaceQuat = new THREE.Quaternion();

  function sameInspection(
    a: LivePhysicalInspectionState | null | undefined,
    b: LivePhysicalInspectionState | null | undefined,
  ): boolean {
    if (!a && !b) return true;
    if (!a || !b) return false;
    return (
      a.key === b.key &&
      a.flipped === b.flipped &&
      a.shiftLeftPx === b.shiftLeftPx &&
      a.shiftUpPx === b.shiftUpPx &&
      a.targetWidthPx === b.targetWidthPx
    );
  }

  function sameCardFallback(
    a: LiveCardFallback | undefined,
    b: LiveCardFallback | undefined,
  ): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    return (
      a.name === b.name &&
      a.typeLine === b.typeLine &&
      a.rulesText === b.rulesText &&
      a.stats === b.stats
    );
  }

  function sameTablePrint(
    a: TablePrint | undefined,
    b: TablePrint | undefined,
  ): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    return (
      a.finish === b.finish &&
      a.originalFrame === b.originalFrame &&
      a.neonColor === b.neonColor &&
      a.patternKind === b.patternKind &&
      a.borderColor === b.borderColor &&
      a.squareCorners === b.squareCorners &&
      a.serialNumber === b.serialNumber
    );
  }

  function samePileState(
    a: LivePhysicalPileState | null | undefined,
    b: LivePhysicalPileState | null | undefined,
  ): boolean {
    if (!a && !b) return true;
    if (!a || !b) return false;
    if (
      a.pileKey !== b.pileKey ||
      a.kind !== b.kind ||
      a.seatId !== b.seatId ||
      a.originKey !== b.originKey ||
      a.scrollPosition !== b.scrollPosition ||
      a.hoveredIndex !== b.hoveredIndex ||
      a.inspectedKey !== b.inspectedKey
    ) {
      return false;
    }
    if (a.cards === b.cards) return true;
    if (a.cards.length !== b.cards.length) return false;
    for (let i = 0; i < a.cards.length; i += 1) {
      const ca = a.cards[i]!;
      const cb = b.cards[i]!;
      if (
        ca.key !== cb.key ||
        ca.index !== cb.index ||
        ca.faceDown !== cb.faceDown ||
        ca.faceUrl !== cb.faceUrl ||
        ca.backFaceUrl !== cb.backFaceUrl ||
        ca.landscape !== cb.landscape ||
        ca.playable !== cb.playable ||
        ca.deck !== cb.deck ||
        !sameTablePrint(ca.print, cb.print) ||
        !sameCardFallback(ca.fallback, cb.fallback)
      ) {
        return false;
      }
    }
    return true;
  }

  function sameCastingState(
    a: LivePhysicalCastingCard | null | undefined,
    b: LivePhysicalCastingCard | null | undefined,
  ): boolean {
    if (!a && !b) return true;
    if (!a || !b) return false;
    return (
      a.key === b.key &&
      a.visualId === b.visualId &&
      a.submittedFromKey === b.submittedFromKey &&
      a.activating === b.activating &&
      a.stageCenterX === b.stageCenterX &&
      a.stageCenterY === b.stageCenterY &&
      a.stageWidth === b.stageWidth &&
      a.stageHeight === b.stageHeight &&
      a.faceUrl === b.faceUrl &&
      a.backFaceUrl === b.backFaceUrl &&
      a.originPileKey === b.originPileKey &&
      a.originStagePos?.x === b.originStagePos?.x &&
      a.originStagePos?.y === b.originStagePos?.y &&
      a.originStagePos?.width === b.originStagePos?.width &&
      a.deck === b.deck &&
      sameTablePrint(a.print, b.print) &&
      sameCardFallback(a.fallback, b.fallback)
    );
  }

  function sameStackState(
    a: LivePhysicalStackState | null | undefined,
    b: LivePhysicalStackState | null | undefined,
  ): boolean {
    if (!a && !b) return true;
    if (!a || !b) return false;
    if (
      a.anchorX !== b.anchorX ||
      a.anchorY !== b.anchorY ||
      a.scale !== b.scale ||
      a.cardWidthPx !== b.cardWidthPx ||
      a.cardHeightPx !== b.cardHeightPx ||
      a.titleStepPx !== b.titleStepPx ||
      a.visibleTitles !== b.visibleTitles ||
      a.scrollOffset !== b.scrollOffset ||
      a.folded !== b.folded ||
      a.hoveredStackHandle !== b.hoveredStackHandle ||
      a.selectedStackHandle !== b.selectedStackHandle ||
      a.inspectedStackHandle !== b.inspectedStackHandle
    ) {
      return false;
    }
    if (a.items === b.items) return true;
    if (a.items.length !== b.items.length) return false;
    for (let i = 0; i < a.items.length; i += 1) {
      const ia = a.items[i]!;
      const ib = b.items[i]!;
      if (
        ia.stackHandle !== ib.stackHandle ||
        ia.sourceObjectHandle !== ib.sourceObjectHandle ||
        ia.visualId !== ib.visualId ||
        ia.kind !== ib.kind ||
        ia.isCopy !== ib.isCopy ||
        ia.originKey !== ib.originKey ||
        ia.rim !== ib.rim ||
        ia.faceUrl !== ib.faceUrl ||
        ia.backFaceUrl !== ib.backFaceUrl ||
        ia.deck !== ib.deck ||
        !sameTablePrint(ia.print, ib.print) ||
        !sameCardFallback(ia.fallback, ib.fallback)
      ) {
        return false;
      }
    }
    return true;
  }

  function sameOpeningHandState(
    a: LivePhysicalOpeningHandState | null | undefined,
    b: LivePhysicalOpeningHandState | null | undefined,
  ): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    if (
      a.seatId !== b.seatId ||
      a.mode !== b.mode ||
      a.dealFromLibrary !== b.dealFromLibrary ||
      a.peeking !== b.peeking ||
      a.hoveredKey !== b.hoveredKey ||
      a.draggedCard !== b.draggedCard
    ) {
      return false;
    }
    if (a.cards === b.cards) return true;
    if (a.cards.length !== b.cards.length) return false;
    for (let i = 0; i < a.cards.length; i += 1) {
      const ca = a.cards[i]!;
      const cb = b.cards[i]!;
      if (
        ca.key !== cb.key ||
        ca.visualId !== cb.visualId ||
        ca.faceUrl !== cb.faceUrl ||
        ca.backFaceUrl !== cb.backFaceUrl ||
        ca.selectable !== cb.selectable ||
        ca.selected !== cb.selected ||
        ca.orderIndex !== cb.orderIndex ||
        ca.deck !== cb.deck ||
        !sameTablePrint(ca.print, cb.print) ||
        !sameCardFallback(ca.fallback, cb.fallback)
      ) {
        return false;
      }
    }
    return true;
  }

  function sameDecisionTrayBounds(
    a: LivePhysicalDecisionTrayState["bounds"],
    b: LivePhysicalDecisionTrayState["bounds"],
  ): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    return (
      Math.abs(a.left - b.left) < 0.5 &&
      Math.abs(a.top - b.top) < 0.5 &&
      Math.abs(a.width - b.width) < 0.5 &&
      Math.abs(a.height - b.height) < 0.5
    );
  }

  function sameDecisionTrayState(
    a: LivePhysicalDecisionTrayState | null | undefined,
    b: LivePhysicalDecisionTrayState | null | undefined,
  ): boolean {
    if (a === b) return true;
    if (!a || !b) return false;
    if (
      a.decisionId !== b.decisionId ||
      a.peeking !== b.peeking ||
      a.originPileKey !== b.originPileKey ||
      a.hoveredKey !== b.hoveredKey ||
      a.focusedKey !== b.focusedKey ||
      a.selectedZoneId !== b.selectedZoneId ||
      a.draggedCard !== b.draggedCard ||
      !sameDecisionTrayBounds(a.bounds, b.bounds)
    ) {
      return false;
    }
    if (a.zones === b.zones) return true;
    if (a.zones.length !== b.zones.length) return false;
    for (let zi = 0; zi < a.zones.length; zi += 1) {
      const za = a.zones[zi]!;
      const zb = b.zones[zi]!;
      if (
        za.id !== zb.id ||
        za.label !== zb.label ||
        za.scrollOffset !== zb.scrollOffset
      ) {
        return false;
      }
      if (za.cards === zb.cards) continue;
      if (za.cards.length !== zb.cards.length) return false;
      for (let ci = 0; ci < za.cards.length; ci += 1) {
        const ca = za.cards[ci]!;
        const cb = zb.cards[ci]!;
        if (
          ca.key !== cb.key ||
          ca.visualId !== cb.visualId ||
          ca.faceUrl !== cb.faceUrl ||
          ca.backFaceUrl !== cb.backFaceUrl ||
          ca.faceDown !== cb.faceDown ||
          ca.selected !== cb.selected ||
          ca.disabled !== cb.disabled ||
          ca.rim !== cb.rim ||
          ca.orderIndex !== cb.orderIndex ||
          ca.deck !== cb.deck ||
          !sameTablePrint(ca.print, cb.print) ||
          !sameCardFallback(ca.fallback, cb.fallback)
        ) {
          return false;
        }
      }
    }
    return true;
  }

  function computeHoverPayingSet(state: LiveMatchSceneState): Set<string> {
    const sourceKey = state.draggedCard?.key ?? state.hoveredKey;
    if (!sourceKey) return new Set();
    const card = lastCardsByKey.get(sourceKey);
    if (!card?.hoverPaySources?.length) return new Set();
    return new Set(card.hoverPaySources);
  }

  function syncActorFaceGeometry(actor: CardActor, squareCorners: boolean): void {
    const desiredFaceGeo = squareCorners ? squareFaceGeo : faceGeo;
    if (
      (actor.faceMesh.geometry === faceGeo || actor.faceMesh.geometry === squareFaceGeo) &&
      actor.faceMesh.geometry !== desiredFaceGeo
    ) {
      actor.faceMesh.geometry = desiredFaceGeo;
    }
    if (actor.backFaceMesh) {
      const desiredBackGeo = squareCorners ? squareBareBackGeo : bareBackGeo;
      if (
        (actor.backFaceMesh.geometry === bareBackGeo ||
          actor.backFaceMesh.geometry === squareBareBackGeo) &&
        actor.backFaceMesh.geometry !== desiredBackGeo
      ) {
        actor.backFaceMesh.geometry = desiredBackGeo;
      }
    }
  }

  function buildFaceSourceKey(
    card: LiveSceneCard,
    faceDown: boolean,
    empty: boolean,
    isPhysicallyInspected: boolean,
  ): { key: string; url: string | undefined } {
    const useInspectFace = isPhysicallyInspected && faceDown && Boolean(card.inspectFaceUrl);
    if (empty || (faceDown && !useInspectFace)) {
      return { key: "", url: undefined };
    }
    const url = useInspectFace ? card.inspectFaceUrl : card.faceUrl;
    if (!url) {
      return {
        key: `text:${card.fallback?.name ?? ""}|${card.fallback?.typeLine ?? ""}|${card.fallback?.rulesText ?? ""}|${card.fallback?.stats ?? ""}`,
        url: undefined,
      };
    }
    return {
      key: [
        useInspectFace ? "inspect" : "table",
        url,
        card.print?.finish,
        card.print?.originalFrame,
        card.print?.neonColor,
        card.print?.patternKind,
        card.print?.borderColor,
        card.print?.squareCorners ? "sq" : "",
        card.print?.serialNumber ?? "",
      ].join("|"),
      url,
    };
  }

  function resolveEffectiveRim(
    card: LiveSceneCard,
    isDragged: boolean,
    dragged: LiveDraggedCard | null,
    isHovered: boolean,
    hoverPayingSet: ReadonlySet<string>,
  ): LiveCardRim | null {
    if (isDragged && dragged?.overPlayZone) return "gold";
    if (card.rim) return card.rim;
    if (card.zone === "battlefield") {
      if (
        hoverPayingSet.has(card.key) ||
        card.foldedKeys?.some((folded) => hoverPayingSet.has(folded))
      ) {
        return "gold";
      }
      if (card.activatableRim) return card.activatableRim;
      if (isHovered && card.hoverRim) return card.hoverRim;
    }
    return null;
  }

  function syncActorRim(
    actor: CardActor,
    card: LiveSceneCard,
    isDragged: boolean,
    dragged: LiveDraggedCard | null,
    isHovered: boolean,
    hoverPayingSet: ReadonlySet<string>,
    flame: boolean,
  ): void {
    if (actor.inspected) {
      actor.sourceGlow.visible = false;
      actor.rimMesh.visible = false;
      return;
    }
    actor.sourceGlow.visible = Boolean(card.sourceZone);
    actor.sourceGlow.material = card.sourceZone === "exile" ? exileGlow : commandGlow;
    const rim = resolveEffectiveRim(card, isDragged, dragged, isHovered, hoverPayingSet);
    actor.rimMesh.visible = !!rim && rim !== card.sourceZone;
    const playable = rim === "playable";
    actor.rimMesh.geometry = playable || rim === "gold" || rim === "teal" ? sourceRimGeo : rimGeo;
    if (playable && flame) {
      flameLight ??= makeLight("flame");
      actor.rimMesh.material = flameLight.material;
      boardAnimateRims = true;
      animateRims = true;
    } else if (rim === "gold") {
      actor.rimMesh.material = selectedLight;
    } else if (playable || rim === "teal") {
      actor.rimMesh.material = staticLight;
    } else if (rim) {
      actor.rimMesh.material = sharedRimMaterials[rim];
    }
  }

  function requestBackFaceTexture(
    url: string,
    actor: CardActor,
    sourceKey: string,
    print: TablePrint | undefined,
  ): void {
    const bind = (texture: THREE.Texture | null): void => {
      if (
        lifetime.disposed ||
        !isLiveActor(actor) ||
        actor.backFaceSourceKey !== sourceKey ||
        !actor.backFaceMaterial
      ) {
        return;
      }
      if (!texture || actor.backFaceMaterial.map === texture) return;
      actor.backFaceMaterial.map = texture;
      actor.backFaceMaterial.color.setHex(0xffffff);
      actor.backFaceMaterial.needsUpdate = true;
      materialsChanged = true;
      if (print && print.finish !== "nonfoil") {
        actor.releaseBackFoil?.();
        actor.releaseBackFoil = attachTableFoil(
          actor.backFaceMaterial,
          texture,
          print,
          scheduleRender,
        );
      }
      scheduleRender();
    };
    const cached = urlTextures.get(url);
    if (cached) {
      urlTextures.delete(url);
      urlTextures.set(url, cached);
      bind(cached);
      return;
    }
    void loadFaceTexture(url).then(bind);
  }

  function syncActorInspectFaces(actor: CardActor, card: LiveSceneCard): boolean {
    let dirtyLayers = false;
    const hasDfcBack = Boolean(card.backFaceUrl && !actor.faceDown);
    if (actor.inspected && hasDfcBack && card.backFaceUrl) {
      if (!actor.backFaceMaterial || !actor.backFaceMesh) {
        const backMat = ownMat(
          new THREE.MeshStandardMaterial({
            color: 0xd8d0be,
            roughness: 0.66,
            metalness: 0,
            envMapIntensity: 0.2,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          }),
        );
        const backMesh = new THREE.Mesh(bareBackGeo, backMat);
        actor.group.add(backMesh);
        actor.backFaceMaterial = backMat;
        actor.backFaceMesh = backMesh;
      }
      const nextBackKey = [
        card.backFaceUrl,
        card.print?.finish,
        card.print?.originalFrame,
        card.print?.neonColor,
        card.print?.patternKind,
        card.print?.borderColor,
        card.print?.squareCorners ? "sq" : "",
        card.print?.serialNumber ?? "",
      ].join("|");
      syncActorFaceGeometry(actor, Boolean(card.print?.squareCorners));
      if (actor.backFaceSourceKey !== nextBackKey) {
        actor.releaseBackFoil?.();
        actor.releaseBackFoil = undefined;
        actor.backFaceSourceKey = nextBackKey;
        actor.backFaceMaterial.map = null;
        actor.backFaceMaterial.color.setHex(0xd8d0be);
        actor.backFaceMaterial.needsUpdate = true;
        requestBackFaceTexture(card.backFaceUrl, actor, nextBackKey, card.print);
      }
      actor.backFaceMesh.visible = true;
      // Hide sleeve back while showing the actual reverse face of a DFC during 3D flip.
      if (actor.backLayer && actor.backLayer.visible) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        dirtyLayers = true;
      }
    } else {
      if (actor.backFaceMesh && actor.backFaceMesh.visible) {
        actor.backFaceMesh.visible = false;
      }
      // Show the real equipped sleeve back when inspecting a single-faced card
      // (or when face-down on the table) so 3D tilt reveals authentic thickness & sleeve.
      const showBack = actor.faceDown || actor.inspected;
      if (actor.backLayer && actor.backLayer.visible !== showBack) {
        actor.backLayer.visible = showBack;
        if (actor.backingLayer) actor.backingLayer.visible = showBack;
        dirtyLayers = true;
      }
    }

    // For a viewer-owned face-down permanent (e.g. Morph/Manifest), show its
    // authorized front face on the front mesh while physically inspecting, and
    // deterministically release its foil/face binding on exit.
    if (actor.inspected && actor.faceDown && card.inspectFaceUrl) {
      actor.faceMesh.visible = true;
      const { key: inspectKey, url: inspectUrl } = buildFaceSourceKey(
        card,
        true,
        false,
        true,
      );
      if (actor.faceSourceKey !== inspectKey) {
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.faceSourceKey = inspectKey;
        actor.faceMaterial.map = null;
        actor.faceMaterial.color.setHex(0xd8d0be);
        actor.faceMaterial.needsUpdate = true;
        if (inspectUrl) {
          requestFaceTexture(inspectUrl, actor, inspectKey, card.print, card.fallback);
        }
      }
    } else {
      actor.faceMesh.visible = !actor.faceDown;
      if (actor.faceDown && actor.faceSourceKey !== "") {
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.faceSourceKey = "";
        actor.faceMaterial.map = null;
        actor.faceMaterial.color.setHex(0xd8d0be);
        actor.faceMaterial.needsUpdate = true;
      }
    }

    return dirtyLayers;
  }

  function applyHandRestPose(
    actor: CardActor,
    card: LiveSceneCard,
    handIdx: number,
    handCount: number,
    state: LiveMatchSceneState,
    isHovered: boolean,
    hoveredHandIdx: number | null = null,
  ): void {
    const { width, height } = state.stage;
    const scrimActive = Boolean(
      activeInspection ||
        activePile ||
        activeOpeningHand ||
        activeDecisionTray ||
        inspectScrimOpacity > 0.01,
    );
    const effectiveHover = isHovered && !scrimActive;
    // Derive each layer at its own depth so outer cards do not drift
    // horizontally as the fan grows or the camera visits another board.
    const rawDepth =
      HAND_DEPTH -
      (effectiveHover
        ? 0.48
        : handIdx * Math.min(0.008, 0.4 / Math.max(1, handCount)));
    const depth = scrimActive
      ? Math.max(INSPECT_SCRIM_DEPTH + 0.06, rawDepth)
      : rawDepth;
    // Lift from the fan at the same x position, independent of moving seat portraits.
    const handRight = width - (state.handRightInset ?? 0);
    const widthPx = effectiveHover
      ? handPreviewWidth(card.width, width, height, handRight)
      : card.width;
    let neighborShiftPx = 0;
    if (!effectiveHover && !scrimActive && hoveredHandIdx !== null) {
      const dist = handIdx - hoveredHandIdx;
      if (dist === -1) neighborShiftPx = -card.width * 0.14;
      else if (dist === 1) neighborShiftPx = card.width * 0.14;
    }
    const centerX = effectiveHover
      ? THREE.MathUtils.clamp(
          card.x,
          widthPx / 2 + 18,
          handRight - widthPx / 2 - 18,
        )
      : card.x + neighborShiftPx;
    const heightPx = (widthPx * SLEEVE_HEIGHT) / SLEEVE_WIDTH;
    const centerY = effectiveHover
      ? handPreviewY(card.y, height - (state.handBottomInset ?? 0), heightPx, state.clearTop ?? 0)
      : card.y;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      widthPx,
      state.stage,
      activeFovDeg,
      depth,
    );
    actor.targetPosition.set(mapped.x, mapped.y, -depth);
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(
      cardTargetQuaternion(
        "hand",
        actor.faceDown,
        effectiveHover ? 0 : card.rotateDeg,
      ),
    );
  }

  function applyBattlefieldPose(
    actor: CardActor,
    card: LiveSceneCard,
    state: LiveMatchSceneState,
    isHovered: boolean,
  ): void {
    const empty = card.zone === "pile" && card.count === 0;
    if (!isHovered || empty) {
      actor.targetPosition.copy(actor.baseBoardPos);
      actor.targetQuaternion.copy(actor.baseBoardQuat);
      actor.targetScale = actor.baseBoardScale;
      return;
    }
    if (card.zone === "pile") {
      actor.targetPosition.set(
        actor.baseBoardPos.x,
        actor.baseBoardPos.y + 0.16,
        actor.baseBoardPos.z,
      );
      actor.targetQuaternion.copy(actor.baseBoardQuat);
      actor.targetScale = actor.baseBoardScale;
      return;
    }
    // Physical 3D battlefield hover: lift and moderately enlarge the actual 3D
    // permanent in place over its reserved slot with controlled perspective tilt
    // toward the camera, preserving live foil, wear, and table lighting.
    const zoomFactor = state.tilted ? 1.38 : 1.56;
    const hoverScale = actor.baseBoardScale * zoomFactor;
    const tiltAngle = reducedMotion
      ? 0.24
      : Math.min(0.68, Math.max(0.28, (Math.PI / 2 - cameraPose.pitch) * 0.56));
    const tapped = Math.abs(card.rotateDeg % 180) > 45;
    const halfDepth = ((tapped ? actor.cardWidth : actor.cardHeight) * hoverScale) / 2;
    const clearanceY = halfDepth * Math.sin(tiltAngle) + 0.34;
    const liftY = Math.max(0.82, clearanceY);
    _bfTiltQuat.setFromAxisAngle(AXIS_X, tiltAngle);
    actor.targetPosition.set(
      actor.baseBoardPos.x,
      actor.baseBoardPos.y + liftY,
      actor.baseBoardPos.z,
    );
    actor.targetQuaternion.copy(actor.baseBoardQuat).premultiply(_bfTiltQuat);
    actor.targetScale = hoverScale;
  }

  function applyForegroundInspectPose(
    actor: CardActor,
    card: LiveSceneCard,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
    timeSec: number,
  ): void {
    const { width, height } = state.stage;
    const centerX = width / 2 - inspection.shiftLeftPx;
    const centerY = height / 2 - inspection.shiftUpPx;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      inspection.targetWidthPx,
      state.stage,
      activeFovDeg,
      FOREGROUND_DEPTH - PHYSICAL_STACK_INSPECT_Z_OFFSET,
    );
    const tilt = computePhysicalCardTilt(inspectPointer.x, inspectPointer.y, {
      mode: "inspect",
      timeSec: reducedMotion ? 0 : timeSec,
      reducedMotion,
    });
    const showKnownFront = actor.faceDown && Boolean(card.inspectFaceUrl);
    const baseFaceDown = actor.faceDown && !showKnownFront;
    _inspectBaseQuat.copy(
      cardTargetQuaternion("hand", baseFaceDown, card.landscape ? 90 : 0),
    );
    const hasFlip = Boolean(card.backFaceUrl || card.inspectFaceUrl);
    // `actor.flipProgress` is a scalar in [0, 1] (0 = front, 1 = back), so
    // pass `"back"` unconditionally to map 0 -> 0 rad and 1 -> PI rad cleanly
    // in both flip directions without ever inverting the resting front face.
    const flip = hasFlip
      ? computePhysicalFlipPose("back", actor.flipProgress, {
          baseQuaternion: _inspectBaseQuat,
          liftHeight: 0.08,
          reducedMotion,
        })
      : { quaternion: _inspectBaseQuat, liftZ: 0, angleRad: 0 };

    actor.targetPosition.set(
      mapped.x,
      mapped.y,
      PHYSICAL_STACK_INSPECT_Z_OFFSET + flip.liftZ,
    );
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(tilt.quaternion).multiply(flip.quaternion).normalize();
  }

  function flipInspectedCard(actor: CardActor, flipped: boolean): void {
    actor.flipTarget = flipped;
    if (reducedMotion) actor.flipProgress = flipped ? 1 : 0;
    if (forceImmediateReconcile || !hasHydratedInitialScene) return;
    lifecycleBus.emitQuick({
      phase: "leave",
      visualId: actor.visualId ?? actor.key,
      actorInstanceId: actor.actorInstanceId,
      reason: "inspect-flip",
      fromSpace: "foreground",
      toSpace: "foreground",
      progress: 0,
      category: "zone",
    });
  }

  function enterActorInspection(
    actor: CardActor,
    card: LiveSceneCard,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
  ): boolean {
    let dirtyLayers = false;
    const wasInspected = actor.inspected;
    if (actor.currentSpace !== "foreground") {
      spaceRig.updateMatrices();
      const transferred = reparentCardPreservingWorldPose(
        actor.group,
        actor.currentSpace,
        "foreground",
        spaceRig,
        {
          linear: actor.posVel.clone(),
          angular: new THREE.Vector3(),
          scale: new THREE.Vector3(),
        },
      );
      actor.currentSpace = "foreground";
      syncActorShadows(actor);
      actor.currentScale = transferred.pose.scale.x;
      actor.posVel.copy(transferred.velocity.linear);
      dirtyLayers = true;
    }
    actor.inspected = true;
    actor.inspectReturning = false;
    actor.raised = true;
    abandonCombatMotion(actor);
    if (!wasInspected) {
      actor.inspectAge = 0;
      actor.flipTarget = inspection.flipped;
      actor.flipProgress = inspection.flipped ? 1 : 0;
      if (!forceImmediateReconcile && hasHydratedInitialScene) {
        lifecycleBus.emitQuick({
          phase: "pickup",
          visualId: actor.visualId ?? actor.key,
          actorInstanceId: actor.actorInstanceId,
          reason: "inspect-enter",
          fromSpace: actor.homeSpace,
          toSpace: "foreground",
          progress: 0,
          category: "zone",
        });
      }
    } else if (actor.flipTarget !== inspection.flipped) {
      flipInspectedCard(actor, inspection.flipped);
    }
    if (syncActorInspectFaces(actor, card)) dirtyLayers = true;
    actor.sourceGlow.visible = false;
    actor.rimMesh.visible = false;
    applyForegroundInspectPose(
      actor,
      card,
      inspection,
      state,
      !reducedMotion && actorHasLiveInspectEffect(actor) ? performance.now() * 0.001 : 0,
    );
    if (reducedMotion) {
      actor.posVel.set(0, 0, 0);
      actor.group.position.copy(actor.targetPosition);
      actor.group.quaternion.copy(actor.targetQuaternion);
      actor.currentScale = actor.targetScale;
      applyCardScale(actor);
    }
    return dirtyLayers;
  }

  function exitActorInspection(
    actor: CardActor,
    card: LiveSceneCard,
    state: LiveMatchSceneState,
    flame: boolean,
  ): boolean {
    let dirtyLayers = false;
    if (actor.currentSpace === "foreground") {
      spaceRig.updateMatrices();
      const transferred = reparentCardPreservingWorldPose(
        actor.group,
        "foreground",
        actor.homeSpace,
        spaceRig,
        {
          linear: actor.posVel.clone(),
          angular: new THREE.Vector3(),
          scale: new THREE.Vector3(),
        },
      );
      actor.currentSpace = actor.homeSpace;
      syncActorShadows(actor);
      actor.currentScale = transferred.pose.scale.x;
      actor.posVel.copy(transferred.velocity.linear);
      dirtyLayers = true;
    }
    const wasInspected = actor.inspected;
    actor.inspected = false;
    actor.inspectReturning = !reducedMotion;
    actor.inspectAge = 0;
    actor.flipTarget = false;
    actor.flipProgress = 0;
    if (wasInspected && !forceImmediateReconcile && hasHydratedInitialScene) {
      lifecycleBus.emitQuick({
        phase: "leave",
        visualId: actor.visualId ?? actor.key,
        actorInstanceId: actor.actorInstanceId,
        reason: "inspect-return",
        fromSpace: "foreground",
        toSpace: actor.homeSpace,
        progress: 0,
        category: "zone",
      });
    }
    const isHovered = state.hoveredKey === card.key && !state.draggedCard;
    actor.raised = isHovered;
    actor.hoverAge = 0;
    if (syncActorInspectFaces(actor, card)) dirtyLayers = true;
    syncActorRim(actor, card, false, null, isHovered, lastHoverPayingKeys, flame);
    if (card.zone === "hand") {
      const hoveredHandIdx = state.hoveredKey ? (lastHandIndexByKey.get(state.hoveredKey) ?? null) : null;
      applyHandRestPose(
        actor,
        card,
        lastHandIndexByKey.get(card.key) ?? 0,
        lastHandCount,
        state,
        isHovered,
        hoveredHandIdx,
      );
    } else {
      applyBattlefieldPose(actor, card, state, isHovered);
      boardShadowCheckNeeded = true;
    }
    if (reducedMotion) {
      actor.posVel.set(0, 0, 0);
      actor.group.position.copy(actor.targetPosition);
      actor.group.quaternion.copy(actor.targetQuaternion);
      actor.currentScale = actor.targetScale;
      applyCardScale(actor);
      actor.inspectReturning = false;
    }
    return dirtyLayers;
  }

  function buildPileFaceSourceKey(
    card: LivePhysicalPileCard,
  ): { key: string; url: string | undefined } {
    if (card.faceDown) {
      return { key: "", url: undefined };
    }
    const url = card.faceUrl;
    if (!url) {
      return {
        key: `text:${card.fallback?.name ?? ""}|${card.fallback?.typeLine ?? ""}|${card.fallback?.rulesText ?? ""}|${card.fallback?.stats ?? ""}`,
        url: undefined,
      };
    }
    return {
      key: [
        "table",
        url,
        card.print?.finish,
        card.print?.originalFrame,
        card.print?.neonColor,
        card.print?.patternKind,
        card.print?.borderColor,
        card.print?.squareCorners ? "sq" : "",
        card.print?.serialNumber ?? "",
      ].join("|"),
      url,
    };
  }

  function resolvePileOriginForegroundPose(
    originKey: string,
    kind: LivePhysicalPileKind,
    seatId: string,
  ): { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: number } {
    spaceRig.updateMatrices();
    if (kind === "exile") {
      const marker = exileMarkers.get(originKey);
      const refActor =
        actors.get(`${seatId}:graveyard`) ?? actors.get(`${seatId}:library`);
      const refScale = refActor?.baseBoardScale ?? 0.56;
      if (marker) {
        const worldPose = createCardPose({
          position: marker.position.clone(),
          quaternion: marker.quaternion.clone(),
          scale: new THREE.Vector3(refScale, refScale, refScale),
        });
        const transferred = transferPoseBetweenSpaces({
          pose: worldPose,
          fromSpace: "world",
          toSpace: "foreground",
          roots: spaceRig,
        });
        return {
          position: transferred.pose.position,
          quaternion: transferred.pose.quaternion,
          scale: Math.max(0.04, transferred.pose.scale.x),
        };
      }
      if (refActor) {
        const worldPose = createCardPose({
          position: refActor.baseBoardPos.clone().add(new THREE.Vector3(0, -0.04, 0.25)),
          quaternion: refActor.baseBoardQuat.clone(),
          scale: new THREE.Vector3(refScale, refScale, refScale),
        });
        const transferred = transferPoseBetweenSpaces({
          pose: worldPose,
          fromSpace: "world",
          toSpace: "foreground",
          roots: spaceRig,
        });
        return {
          position: transferred.pose.position,
          quaternion: transferred.pose.quaternion,
          scale: Math.max(0.04, transferred.pose.scale.x),
        };
      }
    } else {
      const boardActor = actors.get(originKey);
      if (boardActor) {
        const refScale = Math.max(0.05, boardActor.baseBoardScale);
        const worldPose = createCardPose({
          position: boardActor.baseBoardPos.clone(),
          quaternion: boardActor.baseBoardQuat.clone(),
          scale: new THREE.Vector3(refScale, refScale, refScale),
        });
        const transferred = transferPoseBetweenSpaces({
          pose: worldPose,
          fromSpace: "world",
          toSpace: "foreground",
          roots: spaceRig,
        });
        return {
          position: transferred.pose.position,
          quaternion: transferred.pose.quaternion,
          scale: Math.max(0.04, transferred.pose.scale.x),
        };
      }
    }
    return {
      position: new THREE.Vector3(0.62, -0.34, -0.25),
      quaternion: cardTargetQuaternion("hand", kind === "library", 0),
      scale: 0.08,
    };
  }

  function syncOriginBoardPileVisibility(): boolean {
    let desired: string | null = null;
    if (
      activePile &&
      activePile.cards.length > 0 &&
      (activePile.kind === "graveyard" || activePile.kind === "library")
    ) {
      desired = activePile.originKey;
    } else if (collapsingPileActors.size > 0) {
      const first = collapsingPileActors.values().next().value;
      if (
        first &&
        (first.originKey.endsWith(":graveyard") ||
          first.originKey.endsWith(":library"))
      ) {
        desired = first.originKey;
      }
    }
    if (desired === hiddenOriginPileKey) return false;
    let changed = false;
    if (hiddenOriginPileKey) {
      const oldActor = actors.get(hiddenOriginPileKey);
      const oldCard = lastCardsByKey.get(hiddenOriginPileKey);
      if (oldActor && oldCard) {
        const empty = oldCard.zone === "pile" && oldCard.count === 0;
        const visible =
          !empty &&
          (!oldCard.inspecting || activeInspection?.key === hiddenOriginPileKey);
        if (oldActor.group.visible !== visible) {
          oldActor.group.visible = visible;
          changed = true;
        }
      }
    }
    hiddenOriginPileKey = desired;
    if (hiddenOriginPileKey) {
      const nextActor = actors.get(hiddenOriginPileKey);
      if (nextActor && nextActor.group.visible) {
        nextActor.group.visible = false;
        changed = true;
      }
    }
    return changed;
  }

  const PILE_INSPECT_Z_OFFSET = 0.3;

  function applyPileSlotTargetPose(
    actor: CardActor,
    slot: PhysicalPileSlotPose,
    stage: { width: number; height: number },
    faceDown: boolean,
    tuckedForInspect: boolean,
    landscape = false,
  ): void {
    const zOffset = slot.depthZOffset + (tuckedForInspect ? -0.16 : 0);
    const mapped = stageToHandLocal(
      slot.stageCenterX,
      slot.stageCenterY,
      slot.stageWidth,
      stage,
      activeFovDeg,
      FOREGROUND_DEPTH - zOffset,
    );
    actor.targetPosition.set(mapped.x, mapped.y, zOffset);
    actor.targetScale = mapped.scale;
    _pileFaceQuat.copy(cardTargetQuaternion("hand", faceDown, landscape ? 90 : 0));
    _pileWingQuat.setFromAxisAngle(AXIS_Y, slot.wingYawRad);
    _pileZQuat.setFromAxisAngle(AXIS_Z, -slot.angleRad);
    actor.targetQuaternion
      .copy(_pileZQuat)
      .multiply(_pileWingQuat)
      .multiply(_pileFaceQuat)
      .normalize();
  }

  function applyPileInspectPose(
    actor: CardActor,
    card: LivePhysicalPileCard,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
    timeSec: number,
  ): void {
    const { width, height } = state.stage;
    const centerX = width / 2 - inspection.shiftLeftPx;
    const centerY = height / 2 - inspection.shiftUpPx;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      inspection.targetWidthPx,
      state.stage,
      activeFovDeg,
      FOREGROUND_DEPTH - PILE_INSPECT_Z_OFFSET,
    );
    const tilt = computePhysicalCardTilt(inspectPointer.x, inspectPointer.y, {
      mode: "inspect",
      timeSec: reducedMotion ? 0 : timeSec,
      reducedMotion,
    });
    _inspectBaseQuat.copy(cardTargetQuaternion("hand", card.faceDown, card.landscape ? 90 : 0));
    const hasFlip = Boolean(!card.faceDown && card.backFaceUrl);
    const flip = hasFlip
      ? computePhysicalFlipPose("back", actor.flipProgress, {
          baseQuaternion: _inspectBaseQuat,
          liftHeight: 0.08,
          reducedMotion,
        })
      : { quaternion: _inspectBaseQuat, liftZ: 0, angleRad: 0 };

    // Float cleanly in front of the still-visible fan at the exact projected
    // depth expected by PhysicalInspectChrome.
    actor.targetPosition.set(mapped.x, mapped.y, PILE_INSPECT_Z_OFFSET + flip.liftZ);
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(tilt.quaternion).multiply(flip.quaternion).normalize();
  }

  function syncPileActorInspectFaces(
    actor: CardActor,
    card: LivePhysicalPileCard,
  ): boolean {
    let dirtyLayers = false;
    const hasDfcBack = Boolean(!card.faceDown && card.backFaceUrl);
    if ((actor.inspected || actor.inspectReturning) && hasDfcBack && card.backFaceUrl) {
      if (!actor.backFaceMaterial || !actor.backFaceMesh) {
        const backMat = ownMat(
          new THREE.MeshStandardMaterial({
            color: 0xd8d0be,
            roughness: 0.66,
            metalness: 0,
            envMapIntensity: 0.2,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          }),
        );
        const backMesh = new THREE.Mesh(bareBackGeo, backMat);
        actor.group.add(backMesh);
        actor.backFaceMaterial = backMat;
        actor.backFaceMesh = backMesh;
      }
      const nextBackKey = [
        card.backFaceUrl,
        card.print?.finish,
        card.print?.originalFrame,
        card.print?.neonColor,
        card.print?.patternKind,
        card.print?.borderColor,
        card.print?.squareCorners ? "sq" : "",
        card.print?.serialNumber ?? "",
      ].join("|");
      syncActorFaceGeometry(actor, Boolean(card.print?.squareCorners));
      if (actor.backFaceSourceKey !== nextBackKey) {
        actor.releaseBackFoil?.();
        actor.releaseBackFoil = undefined;
        actor.backFaceSourceKey = nextBackKey;
        actor.backFaceMaterial.map = null;
        actor.backFaceMaterial.color.setHex(0xd8d0be);
        actor.backFaceMaterial.needsUpdate = true;
        requestBackFaceTexture(card.backFaceUrl, actor, nextBackKey, card.print);
      }
      actor.backFaceMesh.visible = true;
      if (actor.backLayer && actor.backLayer.visible) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        dirtyLayers = true;
      }
    } else {
      if (actor.backFaceMesh && actor.backFaceMesh.visible) {
        actor.backFaceMesh.visible = false;
      }
      const showBack = card.faceDown || actor.inspected;
      if (actor.backLayer && actor.backLayer.visible !== showBack) {
        actor.backLayer.visible = showBack;
        if (actor.backingLayer) actor.backingLayer.visible = showBack;
        dirtyLayers = true;
      }
    }
    actor.faceMesh.visible = !card.faceDown;
    if (actor.frontFilmLayer && actor.frontFilmLayer.visible !== !card.faceDown) {
      actor.frontFilmLayer.visible = !card.faceDown;
      dirtyLayers = true;
    }
    return dirtyLayers;
  }

  function collapseActivePileActors(
    prevPile: LivePhysicalPileState,
  ): boolean {
    if (pileActors.size === 0) return false;
    if (!forceImmediateReconcile && hasHydratedInitialScene) {
      lifecycleBus.emitQuick({
        phase: "leave",
        visualId: prevPile.pileKey,
        actorInstanceId: 0,
        reason: "pile-collapse",
        fromSpace: "foreground",
        toSpace: "world",
        progress: 0,
        category: "zone",
        meta: {
          pileKind: prevPile.kind,
          batchSize: pileActors.size,
        },
      });
    }
    if (reducedMotion || forceImmediateReconcile) {
      const toDispose = Array.from(pileActors.values());
      pileActors.clear();
      pileCardsByKey.clear();
      for (const actor of toDispose) disposeActor(actor);
      return true;
    }
    const originPose = resolvePileOriginForegroundPose(
      prevPile.originKey,
      prevPile.kind,
      prevPile.seatId,
    );
    const nowMs = performance.now();
    for (const [key, actor] of pileActors) {
      const existing = collapsingPileActors.get(key);
      if (existing) disposeActor(existing.actor);
      actor.inspected = false;
      actor.inspectReturning = false;
      actor.emergeDelaySec = 0;
      actor.rimMesh.visible = false;
      actor.sourceGlow.visible = false;
      if (actor.backFaceMesh) actor.backFaceMesh.visible = false;
      actor.targetPosition.copy(originPose.position);
      actor.targetQuaternion.copy(originPose.quaternion);
      actor.targetScale = originPose.scale;
      actor.posVel.set(0, 0, 0);
      collapsingPileActors.set(key, {
        actor,
        originKey: prevPile.originKey,
        pileKey: prevPile.pileKey,
        startedAtMs: nowMs,
      });
    }
    pileActors.clear();
    pileCardsByKey.clear();
    return true;
  }

  function syncPhysicalPile(
    nextPile: LivePhysicalPileState | null,
    nextInspect: LivePhysicalInspectionState | null,
    state: LiveMatchSceneState,
    preserveLiveScrollAndHover = false,
  ): boolean {
    const prevPile = activePile;
    let dirtyLayers = false;

    if (!nextPile || nextPile.cards.length === 0) {
      if (prevPile && pileActors.size > 0) {
        if (collapseActivePileActors(prevPile)) dirtyLayers = true;
      }
      activePile = null;
      activePileScroll = 0;
      activePileHoverIndex = null;
      pileAnimateRims = false;
      animateRims =
        boardAnimateRims ||
        stackAnimateRims ||
        openingAnimateRims ||
        decisionAnimateRims;
      if (syncOriginBoardPileVisibility()) dirtyLayers = true;
      return dirtyLayers;
    }

    const isFreshOpen = !prevPile || prevPile.pileKey !== nextPile.pileKey;
    if (prevPile && prevPile.pileKey !== nextPile.pileKey && pileActors.size > 0) {
      if (collapseActivePileActors(prevPile)) dirtyLayers = true;
    }
    if (isFreshOpen && !forceImmediateReconcile && hasHydratedInitialScene) {
      lifecycleBus.emitQuick({
        phase: "leave",
        visualId: nextPile.pileKey,
        actorInstanceId: 0,
        reason: "pile-expand",
        fromSpace: "world",
        toSpace: "foreground",
        progress: 0,
        category: "zone",
        meta: {
          pileKind: nextPile.kind,
          batchSize: nextPile.cards.length,
        },
      });
    }

    if (isFreshOpen) {
      activePileScroll = clampPhysicalPileScroll(
        nextPile.scrollPosition,
        nextPile.cards.length,
      );
      activePileHoverIndex = nextPile.hoveredIndex;
    } else if (!preserveLiveScrollAndHover) {
      if (prevPile.scrollPosition !== nextPile.scrollPosition) {
        activePileScroll = clampPhysicalPileScroll(
          nextPile.scrollPosition,
          nextPile.cards.length,
        );
      } else {
        activePileScroll = clampPhysicalPileScroll(
          activePileScroll,
          nextPile.cards.length,
        );
      }
      if (prevPile.hoveredIndex !== nextPile.hoveredIndex) {
        activePileHoverIndex = nextPile.hoveredIndex;
      }
    } else {
      activePileScroll = clampPhysicalPileScroll(
        activePileScroll,
        nextPile.cards.length,
      );
    }

    activePile = nextPile;
    const inspectedKey =
      nextInspect && nextPile.cards.some((c) => c.key === nextInspect.key)
        ? nextInspect.key
        : nextPile.inspectedKey;
    const inspectedIndex = inspectedKey
      ? nextPile.cards.findIndex((c) => c.key === inspectedKey)
      : -1;
    const resolvedInspectedIndex = inspectedIndex >= 0 ? inspectedIndex : null;
    const layout = computePhysicalPileLayout({
      count: nextPile.cards.length,
      scrollPosition: activePileScroll,
      viewportWidth: state.stage.width,
      viewportHeight: state.stage.height,
      kind: nextPile.kind,
      hoveredIndex: activePileHoverIndex,
      inspectedIndex: resolvedInspectedIndex,
    });

    const desiredByKey = new Map<
      string,
      { card: LivePhysicalPileCard; slot: PhysicalPileSlotPose }
    >();
    for (const slot of layout.slots) {
      const rawCard = nextPile.cards[slot.index];
      if (!rawCard) continue;
      desiredByKey.set(rawCard.key, {
        card: sanitizePhysicalPileCard(rawCard),
        slot,
      });
    }

    // Recycle concealed sleeve-back actors when scrubbing long libraries so
    // scrolling 40–100+ cards allocates zero new actors or materials.
    const recyclableBySurface = new Map<string, CardActor[]>();
    for (const [key, actor] of pileActors) {
      if (desiredByKey.has(key)) continue;
      pileActors.delete(key);
      pileCardsByKey.delete(key);
      if (
        actor.faceDown &&
        actor.faceSourceKey === "" &&
        !actor.releaseFoil &&
        !actor.backFaceMaterial
      ) {
        let bucket = recyclableBySurface.get(actor.surfaceId);
        if (!bucket) {
          bucket = [];
          recyclableBySurface.set(actor.surfaceId, bucket);
        }
        bucket.push(actor);
      } else {
        disposeActor(actor);
        dirtyLayers = true;
      }
    }

    const originDeck = lastCardsByKey.get(nextPile.originKey)?.deck;
    const originPose = resolvePileOriginForegroundPose(
      nextPile.originKey,
      nextPile.kind,
      nextPile.seatId,
    );
    const hasInspectedPileCard = resolvedInspectedIndex !== null;
    const flame = usesFlame(activeQuality, reducedMotion);
    const nowSec = performance.now() * 0.001;
    pileAnimateRims = false;

    for (const [key, { card, slot }] of desiredByKey) {
      const effectiveDeck = card.deck ?? originDeck;
      const { id: surfaceId, surface } = surfaceFor(effectiveDeck);
      let actor = pileActors.get(key);
      let freshlyAdded = false;
      let recycledIntoWindow = false;

      if (actor && actor.surfaceId !== surfaceId) {
        pileActors.delete(key);
        disposeActor(actor);
        actor = undefined;
        dirtyLayers = true;
      }

      if (!actor) {
        const collapsing = collapsingPileActors.get(key);
        if (
          collapsing &&
          collapsing.pileKey === nextPile.pileKey &&
          collapsing.actor.surfaceId === surfaceId
        ) {
          // Interruptible re-open: reclaim the still-live collapsing actor
          // directly from its mid-air pose!
          collapsingPileActors.delete(key);
          actor = collapsing.actor;
          actor.emergeDelaySec = 0;
          pileActors.set(key, actor);
          dirtyLayers = true;
        }
      }

      if (!actor && card.faceDown) {
        const bucket = recyclableBySurface.get(surfaceId);
        const reused = bucket?.pop();
        if (reused) {
          reused.key = key;
          reused.pileIndex = card.index;
          reused.emergeDelaySec = 0;
          reused.inspected = false;
          reused.inspectReturning = false;
          pileActors.set(key, reused);
          actor = reused;
          recycledIntoWindow = true;
        }
      }

      if (!actor) {
        const syntheticCard: LiveSceneCard = {
          key,
          kind: card.faceDown ? "back" : "card",
          zone: "hand",
          x: slot.stageCenterX,
          y: slot.stageCenterY,
          width: slot.stageWidth,
          rotateDeg: 0,
          order: slot.depthOrder,
          faceDown: card.faceDown,
          deck: effectiveDeck,
        };
        actor = createActor(syntheticCard, surfaceId, surface);
        actor.zone = "pile";
        actor.currentSpace = "foreground";
        actor.homeSpace = "foreground";
        actor.pileIndex = card.index;
        syncActorShadows(actor);
        foregroundGroup.add(actor.group);
        pileActors.set(key, actor);
        freshlyAdded = true;
        dirtyLayers = true;
      }

      pileCardsByKey.set(key, card);
      actor.pileIndex = card.index;
      actor.faceDown = card.faceDown;
      actor.raised = slot.raised;
      if (!actor.group.visible) {
        actor.group.visible = true;
        dirtyLayers = true;
      }

      const isInspected = Boolean(
        nextInspect && nextInspect.key === key && !card.faceDown,
      );
      if (isInspected && nextInspect) {
        const wasInspected = actor.inspected;
        actor.inspected = true;
        actor.inspectReturning = false;
        actor.emergeDelaySec = 0;
        if (!wasInspected) {
          actor.inspectAge = 0;
          actor.flipTarget = nextInspect.flipped;
          actor.flipProgress = nextInspect.flipped ? 1 : 0;
          if (!forceImmediateReconcile && hasHydratedInitialScene) {
            lifecycleBus.emitQuick({
              phase: "pickup",
              visualId: actor.visualId ?? key,
              actorInstanceId: actor.actorInstanceId,
              reason: "inspect-enter",
              fromSpace: "foreground",
              toSpace: "foreground",
              progress: 0,
              category: "zone",
            });
          }
        } else if (actor.flipTarget !== nextInspect.flipped) {
          flipInspectedCard(actor, nextInspect.flipped);
        }
      } else if (actor.inspected) {
        actor.inspected = false;
        actor.inspectReturning = !reducedMotion;
        actor.flipTarget = false;
        actor.flipProgress = 0;
        if (!forceImmediateReconcile && hasHydratedInitialScene) {
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: actor.visualId ?? key,
            actorInstanceId: actor.actorInstanceId,
            reason: "inspect-return",
            fromSpace: "foreground",
            toSpace: "foreground",
            progress: 0,
            category: "zone",
          });
        }
      }

      if (syncPileActorInspectFaces(actor, card)) dirtyLayers = true;
      syncActorFaceGeometry(actor, Boolean(card.print?.squareCorners));

      const { key: nextSourceKey, url: faceUrlForSlot } = buildPileFaceSourceKey(card);
      if (actor.faceSourceKey !== nextSourceKey) {
        materialsChanged = true;
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.faceSourceKey = nextSourceKey;
        actor.faceMaterial.map =
          nextSourceKey.startsWith("text:") && card.fallback
            ? fallbackTextureFor(card.fallback)
            : null;
        actor.faceMaterial.color.setHex(actor.faceMaterial.map ? 0xffffff : 0xd8d0be);
        actor.faceMaterial.needsUpdate = true;
        if (faceUrlForSlot) {
          requestFaceTexture(faceUrlForSlot, actor, nextSourceKey, card.print, card.fallback);
        }
      }

      // Playable-from-graveyard / playable-from-exile subtle 3D halo.
      if (card.playable && !card.faceDown && !isInspected) {
        actor.sourceGlow.visible = nextPile.kind === "exile";
        if (nextPile.kind === "exile") actor.sourceGlow.material = exileGlow;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = sourceRimGeo;
        if (flame) {
          flameLight ??= makeLight("flame");
          actor.rimMesh.material = flameLight.material;
          pileAnimateRims = true;
        } else {
          actor.rimMesh.material = staticLight;
        }
      } else {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = false;
      }

      if (isInspected && nextInspect) {
        applyPileInspectPose(
          actor,
          card,
          nextInspect,
          state,
          !reducedMotion && actorHasLiveInspectEffect(actor) ? nowSec : 0,
        );
      } else {
        applyPileSlotTargetPose(
          actor,
          slot,
          state.stage,
          card.faceDown,
          hasInspectedPileCard,
          Boolean(card.landscape),
        );
      }

      if (recycledIntoWindow || reducedMotion || forceImmediateReconcile) {
        actor.posVel.set(0, 0, 0);
        actor.emergeDelaySec = 0;
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        actor.initialized = true;
      } else if (freshlyAdded) {
        if (isFreshOpen) {
          // Physical emergence directly from the board pile's actual 3D pose:
          // top card (index 0) lifts immediately; deeper cards emerge right behind it.
          const stackNudge = Math.min(card.index, 8) * 0.004;
          actor.group.position.set(
            originPose.position.x,
            originPose.position.y - stackNudge,
            originPose.position.z - stackNudge,
          );
          actor.group.quaternion.copy(originPose.quaternion);
          actor.currentScale = originPose.scale;
          actor.emergeDelaySec = computePileEmergeStaggerSec(card.index, 0);
        } else {
          // Newly scrolled-in face-up card enters smoothly from its wing pose.
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          actor.emergeDelaySec = 0;
        }
        actor.posVel.set(0, 0, 0);
        applyCardScale(actor);
        actor.initialized = true;
      }
    }

    for (const bucket of recyclableBySurface.values()) {
      for (const unused of bucket) {
        disposeActor(unused);
        dirtyLayers = true;
      }
    }

    animateRims =
      boardAnimateRims ||
      pileAnimateRims ||
      stackAnimateRims ||
      openingAnimateRims ||
      decisionAnimateRims;
    if (syncOriginBoardPileVisibility()) dirtyLayers = true;
    return dirtyLayers;
  }

  function buildForegroundFaceSourceKey(card: {
    faceUrl?: string | undefined;
    fallback?: LiveCardFallback | undefined;
    print?: TablePrint | undefined;
  }): { key: string; url: string | undefined } {
    const url = card.faceUrl;
    if (!url) {
      return {
        key: `text:${card.fallback?.name ?? ""}|${card.fallback?.typeLine ?? ""}|${card.fallback?.rulesText ?? ""}|${card.fallback?.stats ?? ""}`,
        url: undefined,
      };
    }
    return {
      key: [
        "table",
        url,
        card.print?.finish,
        card.print?.originalFrame,
        card.print?.neonColor,
        card.print?.patternKind,
        card.print?.borderColor,
        card.print?.squareCorners ? "sq" : "",
        card.print?.serialNumber ?? "",
      ].join("|"),
      url,
    };
  }

  function syncForegroundCardFace(
    actor: CardActor,
    card: {
      faceUrl?: string | undefined;
      fallback?: LiveCardFallback | undefined;
      print?: TablePrint | undefined;
    },
  ): void {
    syncActorFaceGeometry(actor, Boolean(card.print?.squareCorners));
    const { key: nextSourceKey, url: faceUrlForSlot } = buildForegroundFaceSourceKey(card);
    if (actor.faceSourceKey !== nextSourceKey) {
      materialsChanged = true;
      actor.releaseFoil?.();
      actor.releaseFoil = undefined;
      actor.faceSourceKey = nextSourceKey;
      actor.faceMaterial.map =
        nextSourceKey.startsWith("text:") && card.fallback
          ? fallbackTextureFor(card.fallback)
          : null;
      actor.faceMaterial.color.setHex(actor.faceMaterial.map ? 0xffffff : 0xd8d0be);
      actor.faceMaterial.needsUpdate = true;
      pruneUnusedBlobTextures();
      if (faceUrlForSlot) {
        requestFaceTexture(faceUrlForSlot, actor, nextSourceKey, card.print, card.fallback);
      }
    } else if (faceUrlForSlot && !actor.faceMaterial.map) {
      requestFaceTexture(faceUrlForSlot, actor, nextSourceKey, card.print, card.fallback);
    }
  }

  function syncStackActorInspectFaces(
    actor: CardActor,
    item: { backFaceUrl?: string | undefined; print?: TablePrint | undefined },
  ): boolean {
    let dirtyLayers = false;
    const hasDfcBack = Boolean(item.backFaceUrl);
    if ((actor.inspected || actor.inspectReturning) && hasDfcBack && item.backFaceUrl) {
      if (!actor.backFaceMaterial || !actor.backFaceMesh) {
        const backMat = ownMat(
          new THREE.MeshStandardMaterial({
            color: 0xd8d0be,
            roughness: 0.66,
            metalness: 0,
            envMapIntensity: 0.2,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          }),
        );
        const backMesh = new THREE.Mesh(bareBackGeo, backMat);
        actor.group.add(backMesh);
        actor.backFaceMaterial = backMat;
        actor.backFaceMesh = backMesh;
      }
      const nextBackKey = [
        item.backFaceUrl,
        item.print?.finish,
        item.print?.originalFrame,
        item.print?.neonColor,
        item.print?.patternKind,
        item.print?.borderColor,
        item.print?.squareCorners ? "sq" : "",
        item.print?.serialNumber ?? "",
      ].join("|");
      syncActorFaceGeometry(actor, Boolean(item.print?.squareCorners));
      if (actor.backFaceSourceKey !== nextBackKey) {
        actor.releaseBackFoil?.();
        actor.releaseBackFoil = undefined;
        actor.backFaceSourceKey = nextBackKey;
        actor.backFaceMaterial.map = null;
        actor.backFaceMaterial.color.setHex(0xd8d0be);
        actor.backFaceMaterial.needsUpdate = true;
        requestBackFaceTexture(item.backFaceUrl, actor, nextBackKey, item.print);
      }
      actor.backFaceMesh.visible = true;
      if (actor.backLayer && actor.backLayer.visible) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        dirtyLayers = true;
      }
    } else {
      if (actor.backFaceMesh && actor.backFaceMesh.visible) {
        actor.backFaceMesh.visible = false;
      }
      const showBack = actor.inspected;
      if (actor.backLayer && actor.backLayer.visible !== showBack) {
        actor.backLayer.visible = showBack;
        if (actor.backingLayer) actor.backingLayer.visible = showBack;
        dirtyLayers = true;
      }
    }
    actor.faceMesh.visible = true;
    if (actor.frontFilmLayer && !actor.frontFilmLayer.visible) {
      actor.frontFilmLayer.visible = true;
      dirtyLayers = true;
    }
    return dirtyLayers;
  }

  function applyCastingPose(
    actor: CardActor,
    casting: LivePhysicalCastingCard,
    stage: { width: number; height: number },
    tuckedForInspect = false,
  ): void {
    const zOffset = tuckedForInspect
      ? PHYSICAL_CASTING_Z_OFFSET - 0.18
      : PHYSICAL_CASTING_Z_OFFSET;
    const mapped = stageToHandLocal(
      casting.stageCenterX,
      casting.stageCenterY,
      casting.stageWidth,
      stage,
      activeFovDeg,
      FOREGROUND_DEPTH - zOffset,
    );
    actor.targetPosition.set(mapped.x, mapped.y, zOffset);
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(cardTargetQuaternion("hand", false, 0));
  }

  function applyStackSlotPose(
    actor: CardActor,
    slot: PhysicalStackSlotPose,
    stage: { width: number; height: number },
    tuckedForInspect = false,
  ): void {
    const zOffset = tuckedForInspect
      ? -(INSPECT_SCRIM_DEPTH - FOREGROUND_DEPTH) - 0.14 + slot.depthZOffset * 0.25
      : slot.depthZOffset;
    const mapped = stageToHandLocal(
      slot.stageCenterX,
      slot.stageCenterY,
      slot.stageWidth,
      stage,
      activeFovDeg,
      FOREGROUND_DEPTH - zOffset,
    );
    actor.targetPosition.set(mapped.x, mapped.y, zOffset);
    actor.targetScale = mapped.scale;
    _pileFaceQuat.copy(cardTargetQuaternion("hand", false, 0));
    if (slot.raised && !reducedMotion) {
      _pileWingQuat.setFromAxisAngle(AXIS_Y, slot.hoverYawRad);
      _pileZQuat.setFromAxisAngle(AXIS_X, slot.hoverPitchRad);
      actor.targetQuaternion
        .copy(_pileZQuat)
        .multiply(_pileWingQuat)
        .multiply(_pileFaceQuat)
        .normalize();
    } else {
      actor.targetQuaternion.copy(_pileFaceQuat);
    }
  }

  function applyStackInspectPose(
    actor: CardActor,
    item: LivePhysicalStackItem,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
    timeSec: number,
  ): void {
    const { width, height } = state.stage;
    const centerX = width / 2 - inspection.shiftLeftPx;
    const centerY = height / 2 - inspection.shiftUpPx;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      inspection.targetWidthPx,
      state.stage,
      activeFovDeg,
      FOREGROUND_DEPTH - PHYSICAL_STACK_INSPECT_Z_OFFSET,
    );
    const tilt = computePhysicalCardTilt(inspectPointer.x, inspectPointer.y, {
      mode: "inspect",
      timeSec: reducedMotion ? 0 : timeSec,
      reducedMotion,
    });
    _inspectBaseQuat.copy(cardTargetQuaternion("hand", false, 0));
    const hasFlip = Boolean(item.backFaceUrl);
    const flip = hasFlip
      ? computePhysicalFlipPose("back", actor.flipProgress, {
          baseQuaternion: _inspectBaseQuat,
          liftHeight: 0.08,
          reducedMotion,
        })
      : { quaternion: _inspectBaseQuat, liftZ: 0, angleRad: 0 };
    actor.targetPosition.set(
      mapped.x,
      mapped.y,
      PHYSICAL_STACK_INSPECT_Z_OFFSET + flip.liftZ,
    );
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(tilt.quaternion).multiply(flip.quaternion).normalize();
  }

  function resolveOriginForegroundPose(
    originKey: string | undefined,
    fallbackPos: { x: number; y: number; width?: number } | undefined,
    fallbackWidthPx: number,
    stage: { width: number; height: number },
    zOffset: number,
  ): { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: number } | null {
    if (originKey) {
      const stackOrigin = stackActors.get(originKey);
      if (stackOrigin && stackOrigin.initialized) {
        return {
          position: stackOrigin.group.position.clone(),
          quaternion: stackOrigin.group.quaternion.clone(),
          scale: Math.max(0.05, stackOrigin.currentScale * 0.85),
        };
      }
      const boardOrigin = actors.get(originKey);
      if (boardOrigin && boardOrigin.initialized) {
        spaceRig.updateMatrices();
        const transferred = transferPoseBetweenSpaces({
          pose: createCardPose({
            position: boardOrigin.group.position.clone(),
            quaternion: boardOrigin.group.quaternion.clone(),
            scale: new THREE.Vector3(
              boardOrigin.currentScale,
              boardOrigin.currentScale,
              boardOrigin.currentScale,
            ),
          }),
          fromSpace: boardOrigin.currentSpace,
          toSpace: "foreground",
          roots: spaceRig,
        });
        return {
          position: transferred.pose.position,
          quaternion: transferred.pose.quaternion,
          scale: Math.max(0.04, transferred.pose.scale.x * 0.6),
        };
      }
    }
    if (fallbackPos) {
      const mapped = stageToHandLocal(
        fallbackPos.x,
        fallbackPos.y,
        fallbackPos.width ?? fallbackWidthPx,
        stage,
        activeFovDeg,
        FOREGROUND_DEPTH - zOffset,
      );
      return {
        position: new THREE.Vector3(mapped.x, mapped.y, zOffset),
        quaternion: cardTargetQuaternion("hand", false, 0),
        scale: mapped.scale,
      };
    }
    return null;
  }

  function transferActorToForeground(actor: CardActor): boolean {
    if (actor.currentSpace === "foreground" && actor.group.parent === foregroundGroup) {
      return false;
    }
    spaceRig.updateMatrices();
    if (actor.initialized) {
      const transferred = reparentCardPreservingWorldPose(
        actor.group,
        actor.currentSpace,
        "foreground",
        spaceRig,
        {
          linear: actor.posVel.clone(),
          angular: new THREE.Vector3(),
          scale: new THREE.Vector3(),
        },
      );
      actor.currentScale = transferred.pose.scale.x;
      actor.posVel.copy(transferred.velocity.linear);
    } else {
      foregroundGroup.add(actor.group);
    }
    actor.currentSpace = "foreground";
    actor.homeSpace = "foreground";
    syncActorShadows(actor);
    return true;
  }

  function syncPhysicalCastingAndStack(
    nextCasting: LivePhysicalCastingCard | null,
    nextStack: LivePhysicalStackState | null,
    nextInspect: LivePhysicalInspectionState | null,
    state: LiveMatchSceneState,
    activeBoardKeys: ReadonlySet<string>,
    preserveLiveStackHoverAndScroll = false,
  ): boolean {
    let dirtyLayers = false;
    const prevCasting = activeCasting;
    const fgOverlayActive = Boolean(
      nextInspect ||
        (state.pile && state.pile.cards.length > 0) ||
        (state.openingHand &&
          !state.openingHand.peeking &&
          state.openingHand.cards.length > 0) ||
        (state.decisionTray &&
          !state.decisionTray.peeking &&
          state.decisionTray.zones.some((z) => z.cards.length > 0)),
    );
    let outgoingCastingActor: CardActor | null = null;
    let outgoingCastingKey: string | null = null;
    let outgoingCastingSubmittedFromKey: string | null = null;
    let outgoingCastingVisualId: string | null = null;
    let outgoingCastingOriginPileKey: string | null = null;
    let outgoingCastingFaceUrl: string | undefined = undefined;
    let outgoingCastingFallbackName: string | undefined = undefined;

    // 1. Reconcile Casting actor (claim directly from hand/tabletop/pile without disposal!).
    if (!nextCasting) {
      if (castingActor) {
        outgoingCastingActor = castingActor;
        outgoingCastingKey = castingActor.key;
        outgoingCastingSubmittedFromKey = castingSubmittedFromKey;
        outgoingCastingVisualId = castingVisualId ?? castingActor.visualId ?? null;
        outgoingCastingOriginPileKey = castingOriginPileKey;
        outgoingCastingFaceUrl = castingFaceUrl;
        outgoingCastingFallbackName = castingFallbackName;
        castingActor = null;
      }
      activeCasting = null;
      castingOriginPileKey = null;
      castingSubmittedFromKey = null;
      castingVisualId = null;
      castingFaceUrl = undefined;
      castingFallbackName = undefined;
    } else {
      const sameExistingCasting =
        castingActor !== null &&
        ((Boolean(nextCasting.visualId) &&
          (castingVisualId === nextCasting.visualId ||
            castingActor.visualId === nextCasting.visualId)) ||
          castingActor.key === nextCasting.key ||
          (Boolean(nextCasting.submittedFromKey) &&
            (castingActor.key === nextCasting.submittedFromKey ||
              castingSubmittedFromKey === nextCasting.submittedFromKey)));

      let actor: CardActor | null = sameExistingCasting ? castingActor : null;
      if (castingActor && !sameExistingCasting) {
        // Different spell began casting while an old casting actor existed.
        outgoingCastingActor = castingActor;
        outgoingCastingKey = castingActor.key;
        outgoingCastingSubmittedFromKey = castingSubmittedFromKey;
        outgoingCastingVisualId = castingVisualId ?? castingActor.visualId ?? null;
        outgoingCastingOriginPileKey = castingOriginPileKey;
        outgoingCastingFaceUrl = castingFaceUrl;
        outgoingCastingFallbackName = castingFallbackName;
        castingActor = null;
      }

      const { id: surfaceId, surface } = surfaceFor(nextCasting.deck);
      let freshlySpawned = false;

      if (!actor && !forceImmediateReconcile) {
        // Claim existing actor from tabletop/hand (`actors`) by visualId first,
        // then current handle or submittedFromKey, preserving actorInstanceId & materialInstanceId.
        let claimedKey: string | null = null;
        if (nextCasting.visualId) {
          for (const [k, candidate] of actors) {
            if (
              candidate.surfaceId === surfaceId &&
              candidate.visualId === nextCasting.visualId &&
              !activeBoardKeys.has(k)
            ) {
              claimedKey = k;
              break;
            }
          }
        }
        if (
          !claimedKey &&
          actors.has(nextCasting.key) &&
          !activeBoardKeys.has(nextCasting.key)
        ) {
          const candidate = actors.get(nextCasting.key)!;
          if (
            candidate.surfaceId === surfaceId &&
            (!candidate.visualId || !nextCasting.visualId || candidate.visualId === nextCasting.visualId)
          ) {
            claimedKey = nextCasting.key;
          }
        }
        if (
          !claimedKey &&
          nextCasting.submittedFromKey &&
          actors.has(nextCasting.submittedFromKey) &&
          !activeBoardKeys.has(nextCasting.submittedFromKey)
        ) {
          const candidate = actors.get(nextCasting.submittedFromKey)!;
          if (
            candidate.surfaceId === surfaceId &&
            (!candidate.visualId || !nextCasting.visualId || candidate.visualId === nextCasting.visualId)
          ) {
            claimedKey = nextCasting.submittedFromKey;
          }
        }
        if (claimedKey) {
          actor = actors.get(claimedKey)!;
          actors.delete(claimedKey);
          dirtyLayers = true;
        }
      }

      if (!actor && !forceImmediateReconcile && pendingCastingHandoff) {
        const candidate = pendingCastingHandoff;
        const matchesPending =
          candidate.actor.surfaceId === surfaceId &&
          ((Boolean(nextCasting.visualId) &&
            (candidate.visualId === nextCasting.visualId ||
              candidate.actor.visualId === nextCasting.visualId)) ||
            ((!candidate.visualId ||
              !nextCasting.visualId ||
              candidate.visualId === nextCasting.visualId) &&
              (candidate.key === nextCasting.key ||
                (Boolean(nextCasting.submittedFromKey) &&
                  (candidate.key === nextCasting.submittedFromKey ||
                    candidate.submittedFromKey === nextCasting.submittedFromKey)))));
        if (matchesPending) {
          actor = candidate.actor;
          pendingCastingHandoff = null;
          dirtyLayers = true;
        }
      }

      if (!actor && !forceImmediateReconcile && pendingHandHandoffs.size > 0) {
        let handHitKey: string | null = null;
        if (nextCasting.visualId) {
          for (const [hKey, entry] of pendingHandHandoffs) {
            if (
              entry.actor.surfaceId === surfaceId &&
              (entry.visualId === nextCasting.visualId ||
                entry.actor.visualId === nextCasting.visualId)
            ) {
              handHitKey = hKey;
              break;
            }
          }
        }
        if (!handHitKey) {
          const tryKey =
            pendingHandHandoffs.has(nextCasting.key)
              ? nextCasting.key
              : nextCasting.submittedFromKey && pendingHandHandoffs.has(nextCasting.submittedFromKey)
                ? nextCasting.submittedFromKey
                : null;
          if (tryKey) {
            const entry = pendingHandHandoffs.get(tryKey)!;
            if (
              entry.actor.surfaceId === surfaceId &&
              (!entry.visualId ||
                !nextCasting.visualId ||
                entry.visualId === nextCasting.visualId)
            ) {
              handHitKey = tryKey;
            }
          }
        }
        if (handHitKey) {
          actor = pendingHandHandoffs.get(handHitKey)!.actor;
          pendingHandHandoffs.delete(handHitKey);
          dirtyLayers = true;
        }
      }

      if (!actor && !forceImmediateReconcile) {
        // Claim directly from an open physical graveyard/exile fan (cast from pile!).
        const pileHit =
          pileActors.get(nextCasting.key) ??
          (nextCasting.submittedFromKey ? pileActors.get(nextCasting.submittedFromKey) : undefined);
        if (pileHit && pileHit.surfaceId === surfaceId) {
          pileActors.delete(pileHit.key);
          pileCardsByKey.delete(pileHit.key);
          actor = pileHit;
          dirtyLayers = true;
        }
      }

      if (!actor && !forceImmediateReconcile && decisionActors.size > 0) {
        // Claim directly from a modal `ModeChoice` subject decision actor so
        // Hand -> ModeChoice -> Casting preserves the exact same 3D actor.
        let decisionHitKey: string | null = null;
        if (nextCasting.visualId) {
          for (const [dKey, dActor] of decisionActors) {
            if (dActor.surfaceId === surfaceId && dActor.visualId === nextCasting.visualId) {
              decisionHitKey = dKey;
              break;
            }
          }
        }
        if (!decisionHitKey) {
          const subjectKey = `subject:${nextCasting.key}`;
          const submittedSubjectKey = nextCasting.submittedFromKey
            ? `subject:${nextCasting.submittedFromKey}`
            : null;
          const candidateKey = decisionActors.has(subjectKey)
            ? subjectKey
            : submittedSubjectKey && decisionActors.has(submittedSubjectKey)
              ? submittedSubjectKey
              : null;
          if (candidateKey) {
            const candidate = decisionActors.get(candidateKey)!;
            if (
              candidate.surfaceId === surfaceId &&
              (!candidate.visualId ||
                !nextCasting.visualId ||
                candidate.visualId === nextCasting.visualId)
            ) {
              decisionHitKey = candidateKey;
            }
          }
        }
        if (decisionHitKey) {
          actor = decisionActors.get(decisionHitKey)!;
          decisionActors.delete(decisionHitKey);
          decisionCardsByKey.delete(decisionHitKey);
          dirtyLayers = true;
        }
      }

      if (!actor && !forceImmediateReconcile) {
        const collapsingHit =
          collapsingPileActors.get(nextCasting.key) ??
          (nextCasting.submittedFromKey
            ? collapsingPileActors.get(nextCasting.submittedFromKey)
            : undefined);
        if (collapsingHit && collapsingHit.actor.surfaceId === surfaceId) {
          collapsingPileActors.delete(collapsingHit.actor.key);
          actor = collapsingHit.actor;
          dirtyLayers = true;
        }
      }

      if (!actor) {
        const syntheticCard: LiveSceneCard = {
          key: nextCasting.key,
          visualId: nextCasting.visualId,
          kind: "card",
          zone: "hand",
          x: nextCasting.stageCenterX,
          y: nextCasting.stageCenterY,
          width: nextCasting.stageWidth,
          rotateDeg: 0,
          order: 1000,
          faceDown: false,
          deck: nextCasting.deck,
        };
        actor = createActor(syntheticCard, surfaceId, surface);
        actor.currentSpace = "foreground";
        actor.homeSpace = "foreground";
        syncActorShadows(actor);
        foregroundGroup.add(actor.group);
        freshlySpawned = true;
        dirtyLayers = true;
      } else {
        if (transferActorToForeground(actor)) dirtyLayers = true;
      }

      actor.key = nextCasting.key;
      if (nextCasting.visualId) actor.visualId = nextCasting.visualId;
      actor.zone = "casting";
      actor.faceDown = false;
      actor.inspected = false;
      actor.inspectReturning = false;
      actor.flipTarget = false;
      actor.flipProgress = 0;
      actor.raised = false;
      actor.emergeDelaySec = 0;
      abandonCombatMotion(actor);
      actor.motionMode = "releaseToCasting";
      if (!actor.group.visible) {
        actor.group.visible = true;
        dirtyLayers = true;
      }
      actor.faceMesh.visible = true;
      if (actor.backFaceMesh) actor.backFaceMesh.visible = false;
      if (actor.backLayer && actor.backLayer.visible) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        dirtyLayers = true;
      }
      if (actor.frontFilmLayer && !actor.frontFilmLayer.visible) {
        actor.frontFilmLayer.visible = true;
        dirtyLayers = true;
      }
      actor.sourceGlow.visible = false;
      actor.rimMesh.visible = true;
      actor.rimMesh.geometry = sourceRimGeo;
      actor.rimMesh.material = selectedLight;

      // Register active casting ownership BEFORE binding face textures so
      // `isLiveActor(actor)` succeeds synchronously for cached textures.
      castingActor = actor;
      activeCasting = nextCasting;
      castingOriginPileKey = nextCasting.originPileKey ?? castingOriginPileKey;
      castingSubmittedFromKey = nextCasting.submittedFromKey ?? nextCasting.key;
      castingVisualId = nextCasting.visualId ?? actor.visualId ?? null;
      castingFaceUrl = nextCasting.faceUrl;
      castingFallbackName = nextCasting.fallback?.name;

      syncForegroundCardFace(actor, nextCasting);
      applyCastingPose(actor, nextCasting, state.stage, fgOverlayActive);

      if (freshlySpawned) {
        const origin =
          !reducedMotion && !forceImmediateReconcile
            ? resolveOriginForegroundPose(
                undefined,
                nextCasting.originStagePos,
                nextCasting.stageWidth,
                state.stage,
                PHYSICAL_CASTING_Z_OFFSET,
              )
            : null;
        if (origin && !reducedMotion && !forceImmediateReconcile) {
          actor.group.position.copy(origin.position);
          actor.group.quaternion.copy(origin.quaternion);
          actor.currentScale = origin.scale;
        } else {
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
        }
        actor.posVel.set(0, 0, 0);
        applyCardScale(actor);
        actor.initialized = true;
      } else if (reducedMotion || forceImmediateReconcile) {
        actor.posVel.set(0, 0, 0);
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        actor.initialized = true;
      }

      if (!sameExistingCasting && !forceImmediateReconcile && hasHydratedInitialScene) {
        const castMeta: MovementLifecycleMetadata = {
          key: nextCasting.key,
          colorHex: nextCasting.colorHex,
          impactTier: nextCasting.impactTier,
          isViewer: nextCasting.isViewer ?? true,
        };
        lifecycleBus.emitQuick({
          phase: "pickup",
          visualId: nextCasting.visualId ?? actor.visualId ?? nextCasting.key,
          actorInstanceId: actor.actorInstanceId,
          reason: "cast-announce",
          fromSpace: "camera",
          toSpace: "foreground",
          progress: 0,
          category: "stack",
          meta: castMeta,
        });
        lifecycleBus.emitQuick({
          phase: "leave",
          visualId: nextCasting.visualId ?? actor.visualId ?? nextCasting.key,
          actorInstanceId: actor.actorInstanceId,
          reason: "cast-announce",
          fromSpace: "camera",
          toSpace: "foreground",
          progress: 0,
          category: "stack",
          meta: castMeta,
        });
      }
    }

    // 2. Reconcile physical 3D Stack actors (seamless Casting -> Stack handoff +
    //    in-place handle-rotation rebinding + copies/abilities + hover/inspect).
    stackAnimateRims = false;
    if (!nextStack || nextStack.items.length === 0) {
      if (stackActors.size > 0) {
        const toDispose = Array.from(stackActors.values());
        stackActors.clear();
        stackItemsByHandle.clear();
        for (const actor of toDispose) disposeActor(actor);
        dirtyLayers = true;
      }
      activeStack = null;
      activeStackHoverHandle = null;
      activeStackScrollOffset = 0;
    } else {
      const prevStack = activeStack;
      if (!preserveLiveStackHoverAndScroll) {
        if (!prevStack || prevStack.hoveredStackHandle !== nextStack.hoveredStackHandle) {
          activeStackHoverHandle = nextStack.hoveredStackHandle;
        }
        if (!prevStack || prevStack.scrollOffset !== nextStack.scrollOffset) {
          activeStackScrollOffset = clampPhysicalStackScroll(
            nextStack.scrollOffset,
            nextStack.items.length,
            nextStack.visibleTitles,
          );
        } else {
          activeStackScrollOffset = clampPhysicalStackScroll(
            activeStackScrollOffset,
            nextStack.items.length,
            nextStack.visibleTitles,
          );
        }
      } else {
        activeStackScrollOffset = clampPhysicalStackScroll(
          activeStackScrollOffset,
          nextStack.items.length,
          nextStack.visibleTitles,
        );
      }
      if (
        activeStackHoverHandle &&
        !nextStack.items.some((item) => item.stackHandle === activeStackHoverHandle)
      ) {
        activeStackHoverHandle = null;
      }

      const effectiveStack: LivePhysicalStackState = {
        ...nextStack,
        hoveredStackHandle: activeStackHoverHandle,
        scrollOffset: activeStackScrollOffset,
        inspectedStackHandle:
          nextInspect &&
          nextStack.items.some((item) => item.stackHandle === nextInspect.key)
            ? nextInspect.key
            : nextStack.inspectedStackHandle,
      };
      activeStack = effectiveStack;

      const layout = computePhysicalStackLayout(
        effectiveStack,
        state.stage,
        fgOverlayActive,
      );
      const remainingOldStack = new Map(stackActors);
      const nextStackActors = new Map<string, CardActor>();
      const nextStackItems = new Map<string, LivePhysicalStackItem>();
      const flame = usesFlame(activeQuality, reducedMotion);
      const nowSec = performance.now() * 0.001;
      const viewerSeatId = state.playmats?.find((m) => m.isViewer)?.seatId;

      const takeOldStackBy = (
        pred: (handle: string, candidate: CardActor) => boolean,
      ): CardActor | null => {
        for (const [oldHandle, candidate] of remainingOldStack) {
          if (pred(oldHandle, candidate)) {
            remainingOldStack.delete(oldHandle);
            return candidate;
          }
        }
        return null;
      };

      for (const item of effectiveStack.items) {
        const slot = layout.slotsByHandle.get(item.stackHandle);
        if (!slot) continue;
        nextStackItems.set(item.stackHandle, item);

        let actor: CardActor | null = null;
        let freshlySpawned = false;
        let fromCasting = false;

        // 2a. Match existing stack actor (handle rotation safe: visualId -> stackHandle -> sourceObjectHandle).
        if (!forceImmediateReconcile) {
          if (item.visualId) {
            actor = takeOldStackBy((_h, c) => c.visualId === item.visualId);
          }
          if (!actor && remainingOldStack.has(item.stackHandle)) {
            const candidate = remainingOldStack.get(item.stackHandle)!;
            if (!candidate.visualId || !item.visualId || candidate.visualId === item.visualId) {
              actor = candidate;
              remainingOldStack.delete(item.stackHandle);
            }
          }
          if (!actor && item.sourceObjectHandle && !item.isCopy && item.kind === "spell") {
            actor = takeOldStackBy(
              (_h, c) =>
                c.stackSourceHandle !== null &&
                c.stackSourceHandle === item.sourceObjectHandle &&
                (!c.visualId || !item.visualId || c.visualId === item.visualId),
            );
          }
        }

        // 2b. Claim outgoing Casting actor when spell commits Casting -> Stack!
        if (!actor && !forceImmediateReconcile && outgoingCastingActor && !item.isCopy) {
          const matchesVisual =
            Boolean(item.visualId) &&
            Boolean(outgoingCastingVisualId) &&
            item.visualId === outgoingCastingVisualId;
          const matchesHandle =
            item.sourceObjectHandle !== null &&
            (item.sourceObjectHandle === outgoingCastingKey ||
              item.sourceObjectHandle === outgoingCastingSubmittedFromKey);
          const hasBothVisualIds =
            Boolean(item.visualId) && Boolean(outgoingCastingVisualId);
          const matchesLocalCommitFallback =
            !hasBothVisualIds &&
            item.kind === "spell" &&
            (!viewerSeatId || item.controllerSeatId === viewerSeatId) &&
            ((Boolean(item.faceUrl) && item.faceUrl === outgoingCastingFaceUrl) ||
              (Boolean(item.fallback?.name) &&
                item.fallback?.name === outgoingCastingFallbackName));
          if (matchesVisual || matchesHandle || matchesLocalCommitFallback) {
            actor = outgoingCastingActor;
            outgoingCastingActor = null;
            fromCasting = true;
            dirtyLayers = true;
          }
        }

        // 2c. Claim directly from tabletop/hand `actors` (e.g. direct cast without local draft).
        if (!actor && !forceImmediateReconcile && !item.isCopy && item.kind === "spell") {
          let claimedKey: string | null = null;
          if (item.visualId) {
            for (const [k, candidate] of actors) {
              if (candidate.visualId === item.visualId && !activeBoardKeys.has(k)) {
                claimedKey = k;
                break;
              }
            }
          }
          if (
            !claimedKey &&
            item.sourceObjectHandle &&
            actors.has(item.sourceObjectHandle) &&
            !activeBoardKeys.has(item.sourceObjectHandle)
          ) {
            const candidate = actors.get(item.sourceObjectHandle)!;
            if (!candidate.visualId || !item.visualId || candidate.visualId === item.visualId) {
              claimedKey = item.sourceObjectHandle;
            }
          }
          if (claimedKey) {
            actor = actors.get(claimedKey)!;
            actors.delete(claimedKey);
            if (transferActorToForeground(actor)) dirtyLayers = true;
            fromCasting = true;
          }
        }

        const { id: surfaceId, surface } = surfaceFor(item.deck);
        if (!actor) {
          const syntheticCard: LiveSceneCard = {
            key: item.stackHandle,
            visualId: item.visualId,
            kind: "card",
            zone: "hand",
            x: slot.stageCenterX,
            y: slot.stageCenterY,
            width: slot.stageWidth,
            rotateDeg: 0,
            order: slot.depthOrder,
            faceDown: false,
            deck: item.deck,
          };
          actor = createActor(syntheticCard, surfaceId, surface);
          actor.currentSpace = "foreground";
          actor.homeSpace = "foreground";
          syncActorShadows(actor);
          foregroundGroup.add(actor.group);
          freshlySpawned = true;
          dirtyLayers = true;
        } else {
          if (transferActorToForeground(actor)) dirtyLayers = true;
        }

        actor.key = item.stackHandle;
        if (item.visualId) actor.visualId = item.visualId;
        actor.zone = "stack";
        actor.stackSourceHandle = item.sourceObjectHandle;
        // Register in `stackActors` BEFORE binding face/back textures so
        // `isLiveActor(actor)` succeeds synchronously for cached textures.
        stackActors.set(item.stackHandle, actor);
        nextStackActors.set(item.stackHandle, actor);
        actor.faceDown = false;
        actor.raised = slot.raised;
        actor.emergeDelaySec = 0;
        abandonCombatMotion(actor);
        actor.travelLifecycle = undefined;
        actor.motionMode = fromCasting ? "castingToStack" : "normal";
        if (actor.group.visible !== slot.visible) {
          actor.group.visible = slot.visible;
          dirtyLayers = true;
        }

        const isInspected = Boolean(
          nextInspect && nextInspect.key === item.stackHandle,
        );
        if (isInspected && nextInspect) {
          const wasInspected = actor.inspected;
          actor.inspected = true;
          actor.inspectReturning = false;
          if (!wasInspected) {
            actor.inspectAge = 0;
            actor.flipTarget = nextInspect.flipped;
            actor.flipProgress = nextInspect.flipped ? 1 : 0;
            if (!forceImmediateReconcile && hasHydratedInitialScene) {
              lifecycleBus.emitQuick({
                phase: "pickup",
                visualId: actor.visualId ?? item.stackHandle,
                actorInstanceId: actor.actorInstanceId,
                reason: "inspect-enter",
                fromSpace: "foreground",
                toSpace: "foreground",
                progress: 0,
                category: "zone",
              });
            }
          } else if (actor.flipTarget !== nextInspect.flipped) {
            flipInspectedCard(actor, nextInspect.flipped);
          }
        } else if (actor.inspected) {
          actor.inspected = false;
          actor.inspectReturning = !reducedMotion;
          actor.flipTarget = false;
          actor.flipProgress = 0;
          if (!forceImmediateReconcile && hasHydratedInitialScene) {
            lifecycleBus.emitQuick({
              phase: "leave",
              visualId: actor.visualId ?? item.stackHandle,
              actorInstanceId: actor.actorInstanceId,
              reason: "inspect-return",
              fromSpace: "foreground",
              toSpace: "foreground",
              progress: 0,
              category: "zone",
            });
          }
        }

        if (syncStackActorInspectFaces(actor, item)) dirtyLayers = true;
        syncForegroundCardFace(actor, item);

        // Stack target / selection highlight rim.
        if (!isInspected && item.rim) {
          actor.sourceGlow.visible = false;
          actor.rimMesh.visible = true;
          actor.rimMesh.geometry =
            item.rim === "playable" || item.rim === "gold" || item.rim === "teal"
              ? sourceRimGeo
              : rimGeo;
          if (item.rim === "playable" && flame) {
            flameLight ??= makeLight("flame");
            actor.rimMesh.material = flameLight.material;
            stackAnimateRims = true;
          } else if (item.rim === "gold") {
            actor.rimMesh.material = selectedLight;
          } else if (item.rim === "playable" || item.rim === "teal") {
            actor.rimMesh.material = staticLight;
          } else {
            actor.rimMesh.material = sharedRimMaterials[item.rim];
          }
        } else {
          actor.sourceGlow.visible = false;
          actor.rimMesh.visible = false;
        }

        if (isInspected && nextInspect) {
          applyStackInspectPose(
            actor,
            item,
            nextInspect,
            state,
            !reducedMotion && actorHasLiveInspectEffect(actor) ? nowSec : 0,
          );
        } else {
          applyStackSlotPose(actor, slot, state.stage, Boolean(nextInspect));
        }

        if (freshlySpawned) {
          const origin =
            !reducedMotion && !forceImmediateReconcile
              ? resolveOriginForegroundPose(
                  item.originKey,
                  undefined,
                  slot.stageWidth,
                  state.stage,
                  slot.depthZOffset,
                )
              : null;
          if (origin) {
            actor.group.position.copy(origin.position);
            actor.group.quaternion.copy(origin.quaternion);
            actor.currentScale = origin.scale;
          } else if (!reducedMotion && !forceImmediateReconcile) {
            actor.group.position.set(
              actor.targetPosition.x + 0.08,
              actor.targetPosition.y - 0.1,
              actor.targetPosition.z,
            );
            actor.group.quaternion.copy(actor.targetQuaternion);
            actor.currentScale = actor.targetScale * 0.86;
          } else {
            actor.group.position.copy(actor.targetPosition);
            actor.group.quaternion.copy(actor.targetQuaternion);
            actor.currentScale = actor.targetScale;
          }
          actor.posVel.set(0, 0, 0);
          applyCardScale(actor);
          actor.initialized = true;
        } else if (reducedMotion || forceImmediateReconcile) {
          actor.posVel.set(0, 0, 0);
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          applyCardScale(actor);
          actor.initialized = true;
        }

        if ((fromCasting || freshlySpawned) && !forceImmediateReconcile && hasHydratedInitialScene) {
          const originPos =
            (item.originKey ? getCardWorldPosition(item.originKey) : null) ??
            getSeatWorldPosition(item.controllerSeatId) ??
            undefined;
          const commitMeta: MovementLifecycleMetadata = {
            key: item.stackHandle,
            colorHex: item.colorHex,
            impactTier: item.impactTier,
            isAbility: item.kind !== "spell",
            isViewer: item.isViewer ?? (viewerSeatId ? item.controllerSeatId === viewerSeatId : undefined),
            originPos,
            worldPos: getTableCenter(),
          };
          const commitReason = item.isCopy ? "spell-copy-created" : "cast-commit";
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: item.visualId ?? actor.visualId ?? item.stackHandle,
            actorInstanceId: actor.actorInstanceId,
            reason: commitReason,
            fromSpace: "foreground",
            toSpace: "foreground",
            progress: 0,
            category: "stack",
            meta: commitMeta,
          });
          lifecycleBus.emitQuick({
            phase: "impact",
            visualId: item.visualId ?? actor.visualId ?? item.stackHandle,
            actorInstanceId: actor.actorInstanceId,
            reason: commitReason,
            fromSpace: "foreground",
            toSpace: "foreground",
            progress: 1,
            category: "stack",
            meta: commitMeta,
          });
        }

        nextStackActors.set(item.stackHandle, actor);
      }

      stackActors.clear();
      for (const [k, a] of nextStackActors) stackActors.set(k, a);
      stackItemsByHandle.clear();
      for (const [k, it] of nextStackItems) stackItemsByHandle.set(k, it);
      for (const unused of remainingOldStack.values()) {
        disposeActor(unused);
        dirtyLayers = true;
      }
    }

    // 3. Stash any outgoing Casting actor not yet claimed by the stack or tabletop
    //    so `syncPhysicalDecisionTray` (either in this same update or after
    //    `DecisionStage`'s commit effect) can claim the exact same actor instance.
    if (outgoingCastingActor) {
      if (!forceImmediateReconcile && !nextCasting) {
        flushPendingCastingHandoff();
        pendingCastingHandoff = {
          actor: outgoingCastingActor,
          key: outgoingCastingKey ?? outgoingCastingActor.key,
          visualId: outgoingCastingVisualId ?? outgoingCastingActor.visualId ?? null,
          submittedFromKey: outgoingCastingSubmittedFromKey,
          originPileKey: outgoingCastingOriginPileKey,
          remainingUpdates: 1,
          expiresAtMs: performance.now() + 80,
        };
      } else {
        retireOutgoingCastingActor(outgoingCastingActor, outgoingCastingOriginPileKey);
      }
      dirtyLayers = true;
    }

    // Keep unused prevCasting reference silent if needed.
    void prevCasting;
    animateRims =
      boardAnimateRims ||
      pileAnimateRims ||
      stackAnimateRims ||
      openingAnimateRims ||
      decisionAnimateRims;
    return dirtyLayers;
  }

  function retireOutgoingCastingActor(
    actor: CardActor,
    originPileKey: string | null,
  ): void {
    if (originPileKey && !reducedMotion && !forceImmediateReconcile) {
      const sep = originPileKey.lastIndexOf(":");
      const seatId = sep > 0 ? originPileKey.slice(0, sep) : "";
      const rawKind = sep > 0 ? originPileKey.slice(sep + 1) : "";
      const kind = (rawKind === "exile" || rawKind === "library"
        ? rawKind
        : "graveyard") as LivePhysicalPileKind;
      const originPose = resolvePileOriginForegroundPose(
        originPileKey,
        kind,
        seatId,
      );
      actor.inspected = false;
      actor.inspectReturning = false;
      actor.rimMesh.visible = false;
      actor.sourceGlow.visible = false;
      actor.targetPosition.copy(originPose.position);
      actor.targetQuaternion.copy(originPose.quaternion);
      actor.targetScale = originPose.scale;
      actor.posVel.set(0, 0, 0);
      const existingCollapse = collapsingPileActors.get(actor.key);
      if (existingCollapse) disposeActor(existingCollapse.actor);
      collapsingPileActors.set(actor.key, {
        actor,
        originKey: originPileKey,
        pileKey: originPileKey,
        startedAtMs: performance.now(),
      });
    } else {
      disposeActor(actor);
    }
  }

  function flushPendingCastingHandoff(): boolean {
    if (!pendingCastingHandoff) return false;
    const held = pendingCastingHandoff;
    pendingCastingHandoff = null;
    retireOutgoingCastingActor(held.actor, held.originPileKey);
    return true;
  }

  // ---------------------------------------------------------------------------
  // Phase 6: Authoritative Zone Travel, Combat Choreography, Physical Opening
  // Hand, and Physical 3D Decision Trays

  function resolveBoardPileWorldPose(
    seatId: string,
    zone: string,
    incomingCards?: readonly LiveSceneCard[],
    stage?: { width: number; height: number },
  ): { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: number } | null {
    const pileKey = `${seatId}:${zone}`;
    const pileActor = actors.get(pileKey);
    if (pileActor) {
      return {
        position: pileActor.targetPosition.clone(),
        quaternion: pileActor.targetQuaternion.clone(),
        scale: pileActor.targetScale || pileActor.currentScale || 1,
      };
    }
    if (zone === "exile") {
      const refActor =
        actors.get(`${seatId}:graveyard`) ?? actors.get(`${seatId}:library`);
      const marker = exileMarkers.get(pileKey);
      if (marker) {
        const recoveredScale =
          marker.scale.y > 0 && marker.scale.y !== 1
            ? (marker.scale.y * 2 * LIP_Y) / SLEEVE_HEIGHT
            : (refActor?.baseBoardScale ?? 1);
        return {
          position: marker.position.clone().add(new THREE.Vector3(0, 0.08, 0)),
          quaternion: marker.quaternion.clone(),
          scale: Math.max(0.35, recoveredScale),
        };
      }
      const incomingExile = incomingCards?.find((c) => c.key === pileKey);
      const effectiveStage = stage ?? (currentStage.width > 0 ? currentStage : undefined);
      if (incomingExile && effectiveStage) {
        const pose = stageToTableWorld(
          incomingExile.x,
          incomingExile.y,
          incomingExile.width,
          effectiveStage,
        );
        return {
          position: new THREE.Vector3(pose.x, BOARD_Y + 0.06, pose.z),
          quaternion: cardTargetQuaternion("pile", false, incomingExile.rotateDeg),
          scale: Math.max(0.35, pose.scale),
        };
      }
      // Fallback near seat graveyard if exile lip hasn't appeared yet.
      const gyActor = actors.get(`${seatId}:graveyard`);
      if (gyActor) {
        return {
          position: gyActor.targetPosition.clone().add(new THREE.Vector3(0, 0.04, 0.45)),
          quaternion: gyActor.targetQuaternion.clone(),
          scale: gyActor.targetScale || 1,
        };
      }
    }
    const mat = matPoses.find((m) => m.seatId === seatId);
    if (mat) {
      const xOffset = zone === "library" ? -mat.mw * 0.36 : mat.mw * 0.36;
      return {
        position: new THREE.Vector3(mat.cx + xOffset, BOARD_Y + 0.14, mat.cz + mat.mh * 0.2),
        quaternion: cardTargetQuaternion("pile", zone === "library", zone === "graveyard" ? 90 : 0),
        scale: 1,
      };
    }
    return null;
  }

  function resolveOpponentHandWorldPose(
    seatId: string,
  ): { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: number } | null {
    const prefix = `${seatId}:back:`;
    let bestActor: CardActor | null = null;
    let bestIndex = -1;
    for (const [k, a] of actors) {
      if (!k.startsWith(prefix)) continue;
      const idx = Number.parseInt(k.slice(prefix.length), 10);
      const safeIdx = Number.isFinite(idx) ? idx : 0;
      if (safeIdx >= bestIndex) {
        bestIndex = safeIdx;
        bestActor = a;
      }
    }
    if (bestActor) {
      return {
        position: bestActor.targetPosition.clone(),
        quaternion: bestActor.targetQuaternion.clone(),
        scale: bestActor.targetScale || bestActor.currentScale || 0.9,
      };
    }
    const mat = matPoses.find((m) => m.seatId === seatId);
    if (mat) {
      return {
        position: new THREE.Vector3(mat.cx, BOARD_Y + 0.32, mat.cz - mat.mh * 0.48),
        quaternion: cardTargetQuaternion("battlefield", true, 180),
        scale: 0.9,
      };
    }
    const lib = actors.get(`${seatId}:library`);
    if (lib) {
      return {
        position: lib.targetPosition.clone().add(new THREE.Vector3(0, 0.24, -0.35)),
        quaternion: cardTargetQuaternion("battlefield", true, 180),
        scale: lib.targetScale || 0.85,
      };
    }
    return null;
  }

  function cancelAllTransientMovements(): void {
    if (pendingCastingHandoff) {
      disposeActor(pendingCastingHandoff.actor);
      pendingCastingHandoff = null;
    }
    if (pendingHandHandoffs.size > 0) {
      const heldHands = Array.from(pendingHandHandoffs.values());
      pendingHandHandoffs.clear();
      for (const entry of heldHands) {
        disposeActor(entry.actor);
      }
    }
    const travelToDispose = Array.from(transientTravelActors.values());
    transientTravelActors.clear();
    for (const entry of travelToDispose) {
      disposeActor(entry.actor);
    }
    const collapseToDispose = Array.from(collapsingPileActors.values());
    collapsingPileActors.clear();
    for (const entry of collapseToDispose) {
      disposeActor(entry.actor);
    }
    libraryShufflePulses.clear();
    pendingArrivalsByKey.clear();
    pendingArrivalsByVisual.clear();
    pendingAnonymousHandArrivals.clear();
    deferredAnonymousHandDepartures.length = 0;
    plannedBattlefieldDepartures.clear();
    vfx.clear();
    pendingImpacts.length = 0;
    pendingImpulses.length = 0;
    thumps.length = 0;
    shakeDuration = 0;
    shakeStrength = 0;
    cancelDepartures();
    for (const actor of actors.values()) {
      abandonCombatMotion(actor);
      actor.travelLifecycle = undefined;
      actor.emergeDelaySec = 0;
    }
  }

  function launchTransientTravel(options: {
    actor: CardActor;
    toPos: THREE.Vector3;
    toQuat: THREE.Quaternion;
    toScale: number;
    fromSpace: CardCoordinateSpace;
    toSpace: CardCoordinateSpace;
    delaySec: number;
    deferUntilDelay?: boolean | undefined;
    waitForTravelId?: string | undefined;
    durationSec: number;
    arcHeight: number;
    flipFaceDown: boolean;
    flipFaceUp: boolean;
    ceaseShrink?: boolean | undefined;
    revealCard?: {
      faceUrl?: string | undefined;
      fallback?: LiveCardFallback | undefined;
      print?: TablePrint | undefined;
    } | undefined;
    breaksContinuity: boolean;
    reason: string;
    batchId: string;
    category: string;
    visualId: string;
    meta?: MovementLifecycleMetadata | undefined;
  }): string | null {
    const { actor } = options;
    const fromWorldPos = { x: actor.group.position.x, z: actor.group.position.z };
    const toWorldPos = { x: options.toPos.x, z: options.toPos.z };
    const leaveMeta: MovementLifecycleMetadata = {
      ...options.meta,
      worldPos: options.meta?.worldPos ?? fromWorldPos,
    };
    const impactMeta: MovementLifecycleMetadata = {
      ...options.meta,
      worldPos: toWorldPos,
    };
    actor.inspected = false;
    actor.inspectReturning = false;
    abandonCombatMotion(actor);
    actor.rimMesh.visible = false;
    actor.sourceGlow.visible = false;
    actor.zone = "travel";
    if (options.toSpace === "foreground" && actor.currentSpace === "foreground") {
      if (actor.group.parent !== foregroundGroup) {
        foregroundGroup.add(actor.group);
      }
      syncActorShadows(actor);
    } else if (actor.currentSpace !== "world") {
      spaceRig.updateMatrices();
      const transferred = reparentCardPreservingWorldPose(
        actor.group,
        actor.currentSpace,
        "world",
        spaceRig,
      );
      actor.currentSpace = "world";
      syncActorShadows(actor);
      actor.currentScale = transferred.pose.scale.x;
      applyCardScale(actor);
    } else if (actor.group.parent !== boardGroup) {
      boardGroup.add(actor.group);
      syncActorShadows(actor);
    }
    if (options.flipFaceDown) {
      if (actor.backFaceMesh) actor.backFaceMesh.visible = false;
      if (actor.backLayer) actor.backLayer.visible = true;
      if (actor.backingLayer) actor.backingLayer.visible = true;
    }
    const deferStart =
      !reducedMotion &&
      options.durationSec > 0 &&
      Boolean(options.deferUntilDelay && (options.delaySec > 0 || options.waitForTravelId));
    actor.group.visible = !deferStart;
    if (isCardDiagnosticsEnabled()) {
      diagTransientTravelLaunched += 1;
      diagRecentTravelEvents.push({
        actorInstanceId: actor.actorInstanceId,
        materialInstanceId: actor.materialInstanceId,
        visualId: options.visualId ?? actor.visualId ?? null,
        reason: options.reason,
        batchId: options.batchId ?? null,
        fromSpace: options.fromSpace,
        toSpace: options.toSpace,
      });
      if (diagRecentTravelEvents.length > 32) {
        diagRecentTravelEvents.shift();
      }
    }
    const id = `travel:${++transientTravelSeq}`;
    if (reducedMotion || options.durationSec <= 0) {
      lifecycleBus.emitQuick({
        phase: "pickup",
        visualId: options.visualId,
        actorInstanceId: actor.actorInstanceId,
        reason: options.reason,
        fromSpace: options.fromSpace,
        toSpace: options.toSpace,
        progress: 0,
        batchId: options.batchId,
        category: options.category,
        meta: leaveMeta,
      });
      lifecycleBus.emitQuick({
        phase: "leave",
        visualId: options.visualId,
        actorInstanceId: actor.actorInstanceId,
        reason: options.reason,
        fromSpace: options.fromSpace,
        toSpace: options.toSpace,
        progress: 0,
        batchId: options.batchId,
        category: options.category,
        meta: leaveMeta,
      });
      lifecycleBus.emitQuick({
        phase: "impact",
        visualId: options.visualId,
        actorInstanceId: actor.actorInstanceId,
        reason: options.reason,
        fromSpace: options.fromSpace,
        toSpace: options.toSpace,
        progress: 1,
        batchId: options.batchId,
        category: options.category,
        meta: impactMeta,
      });
      lifecycleBus.emitQuick({
        phase: "settle",
        visualId: options.visualId,
        actorInstanceId: actor.actorInstanceId,
        reason: options.reason,
        fromSpace: options.fromSpace,
        toSpace: options.toSpace,
        progress: 1,
        batchId: options.batchId,
        category: options.category,
        meta: impactMeta,
      });
      disposeActor(actor);
      return null;
    }

    const entry: TransientTravelEntry = {
      id,
      actor,
      fromPos: actor.group.position.clone(),
      fromQuat: actor.group.quaternion.clone(),
      fromScale: actor.currentScale,
      toPos: options.toPos.clone(),
      toQuat: options.toQuat.clone(),
      toScale: options.toScale,
      fromSpace: options.fromSpace,
      toSpace: options.toSpace,
      delayRemainingSec: Math.max(0, options.delaySec),
      elapsedSec: 0,
      durationSec: Math.max(0.08, options.durationSec * (fastMode ? 0.58 : 1)),
      arcHeight: options.arcHeight,
      flipFaceDown: options.flipFaceDown,
      flipFaceUp: options.flipFaceUp,
      ceaseShrink: Boolean(options.ceaseShrink),
      breaksContinuity: options.breaksContinuity,
      reason: options.reason,
      batchId: options.batchId,
      category: options.category,
      visualId: options.visualId,
      pickupEmitted: !deferStart,
      waitForTravelId: options.waitForTravelId,
      leftEmitted: false,
      impactEmitted: false,
      lastTravelQuarter: 0,
      meta: options.meta,
    };
    transientTravelActors.set(id, entry);
    if (options.revealCard) {
      syncForegroundCardFace(actor, options.revealCard);
    }
    if (!deferStart) {
      lifecycleBus.emitQuick({
        phase: "pickup",
        visualId: entry.visualId,
        actorInstanceId: actor.actorInstanceId,
        reason: entry.reason,
        fromSpace: entry.fromSpace,
        toSpace: entry.toSpace,
        progress: 0,
        batchId: entry.batchId,
        category: entry.category,
        meta: leaveMeta,
      });
    }
    return id;
  }

  function findLiveActorByEndpoint(
    ep: LiveMovementEndpoint | null,
  ): { actor: CardActor; source: "actors" | "stack" | "casting"; mapKey: string } | null {
    if (!ep) return null;
    if (ep.stackHandle && stackActors.has(ep.stackHandle)) {
      return { actor: stackActors.get(ep.stackHandle)!, source: "stack", mapKey: ep.stackHandle };
    }
    if (ep.visualId) {
      for (const [k, a] of stackActors) {
        if (a.visualId === ep.visualId) return { actor: a, source: "stack", mapKey: k };
      }
      if (castingActor && (castingActor.visualId === ep.visualId || castingVisualId === ep.visualId)) {
        return { actor: castingActor, source: "casting", mapKey: castingActor.key };
      }
      for (const [k, a] of actors) {
        if (a.visualId === ep.visualId) return { actor: a, source: "actors", mapKey: k };
      }
    }
    if (ep.handle && actors.has(ep.handle)) {
      return { actor: actors.get(ep.handle)!, source: "actors", mapKey: ep.handle };
    }
    if (ep.handle) {
      for (const [k, a] of stackActors) {
        if (a.stackSourceHandle === ep.handle) return { actor: a, source: "stack", mapKey: k };
      }
      if (castingActor && (castingActor.key === ep.handle || castingSubmittedFromKey === ep.handle)) {
        return { actor: castingActor, source: "casting", mapKey: castingActor.key };
      }
    }
    return null;
  }

  function processAuthoritativeMovementFrame(
    frame: LiveMovementFrame | null | undefined,
    state: LiveMatchSceneState,
  ): boolean {
    forceImmediateReconcile = false;
    pendingArrivalsByKey.clear();
    pendingArrivalsByVisual.clear();
    pendingAnonymousHandArrivals.clear();
    deferredAnonymousHandDepartures.length = 0;
    plannedBattlefieldDepartures.clear();
    if (!frame) {
      lastMovementFrame = null;
      return false;
    }
    if (frame === lastMovementFrame) {
      return false;
    }
    lastMovementFrame = frame;

    const planned = planAuthoritativeJourneys(frame);
    const isDeduplicatedNoOp =
      !planned.resetImmediate &&
      frame.continuityMode === "forward" &&
      frame.fromEventSequence === frame.toEventSequence &&
      frame.events.length === 0;
    if (isCardDiagnosticsEnabled() && !isDeduplicatedNoOp) {
      diagLastMovementContinuityMode = frame.continuityMode;
      diagLastMovementSequence = frame.toEventSequence;
      diagLastMovementEventCount = frame.events.length;
      if (planned.resetImmediate) {
        diagResetMovementFrames += 1;
      } else {
        diagForwardMovementFrames += 1;
      }
    }
    if (planned.resetImmediate) {
      // Hard Replay-Seek & Reconnect Safety: cancel every in-flight forward
      // transition and snap directly to the authoritative state with ZERO
      // invented forward gameplay animations!
      lifecycleFx.setSuppressed(true);
      cancelAllTransientMovements();
      forceImmediateReconcile = true;
      return true;
    }

    if (planned.journeys.length === 0) return false;

    const viewerSeatId = state.playmats?.find((m) => m.isViewer)?.seatId;
    const nextActiveKeys = new Set(state.cards.map((c) => c.key));
    const nextStackHandles = new Set((state.stack?.items ?? []).map((i) => i.stackHandle));
    let dirtyLayers = false;

    const recordPendingArrival = (
      dst: LiveMovementEndpoint,
      arrival: PendingAuthoritativeArrival,
    ): void => {
      if (dst.handle) pendingArrivalsByKey.set(dst.handle, arrival);
      if (dst.visualId) pendingArrivalsByVisual.set(dst.visualId, arrival);
      if (!dst.handle && !dst.visualId && dst.zone === "hand") {
        const list = pendingAnonymousHandArrivals.get(dst.ownerSeatId) ?? [];
        list.push(arrival);
        pendingAnonymousHandArrivals.set(dst.ownerSeatId, list);
      }
    };
    const claimedAnonymousHandKeys = new Set<string>();
    const framePileArrivalCounts = new Map<string, number>();
    const framePileDepartureCounts = new Map<string, number>();
    for (const j of planned.journeys) {
      if (j.destination) {
        const pileKey = `${j.destination.ownerSeatId}:${j.destination.zone}`;
        framePileArrivalCounts.set(pileKey, (framePileArrivalCounts.get(pileKey) ?? 0) + 1);
      }
      if (j.source) {
        const srcPileKey = `${j.source.ownerSeatId}:${j.source.zone}`;
        framePileDepartureCounts.set(srcPileKey, (framePileDepartureCounts.get(srcPileKey) ?? 0) + 1);
      }
    }

    const resolveKnownDestinationReveal = (
      destination: LiveMovementEndpoint,
      batchSize: number,
    ): LiveSceneCard | undefined => {
      if (destination.visibility !== "known" || destination.zone === "library") {
        return undefined;
      }
      const exactDstCard = state.cards.find(
        (c) =>
          c.kind === "card" &&
          ((destination.handle && c.key === destination.handle) ||
            (destination.visualId && c.visualId === destination.visualId)),
      );
      if (exactDstCard) return exactDstCard;
      const pileKey = `${destination.ownerSeatId}:${destination.zone}`;
      if (
        destination.zone === "graveyard" &&
        batchSize === 1 &&
        (framePileArrivalCounts.get(pileKey) ?? 0) === 1 &&
        (framePileDepartureCounts.get(pileKey) ?? 0) === 0
      ) {
        return state.cards.find((c) => c.key === pileKey);
      }
      return undefined;
    };

    const faceDownPileQuaternion = (zone: string): THREE.Quaternion =>
      cardTargetQuaternion("pile", true, zone === "graveyard" ? 90 : 0);

    for (const journey of planned.journeys) {
      const { kind, source, destination, reason, batchId, batchIndex, batchSize, category, delaySec } = journey;

      if (kind === "library-shuffle") {
        const seatId = source?.ownerSeatId ?? destination?.ownerSeatId;
        if (seatId) {
          if (!reducedMotion) {
            libraryShufflePulses.set(`${seatId}:library`, {
              startedAtMs: performance.now() + delaySec * 1000,
              durationMs: fastMode ? 240 : 420,
            });
          }
          const libActor = actors.get(`${seatId}:library`);
          lifecycleBus.emitQuick({
            phase: "pickup",
            visualId: `${seatId}:library`,
            actorInstanceId: libActor?.actorInstanceId ?? 0,
            reason: "shuffle",
            fromSpace: "world",
            toSpace: "world",
            progress: 0,
            batchId,
            category: "hidden",
            meta: {
              accentDelaySec: delaySec,
              isViewer: viewerSeatId ? seatId === viewerSeatId : undefined,
            },
          });
        }
        continue;
      }

      if (kind === "combat-event") {
        const srcFound = findLiveActorByEndpoint(source);
        const visualId = source?.visualId ?? source?.handle ?? destination?.handle ?? "combat";
        const actorId = srcFound?.actor.actorInstanceId ?? 0;
        const phase: MovementLifecyclePhase =
          reason === "combat-damage"
            ? "impact"
            : reason === "remove-from-combat"
              ? "settle"
              : "leave";
        lifecycleBus.emitQuick({
          phase,
          visualId,
          actorInstanceId: actorId,
          reason,
          fromSpace: "world",
          toSpace: "world",
          progress: phase === "settle" ? 1 : phase === "impact" ? 0.9 : 0.1,
          batchId,
          category: "combat",
        });
        continue;
      }

      if (kind === "token-spawn" && destination) {
        recordPendingArrival(destination, {
          sourceWorldPos: null,
          sourceWorldQuat: null,
          sourceScale: null,
          sourceSpace: "world",
          delaySec,
          flipFaceUp: false,
          tokenSpawn: true,
          reason,
          batchId,
          batchIndex,
          batchSize,
          category,
          visualId: destination.visualId,
        });
        continue;
      }

      if (kind === "copy-cease" && source) {
        const found = findLiveActorByEndpoint(source);
        if (found && found.source === "stack" && !nextStackHandles.has(found.mapKey)) {
          stackActors.delete(found.mapKey);
          stackItemsByHandle.delete(found.mapKey);
          launchTransientTravel({
            actor: found.actor,
            toPos: found.actor.group.position.clone().add(new THREE.Vector3(0, 0.35, 0)),
            toQuat: found.actor.group.quaternion.clone(),
            toScale: 0.02,
            fromSpace: "foreground",
            toSpace: "foreground",
            delaySec,
            durationSec: 0.2,
            arcHeight: 0,
            flipFaceDown: false,
            flipFaceUp: false,
            ceaseShrink: true,
            breaksContinuity: true,
            reason,
            batchId,
            category,
            visualId: source.visualId ?? source.stackHandle ?? found.mapKey,
          });
          dirtyLayers = true;
        }
        continue;
      }

      if (kind === "split-spawn" && source && destination) {
        const srcFound = findLiveActorByEndpoint(source);
        let srcWorldPos: THREE.Vector3 | null = null;
        let srcWorldQuat: THREE.Quaternion | null = null;
        let srcScale: number | null = null;
        if (srcFound) {
          srcFound.actor.group.updateWorldMatrix(true, false);
          srcWorldPos = new THREE.Vector3();
          srcWorldQuat = new THREE.Quaternion();
          const tmpScale = new THREE.Vector3();
          srcFound.actor.group.matrixWorld.decompose(srcWorldPos, srcWorldQuat, tmpScale);
          srcScale = Math.max(0.2, tmpScale.x);
        }
        if (
          (destination.zone === "graveyard" ||
            destination.zone === "exile" ||
            destination.zone === "library") &&
          srcWorldPos &&
          srcWorldQuat &&
          !reducedMotion
        ) {
          const dstPose = resolveBoardPileWorldPose(
            destination.ownerSeatId,
            destination.zone,
            state.cards,
            state.stage,
          );
          if (dstPose) {
            const seatDeck = lastCardsByKey.get(`${destination.ownerSeatId}:library`)?.deck;
            const { id: surfaceId, surface } = surfaceFor(seatDeck);
            const syntheticCard: LiveSceneCard = {
              key: `transient:${++transientTravelSeq}`,
              kind: destination.visibility === "anonymous" ? "back" : "card",
              zone: "battlefield",
              x: state.stage.width * 0.5,
              y: state.stage.height * 0.5,
              width: 110,
              rotateDeg: 0,
              order: 200,
              faceDown: destination.zone === "library",
              deck: seatDeck,
            };
            const actor = createActor(syntheticCard, surfaceId, surface);
            actor.group.position.copy(srcWorldPos);
            actor.group.quaternion.copy(srcWorldQuat);
            actor.currentScale = srcScale ?? dstPose.scale;
            applyCardScale(actor);
            actor.initialized = true;
            const resolvedReveal = resolveKnownDestinationReveal(destination, batchSize);
            const canRevealFace = Boolean(
              resolvedReveal && (resolvedReveal.faceUrl || resolvedReveal.fallback),
            );
            if (!canRevealFace) {
              actor.faceDown = true;
              actor.faceMesh.visible = false;
              if (actor.frontFilmLayer) actor.frontFilmLayer.visible = false;
              if (actor.backLayer) actor.backLayer.visible = true;
              if (actor.backingLayer) actor.backingLayer.visible = true;
            }
            launchTransientTravel({
              actor,
              toPos: dstPose.position,
              toQuat: canRevealFace ? dstPose.quaternion : faceDownPileQuaternion(destination.zone),
              toScale: dstPose.scale,
              fromSpace: "world",
              toSpace: "world",
              delaySec,
              durationSec: 0.3,
              arcHeight: 0.85,
              flipFaceDown: journey.flipFaceDown,
              flipFaceUp: canRevealFace && journey.flipFaceUp,
              revealCard: canRevealFace ? resolvedReveal : undefined,
              breaksContinuity: journey.breaksContinuity,
              reason,
              batchId,
              category,
              visualId: destination.visualId ?? source.visualId ?? `split:${transientTravelSeq}`,
            });
            dirtyLayers = true;
          }
          continue;
        }
        recordPendingArrival(destination, {
          sourceWorldPos: srcWorldPos,
          sourceWorldQuat: srcWorldQuat,
          sourceScale: srcScale,
          sourceSpace: "world",
          delaySec,
          flipFaceUp: journey.flipFaceUp,
          tokenSpawn: false,
          reason,
          batchId,
          batchIndex,
          batchSize,
          category,
          visualId: destination.visualId,
        });
        continue;
      }

      if (kind === "merge-consume" && source && destination) {
        const srcFound = findLiveActorByEndpoint(source);
        const hostCard = destination.handle
          ? state.cards.find((c) => c.key === destination.handle)
          : undefined;
        const hostWorld = hostCard
          ? stageToTableWorld(hostCard.x, hostCard.y, hostCard.width, state.stage)
          : null;
        if (srcFound && !nextActiveKeys.has(srcFound.mapKey)) {
          if (srcFound.source === "actors") actors.delete(srcFound.mapKey);
          else if (srcFound.source === "stack") {
            stackActors.delete(srcFound.mapKey);
            stackItemsByHandle.delete(srcFound.mapKey);
          } else if (srcFound.source === "casting") {
            clearCastingState();
          }
          let fallbackWorldPos = srcFound.actor.group.position.clone();
          let fallbackScale = srcFound.actor.currentScale;
          if (!hostWorld && srcFound.actor.currentSpace !== "world") {
            srcFound.actor.group.updateWorldMatrix(true, false);
            const wPos = new THREE.Vector3();
            const wQuat = new THREE.Quaternion();
            const wScale = new THREE.Vector3();
            srcFound.actor.group.matrixWorld.decompose(wPos, wQuat, wScale);
            fallbackWorldPos = wPos;
            fallbackScale = Math.max(0.2, wScale.x);
          }
          const toPos = hostWorld
            ? new THREE.Vector3(hostWorld.x, BOARD_Y + 0.14, hostWorld.z)
            : fallbackWorldPos;
          const toQuat = cardTargetQuaternion("battlefield", false, hostCard?.rotateDeg ?? 0);
          launchTransientTravel({
            actor: srcFound.actor,
            toPos,
            toQuat,
            toScale: hostWorld?.scale ?? fallbackScale,
            fromSpace: srcFound.actor.currentSpace,
            toSpace: "world",
            delaySec,
            durationSec: 0.26,
            arcHeight: 0.7,
            flipFaceDown: false,
            flipFaceUp: false,
            breaksContinuity: false,
            reason: "merge",
            batchId,
            category,
            visualId: source.visualId ?? source.handle ?? srcFound.mapKey,
          });
          dirtyLayers = true;
        }
        continue;
      }

      if (kind === "pile-arrival" && destination) {
        const srcPose = source
          ? resolveBoardPileWorldPose(source.ownerSeatId, source.zone, state.cards, state.stage)
          : null;
        recordPendingArrival(destination, {
          sourceWorldPos: srcPose?.position ?? null,
          sourceWorldQuat: srcPose?.quaternion ?? null,
          sourceScale: srcPose?.scale ?? null,
          sourceSpace: "world",
          delaySec,
          flipFaceUp: journey.flipFaceUp,
          tokenSpawn: false,
          reason,
          batchId,
          batchIndex,
          batchSize,
          category,
          visualId: destination.visualId,
        });
        continue;
      }

      if (kind === "pile-departure" && source && destination) {
        const found = findLiveActorByEndpoint(source);
        // Battlefield departures first route through `leaving` + `playDepartures`
        // (rip/burn/glide). Record their authoritative destination so any
        // unclaimed leaver (e.g. sacrifice/tuck without a special rip/burn)
        // still travels cleanly to its authoritative destination in `flushLeaving`.
        if (
          found &&
          found.source === "actors" &&
          found.actor.zone === "battlefield" &&
          !nextActiveKeys.has(found.mapKey)
        ) {
          plannedBattlefieldDepartures.set(found.mapKey, {
            destination,
            flipFaceDown: journey.flipFaceDown,
            breaksContinuity: journey.breaksContinuity,
            reason,
            batchId,
            batchIndex,
            batchSize,
            category,
            delaySec,
          });
          continue;
        }
        if (found && (found.source === "stack" || found.source === "casting" || found.actor.zone === "hand")) {
          const stillActive =
            (found.source === "stack" && nextStackHandles.has(found.mapKey)) ||
            (found.source === "actors" && nextActiveKeys.has(found.mapKey));
          if (!stillActive) {
            const stackMetaItem = found.source === "stack" ? stackItemsByHandle.get(found.mapKey) : undefined;
            const prevCardMeta = found.source === "actors" ? lastCardsByKey.get(found.mapKey) : undefined;
            const depMeta: MovementLifecycleMetadata = {
              key: found.mapKey,
              colorHex: stackMetaItem?.colorHex ?? prevCardMeta?.colorHex,
              impactTier: stackMetaItem?.impactTier ?? prevCardMeta?.impactTier,
              isViewer:
                stackMetaItem?.isViewer ??
                prevCardMeta?.isViewer ??
                (viewerSeatId ? source.ownerSeatId === viewerSeatId : undefined),
              batchIndex,
              batchSize,
              departureKind:
                destination.zone === "exile"
                  ? "burn"
                  : destination.zone === "hand"
                    ? "hand"
                    : destination.zone === "library"
                      ? "library"
                      : "rip",
            };
            if (found.source === "stack") {
              stackActors.delete(found.mapKey);
              stackItemsByHandle.delete(found.mapKey);
            } else if (found.source === "casting") {
              clearCastingState();
            } else {
              actors.delete(found.mapKey);
            }
            let dstPose: {
              position: THREE.Vector3;
              quaternion: THREE.Quaternion;
              scale: number;
            } | null = null;
            if (destination.zone === "hand") {
              found.actor.group.updateWorldMatrix(true, false);
              const fromWorld = new THREE.Vector3();
              found.actor.group.getWorldPosition(fromWorld);
              const exit = handExit(destination.ownerSeatId, fromWorld);
              dstPose = {
                position: exit.position,
                quaternion: cardTargetQuaternion("battlefield", journey.flipFaceDown, 0),
                scale: 1,
              };
            } else {
              dstPose = resolveBoardPileWorldPose(
                destination.ownerSeatId,
                destination.zone,
                state.cards,
                state.stage,
              );
            }
            if (dstPose) {
              launchTransientTravel({
                actor: found.actor,
                toPos: dstPose.position,
                toQuat: dstPose.quaternion,
                toScale: dstPose.scale,
                fromSpace: found.actor.currentSpace,
                toSpace: "world",
                delaySec,
                durationSec: 0.3,
                arcHeight: 1.05,
                flipFaceDown: journey.flipFaceDown,
                flipFaceUp: false,
                breaksContinuity: journey.breaksContinuity,
                reason,
                batchId,
                category,
                visualId: source.visualId ?? source.handle ?? source.stackHandle ?? found.mapKey,
                meta: depMeta,
              });
              dirtyLayers = true;
            } else {
              disposeActor(found.actor);
              dirtyLayers = true;
            }
          }
        } else if (
          !found &&
          source.zone === "hand" &&
          source.visibility === "anonymous" &&
          (destination.zone === "graveyard" ||
            destination.zone === "exile" ||
            destination.zone === "library")
        ) {
          // Opponent anonymous discard / exile / put-back from hidden hand:
          // claim a departing `${ownerSeatId}:back:N` hand actor (or spawn at an
          // existing opponent hand slot) and fly it smoothly to the destination pile.
          const dstPose = resolveBoardPileWorldPose(
            destination.ownerSeatId,
            destination.zone,
            state.cards,
            state.stage,
          );
          const prefix = `${source.ownerSeatId}:back:`;
          let departingKey: string | null = null;
          let departingIndex = -1;
          let fallbackKey: string | null = null;
          let fallbackIndex = -1;
          for (const [k] of actors) {
            if (!k.startsWith(prefix) || claimedAnonymousHandKeys.has(k)) continue;
            const idx = Number.parseInt(k.slice(prefix.length), 10);
            const safeIdx = Number.isFinite(idx) ? idx : 0;
            if (!nextActiveKeys.has(k)) {
              if (safeIdx >= departingIndex) {
                departingIndex = safeIdx;
                departingKey = k;
              }
            } else if (safeIdx >= fallbackIndex) {
              fallbackIndex = safeIdx;
              fallbackKey = k;
            }
          }
          const queuedDrawsForSeat =
            pendingAnonymousHandArrivals.get(source.ownerSeatId) ?? [];
          const dependsOnQueuedDraw =
            !departingKey && !fallbackKey && queuedDrawsForSeat.length > 0;
          const runAnonymousDeparture = (
            extraDelaySec: number,
            waitForTravelId?: string,
          ): boolean => {
            if (reducedMotion) {
              if (hasHydratedInitialScene) {
                const reducedMeta: MovementLifecycleMetadata = {
                  batchIndex: journey.batchIndex,
                  batchSize,
                  worldPos: dstPose
                    ? { x: dstPose.position.x, z: dstPose.position.z }
                    : undefined,
                };
                const anonVis = destination.visualId ?? `anon-discard:${++transientTravelSeq}`;
                for (const phase of ["pickup", "leave", "impact", "settle"] as const) {
                  lifecycleBus.emitQuick({
                    phase,
                    visualId: anonVis,
                    actorInstanceId: 0,
                    reason,
                    fromSpace: "world",
                    toSpace: "world",
                    progress: phase === "impact" || phase === "settle" ? 1 : 0,
                    batchId,
                    category,
                    meta: reducedMeta,
                  });
                }
              }
              return false;
            }
            if (!dstPose) return false;
            let travelActor: CardActor | null = null;
            if (departingKey) {
              claimedAnonymousHandKeys.add(departingKey);
              travelActor = actors.get(departingKey)!;
              actors.delete(departingKey);
            } else {
              const fallbackPose = fallbackKey
                ? (() => {
                    const refActor = actors.get(fallbackKey)!;
                    return {
                      position: refActor.group.position.clone(),
                      quaternion: refActor.group.quaternion.clone(),
                      scale: refActor.currentScale,
                    };
                  })()
                : resolveOpponentHandWorldPose(source.ownerSeatId);
              if (fallbackPose) {
                const seatDeck = lastCardsByKey.get(`${source.ownerSeatId}:library`)?.deck;
                const { id: surfaceId, surface } = surfaceFor(seatDeck);
                const syntheticCard: LiveSceneCard = {
                  key: `transient:${++transientTravelSeq}`,
                  kind: "back",
                  zone: "battlefield",
                  x: state.stage.width * 0.5,
                  y: state.stage.height * 0.5,
                  width: 110,
                  rotateDeg: 0,
                  order: 200,
                  faceDown: true,
                  deck: seatDeck,
                };
                travelActor = createActor(syntheticCard, surfaceId, surface);
                travelActor.faceDown = true;
                travelActor.faceMesh.visible = false;
                if (travelActor.frontFilmLayer) travelActor.frontFilmLayer.visible = false;
                if (travelActor.backLayer) travelActor.backLayer.visible = true;
                if (travelActor.backingLayer) travelActor.backingLayer.visible = true;
                travelActor.group.position.copy(fallbackPose.position);
                travelActor.group.quaternion.copy(fallbackPose.quaternion);
                travelActor.currentScale = fallbackPose.scale;
                applyCardScale(travelActor);
                travelActor.initialized = true;
              }
            }
            if (!travelActor) return false;
            const resolvedReveal = resolveKnownDestinationReveal(destination, batchSize);
            const canRevealFace = Boolean(
              resolvedReveal && (resolvedReveal.faceUrl || resolvedReveal.fallback),
            );
            if (!canRevealFace) {
              travelActor.faceDown = true;
              travelActor.faceMesh.visible = false;
              if (travelActor.frontFilmLayer) travelActor.frontFilmLayer.visible = false;
            }
            launchTransientTravel({
              actor: travelActor,
              toPos: dstPose.position,
              toQuat: canRevealFace
                ? dstPose.quaternion
                : faceDownPileQuaternion(destination.zone),
              toScale: dstPose.scale,
              fromSpace: travelActor.currentSpace,
              toSpace: "world",
              delaySec: waitForTravelId ? delaySec : delaySec + extraDelaySec,
              deferUntilDelay: Boolean(waitForTravelId || extraDelaySec > 0),
              waitForTravelId,
              durationSec: 0.3,
              arcHeight: 1.05,
              flipFaceDown: destination.zone === "library",
              flipFaceUp: canRevealFace,
              revealCard: canRevealFace ? resolvedReveal : undefined,
              breaksContinuity: journey.breaksContinuity,
              reason,
              batchId,
              category,
              visualId: destination.visualId ?? `anon-discard:${transientTravelSeq}`,
            });
            return true;
          };
          if (dependsOnQueuedDraw) {
            const lastQueuedDraw = queuedDrawsForSeat[queuedDrawsForSeat.length - 1];
            const drawDurationSec = Math.max(0.08, 0.28 * (fastMode ? 0.58 : 1));
            const waitSec = (lastQueuedDraw?.delaySec ?? 0) + drawDurationSec;
            deferredAnonymousHandDepartures.push({
              seatId: source.ownerSeatId,
              launch: (waitForTravelId) => runAnonymousDeparture(waitSec, waitForTravelId),
            });
          } else if (runAnonymousDeparture(0)) {
            dirtyLayers = true;
          }
        }
        continue;
      }

      if (kind === "transient-travel" && source && destination) {
        // Pile-to-pile journey (e.g. mill: library -> graveyard, graveyard -> exile).
        const srcPose = resolveBoardPileWorldPose(
          source.ownerSeatId,
          source.zone,
          state.cards,
          state.stage,
        );
        const dstPose = resolveBoardPileWorldPose(
          destination.ownerSeatId,
          destination.zone,
          state.cards,
          state.stage,
        );
        if (srcPose && dstPose) {
          if (reducedMotion) {
            // Preserve pile audio without allocating an invisible transient card.
            for (const phase of ["pickup", "leave", "impact", "settle"] as const) {
              lifecycleBus.emitQuick({
                phase,
                visualId: destination.visualId ?? source.visualId ?? batchId,
                actorInstanceId: 0,
                reason,
                fromSpace: "world",
                toSpace: "world",
                progress: phase === "impact" || phase === "settle" ? 1 : 0,
                batchId,
                category,
                meta: { batchIndex, batchSize },
              });
            }
            continue;
          }
          const seatDeck = lastCardsByKey.get(`${source.ownerSeatId}:library`)?.deck;
          const { id: surfaceId, surface } = surfaceFor(seatDeck);
          const syntheticCard: LiveSceneCard = {
            key: `transient:${++transientTravelSeq}`,
            kind: journey.flipFaceDown || destination.visibility === "anonymous" ? "back" : "card",
            zone: "battlefield",
            x: state.stage.width * 0.5,
            y: state.stage.height * 0.5,
            width: 110,
            rotateDeg: 0,
            order: 200,
            faceDown: source.zone === "library",
            deck: seatDeck,
          };
          const actor = createActor(syntheticCard, surfaceId, surface);
          actor.group.position.copy(srcPose.position);
          actor.group.quaternion.copy(srcPose.quaternion);
          actor.currentScale = srcPose.scale;
          applyCardScale(actor);
          actor.initialized = true;
          const resolvedReveal = resolveKnownDestinationReveal(destination, batchSize);
          const canRevealFace = Boolean(
            resolvedReveal && (resolvedReveal.faceUrl || resolvedReveal.fallback),
          );
          if (!canRevealFace) {
            actor.faceDown = true;
            actor.faceMesh.visible = false;
            if (actor.frontFilmLayer) actor.frontFilmLayer.visible = false;
            if (actor.backLayer) actor.backLayer.visible = true;
            if (actor.backingLayer) actor.backingLayer.visible = true;
          }
          launchTransientTravel({
            actor,
            toPos: dstPose.position,
            toQuat: canRevealFace
              ? dstPose.quaternion
              : faceDownPileQuaternion(destination.zone),
            toScale: dstPose.scale,
            fromSpace: "world",
            toSpace: "world",
            delaySec,
            durationSec: 0.34,
            arcHeight: 1.15,
            flipFaceDown: journey.flipFaceDown,
            flipFaceUp: canRevealFace && journey.flipFaceUp,
            revealCard: canRevealFace ? resolvedReveal : undefined,
            breaksContinuity: journey.breaksContinuity,
            reason,
            batchId,
            category,
            visualId: destination.visualId ?? source.visualId ?? `anon:${transientTravelSeq}`,
            meta: {
              batchIndex,
              batchSize,
              isViewer: viewerSeatId ? destination.ownerSeatId === viewerSeatId : false,
              colorHex: resolvedReveal?.colorHex,
            },
          });
          dirtyLayers = true;
        }
        continue;
      }

      if (kind === "actor-transfer" && source && destination) {
        // Rotation changes below own taps, including optimistic mana payments.
        // A server echo must not start a second trip or sound for the same pivot.
        if (reason === "tap" || reason === "untap") continue;
        // Record lifecycle metadata so when the existing actor transfers spaces
        // (e.g. Stack -> Battlefield on resolve-permanent, or Battlefield -> Hand on bounce),
        // it emits pickup -> leave -> travel -> impact -> settle!
        const found = findLiveActorByEndpoint(source);
        if (found) {
          const toSpace: CardCoordinateSpace =
            destination.zone === "hand"
              ? "camera"
              : destination.zone === "stack"
                ? "foreground"
                : "world";
          const nextCard = destination.handle
            ? state.cards.find((c) => c.key === destination.handle)
            : undefined;
          const transferMeta: MovementLifecycleMetadata = {
            key: destination.handle ?? source.handle,
            colorHex: nextCard?.colorHex,
            isLand: nextCard?.isLand,
            isPermanent: nextCard?.isPermanent ?? destination.zone === "battlefield",
            impactTier: nextCard?.impactTier,
            isViewer:
              nextCard?.isViewer ??
              (viewerSeatId
                ? (destination.controllerSeatId ?? destination.ownerSeatId) === viewerSeatId
                : undefined),
            worldPos:
              found.actor.zone === "battlefield"
                ? { x: found.actor.baseBoardPos.x, z: found.actor.baseBoardPos.z }
                : undefined,
            batchIndex,
            batchSize,
          };
          found.actor.motionMode =
            source.zone === "stack" ? "stackToDestination" : "zoneTravel";
          found.actor.emergeDelaySec = delaySec;
          found.actor.travelLifecycle = {
            reason,
            batchId,
            category,
            fromSpace: found.actor.currentSpace,
            toSpace,
            totalDistance: 1,
            impactEmitted: false,
            lastTravelQuarter: 0,
            arcHeight: source.zone === "stack" ? 0.55 : 0.4,
            meta: transferMeta,
          };
          lifecycleBus.emitQuick({
            phase: "pickup",
            visualId: destination.visualId ?? source.visualId ?? found.actor.key,
            actorInstanceId: found.actor.actorInstanceId,
            reason,
            fromSpace: found.actor.currentSpace,
            toSpace,
            progress: 0,
            batchId,
            category,
            meta: transferMeta,
          });
          if (delaySec <= 0) {
            lifecycleBus.emitQuick({
              phase: "leave",
              visualId: destination.visualId ?? source.visualId ?? found.actor.key,
              actorInstanceId: found.actor.actorInstanceId,
              reason,
              fromSpace: found.actor.currentSpace,
              toSpace,
              progress: 0,
              batchId,
              category,
              meta: transferMeta,
            });
          }
        }
      }
    }

    return dirtyLayers;
  }

  function applyOpeningSlotPose(
    actor: CardActor,
    slot: PhysicalOpeningSlotPose,
    stage: { width: number; height: number },
    tuckedForInspect: boolean,
  ): void {
    const zOffset = slot.depthZOffset + (tuckedForInspect ? -0.18 : 0);
    const mapped = stageToHandLocal(
      slot.stageCenterX,
      slot.stageCenterY,
      slot.stageWidth,
      stage,
      activeFovDeg,
      FOREGROUND_DEPTH - zOffset,
    );
    actor.targetPosition.set(mapped.x, mapped.y, zOffset);
    actor.targetScale = mapped.scale;
    _pileFaceQuat.copy(cardTargetQuaternion("hand", false, 0));
    _pileZQuat.setFromAxisAngle(AXIS_Z, -slot.angleRad);
    _pileFaceQuat.premultiply(_pileZQuat).normalize();
    if (slot.dragged && openingDragGrip) {
      applyDragGripOrientation(actor.targetQuaternion, _pileFaceQuat, openingDragGrip);
    } else {
      actor.targetQuaternion.copy(_pileFaceQuat);
    }
  }

  function applyOpeningInspectPose(
    actor: CardActor,
    card: LivePhysicalOpeningHandCard,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
    timeSec: number,
  ): void {
    const { width, height } = state.stage;
    const centerX = width / 2 - inspection.shiftLeftPx;
    const centerY = height / 2 - inspection.shiftUpPx;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      inspection.targetWidthPx,
      state.stage,
      activeFovDeg,
      FOREGROUND_DEPTH - PHYSICAL_STACK_INSPECT_Z_OFFSET,
    );
    const tilt = computePhysicalCardTilt(inspectPointer.x, inspectPointer.y, {
      mode: "inspect",
      timeSec: reducedMotion ? 0 : timeSec,
      reducedMotion,
    });
    _inspectBaseQuat.copy(cardTargetQuaternion("hand", false, 0));
    const hasFlip = Boolean(card.backFaceUrl);
    const flip = hasFlip
      ? computePhysicalFlipPose("back", actor.flipProgress, {
          baseQuaternion: _inspectBaseQuat,
          liftHeight: 0.08,
          reducedMotion,
        })
      : { quaternion: _inspectBaseQuat, liftZ: 0, angleRad: 0 };
    actor.targetPosition.set(
      mapped.x,
      mapped.y,
      PHYSICAL_STACK_INSPECT_Z_OFFSET + flip.liftZ,
    );
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(tilt.quaternion).multiply(flip.quaternion).normalize();
  }

  function syncPhysicalOpeningHand(
    nextOpening: LivePhysicalOpeningHandState | null,
    nextInspect: LivePhysicalInspectionState | null,
    state: LiveMatchSceneState,
    activeBoardKeys: ReadonlySet<string>,
    fastUpdate = false,
  ): boolean {
    let dirtyLayers = false;
    const prevOpening = activeOpeningHand;
    activeOpeningHand = nextOpening;
    if (!fastUpdate) {
      activeOpeningHoverKey = nextOpening?.hoveredKey ?? null;
      activeOpeningDrag = nextOpening?.draggedCard ?? null;
    }
    openingDragGrip = activeOpeningDrag
      ? syncDragGripState(
          openingDragGrip,
          activeOpeningDrag.key,
          activeOpeningDrag.stageX,
          activeOpeningDrag.stageY,
        )
      : null;
    openingAnimateRims = false;

    if (!nextOpening || nextOpening.cards.length === 0) {
      if (openingActors.size > 0) {
        const libPose = prevOpening
          ? resolveBoardPileWorldPose(prevOpening.seatId, "library", state.cards, state.stage)
          : null;
        for (const [key, actor] of openingActors) {
          openingActors.delete(key);
          openingCardsByKey.delete(key);
          if (libPose && !reducedMotion && !forceImmediateReconcile) {
            launchTransientTravel({
              actor,
              toPos: libPose.position,
              toQuat: libPose.quaternion,
              toScale: libPose.scale,
              fromSpace: "foreground",
              toSpace: "world",
              delaySec: 0,
              durationSec: 0.28,
              arcHeight: 0.85,
              flipFaceDown: true,
              flipFaceUp: false,
              breaksContinuity: true,
              reason: "mulligan-return",
              batchId: `mulligan:${prevOpening?.seatId ?? "seat"}`,
              category: "hidden",
              visualId: actor.visualId ?? key,
            });
          } else {
            disposeActor(actor);
          }
          dirtyLayers = true;
        }
        openingCardsByKey.clear();
      }
      animateRims =
        boardAnimateRims ||
        pileAnimateRims ||
        stackAnimateRims ||
        openingAnimateRims ||
        decisionAnimateRims;
      return dirtyLayers;
    }

    const layout = computeOpeningHandLayout({
      cards: nextOpening.cards,
      viewportWidth: state.stage.width,
      viewportHeight: state.stage.height,
      mode: nextOpening.mode,
      hoveredKey: activeOpeningHoverKey,
      draggedCard: activeOpeningDrag,
      inspectedKey: nextInspect?.key ?? null,
    });
    const desiredKeys = new Set(nextOpening.cards.map((c) => c.key));
    const libPose = resolveBoardPileWorldPose(
      nextOpening.seatId,
      "library",
      state.cards,
      state.stage,
    );
    let cachedLibFgPose: ReturnType<typeof resolvePileOriginForegroundPose> | null = null;
    const getLibFgPose = () => {
      cachedLibFgPose ??= resolvePileOriginForegroundPose(
        `${nextOpening.seatId}:library`,
        "library",
        nextOpening.seatId,
      );
      return cachedLibFgPose;
    };

    // Return removed opening cards (e.g. Mulligan) back into the 3D library pile
    // and pulse a physical library shuffle motion!
    let mulliganReturnedCount = 0;
    for (const [oldKey, oldActor] of openingActors) {
      if (desiredKeys.has(oldKey)) continue;
      openingActors.delete(oldKey);
      openingCardsByKey.delete(oldKey);
      if (libPose && !reducedMotion && !forceImmediateReconcile) {
        launchTransientTravel({
          actor: oldActor,
          toPos: libPose.position,
          toQuat: libPose.quaternion,
          toScale: libPose.scale,
          fromSpace: "foreground",
          toSpace: "world",
          delaySec: mulliganReturnedCount * 0.025,
          durationSec: 0.28,
          arcHeight: 0.85,
          flipFaceDown: true,
          flipFaceUp: false,
          breaksContinuity: true,
          reason: "mulligan-return",
          batchId: `mulligan:${nextOpening.seatId}`,
          category: "hidden",
          visualId: oldActor.visualId ?? oldKey,
        });
        mulliganReturnedCount += 1;
      } else {
        disposeActor(oldActor);
      }
      dirtyLayers = true;
    }
    if (mulliganReturnedCount > 0) {
      if (!reducedMotion) {
        libraryShufflePulses.set(`${nextOpening.seatId}:library`, {
          startedAtMs: performance.now() + 180,
          durationMs: fastMode ? 240 : 420,
        });
      }
      const libActor = actors.get(`${nextOpening.seatId}:library`);
      lifecycleBus.emitQuick({
        phase: "pickup",
        visualId: `${nextOpening.seatId}:library`,
        actorInstanceId: libActor?.actorInstanceId ?? 0,
        reason: "shuffle",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        batchId: `mulligan:${nextOpening.seatId}`,
        category: "hidden",
        meta: { accentDelaySec: 0.18, isViewer: true },
      });
    }

    const hasInspect = Boolean(nextInspect);
    const nowSec = performance.now() * 0.001;

    for (const card of nextOpening.cards) {
      const slot = layout.slotsByKey.get(card.key);
      if (!slot) continue;
      const { id: surfaceId, surface } = surfaceFor(card.deck);
      let actor = openingActors.get(card.key);
      let freshlyDealt = false;

      const openingVisualMismatch = Boolean(
        actor?.visualId && card.visualId && actor.visualId !== card.visualId,
      );
      if (actor && (actor.surfaceId !== surfaceId || openingVisualMismatch)) {
        openingActors.delete(card.key);
        disposeActor(actor);
        actor = undefined;
        dirtyLayers = true;
      }

      // Reclaim if already alive in `actors` (e.g. hand -> bottom selection or re-focus).
      if (!actor && !forceImmediateReconcile) {
        let claimedKey: string | null = null;
        if (card.visualId) {
          for (const [k, candidate] of actors) {
            if (
              candidate.visualId === card.visualId &&
              !activeBoardKeys.has(k) &&
              candidate.surfaceId === surfaceId
            ) {
              claimedKey = k;
              break;
            }
          }
        }
        if (!claimedKey && actors.has(card.key) && !activeBoardKeys.has(card.key)) {
          const candidate = actors.get(card.key)!;
          if (
            candidate.surfaceId === surfaceId &&
            (!candidate.visualId || !card.visualId || candidate.visualId === card.visualId)
          ) {
            claimedKey = card.key;
          }
        }
        if (claimedKey) {
          actor = actors.get(claimedKey)!;
          actors.delete(claimedKey);
          transferActorToForeground(actor);
          openingActors.set(card.key, actor);
          dirtyLayers = true;
        }
      }

      if (!actor) {
        const syntheticCard: LiveSceneCard = {
          key: card.key,
          visualId: card.visualId,
          kind: "card",
          zone: "hand",
          x: slot.stageCenterX,
          y: slot.stageCenterY,
          width: slot.stageWidth,
          rotateDeg: 0,
          order: slot.depthOrder,
          faceDown: false,
          deck: card.deck,
        };
        actor = createActor(syntheticCard, surfaceId, surface);
        actor.currentSpace = "foreground";
        actor.homeSpace = "foreground";
        syncActorShadows(actor);
        foregroundGroup.add(actor.group);
        openingActors.set(card.key, actor);
        freshlyDealt = true;
        dirtyLayers = true;
      }

      actor.key = card.key;
      if (card.visualId) actor.visualId = card.visualId;
      actor.zone = "opening";
      actor.faceDown = false;
      actor.raised = slot.raised;
      const nextVisible = !nextOpening.peeking;
      if (actor.group.visible !== nextVisible) {
        actor.group.visible = nextVisible;
        dirtyLayers = true;
      }
      openingCardsByKey.set(card.key, card);

      const isInspected = Boolean(nextInspect && nextInspect.key === card.key);
      if (isInspected && nextInspect) {
        const wasInspected = actor.inspected;
        actor.inspected = true;
        actor.inspectReturning = false;
        actor.emergeDelaySec = 0;
        if (!wasInspected) {
          actor.inspectAge = 0;
          actor.flipTarget = nextInspect.flipped;
          actor.flipProgress = nextInspect.flipped ? 1 : 0;
          if (!forceImmediateReconcile && hasHydratedInitialScene) {
            lifecycleBus.emitQuick({
              phase: "pickup",
              visualId: actor.visualId ?? card.key,
              actorInstanceId: actor.actorInstanceId,
              reason: "inspect-enter",
              fromSpace: "foreground",
              toSpace: "foreground",
              progress: 0,
              category: "zone",
            });
          }
        } else if (actor.flipTarget !== nextInspect.flipped) {
          flipInspectedCard(actor, nextInspect.flipped);
        }
      } else if (actor.inspected) {
        actor.inspected = false;
        actor.inspectReturning = !reducedMotion;
        actor.flipTarget = false;
        actor.flipProgress = 0;
        if (!forceImmediateReconcile && hasHydratedInitialScene) {
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: actor.visualId ?? card.key,
            actorInstanceId: actor.actorInstanceId,
            reason: "inspect-return",
            fromSpace: "foreground",
            toSpace: "foreground",
            progress: 0,
            category: "zone",
          });
        }
      }

      if (syncStackActorInspectFaces(actor, card)) dirtyLayers = true;
      syncForegroundCardFace(actor, card);

      // Visual rim for selectable/selected bottom cards or companion choices.
      if (!isInspected && (card.selected || card.selectable)) {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = sourceRimGeo;
        actor.rimMesh.material = card.selected ? selectedLight : staticLight;
      } else {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = false;
      }

      if (isInspected && nextInspect) {
        applyOpeningInspectPose(
          actor,
          card,
          nextInspect,
          state,
          !reducedMotion && actorHasLiveInspectEffect(actor) ? nowSec : 0,
        );
      } else {
        applyOpeningSlotPose(actor, slot, state.stage, hasInspect);
      }

      if (freshlyDealt) {
        if (
          !reducedMotion &&
          !forceImmediateReconcile &&
          (nextOpening.dealFromLibrary || mulliganReturnedCount > 0) &&
          nextOpening.mode !== "companion"
        ) {
          // Deal physically from the 3D library pile pose (starting face-down
          // and flipping face-up smoothly into the opening hand fan!).
          const libFgPose = getLibFgPose();
          actor.group.position.copy(libFgPose.position);
          actor.group.quaternion.copy(cardTargetQuaternion("hand", true, 0));
          actor.currentScale = libFgPose.scale;
          actor.emergeDelaySec =
            slot.dealDelaySec + (mulliganReturnedCount > 0 ? 0.16 : 0);
          if (actor.backLayer && !actor.backLayer.visible) {
            actor.backLayer.visible = true;
            if (actor.backingLayer) actor.backingLayer.visible = true;
            dirtyLayers = true;
          }
          lifecycleBus.emitQuick({
            phase: "pickup",
            visualId: card.visualId ?? card.key,
            actorInstanceId: actor.actorInstanceId,
            reason: mulliganReturnedCount > 0 ? "mulligan-draw" : "opening-deal",
            fromSpace: "world",
            toSpace: "foreground",
            progress: 0,
            batchId: `opening:${nextOpening.seatId}`,
            category: "zone",
            meta: {
              batchIndex: slot.index,
              batchSize: nextOpening.cards.length,
              isViewer: true,
            },
          });
        } else {
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          actor.emergeDelaySec = 0;
        }
        actor.posVel.set(0, 0, 0);
        applyCardScale(actor);
        actor.initialized = true;
      } else if (reducedMotion || forceImmediateReconcile) {
        actor.posVel.set(0, 0, 0);
        actor.emergeDelaySec = 0;
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        actor.initialized = true;
      }
    }

    animateRims =
      boardAnimateRims ||
      pileAnimateRims ||
      stackAnimateRims ||
      openingAnimateRims ||
      decisionAnimateRims;
    return dirtyLayers;
  }

  function applyDecisionSlotPose(
    actor: CardActor,
    slot: PhysicalDecisionSlotPose,
    stage: { width: number; height: number },
    faceDown: boolean,
    tuckedForInspect: boolean,
  ): void {
    const zOffset = slot.depthZOffset + (tuckedForInspect ? -0.18 : 0);
    const mapped = stageToHandLocal(
      slot.stageCenterX,
      slot.stageCenterY,
      slot.stageWidth,
      stage,
      activeFovDeg,
      FOREGROUND_DEPTH - zOffset,
    );
    actor.targetPosition.set(mapped.x, mapped.y, zOffset);
    actor.targetScale = mapped.scale;
    const baseDecisionQuat = cardTargetQuaternion("hand", faceDown, 0);
    if (slot.dragged && decisionDragGrip) {
      applyDragGripOrientation(actor.targetQuaternion, baseDecisionQuat, decisionDragGrip);
    } else {
      actor.targetQuaternion.copy(baseDecisionQuat);
    }
  }

  function applyDecisionInspectPose(
    actor: CardActor,
    card: LivePhysicalDecisionCard,
    inspection: LivePhysicalInspectionState,
    state: LiveMatchSceneState,
    timeSec: number,
  ): void {
    const { width, height } = state.stage;
    const centerX = width / 2 - inspection.shiftLeftPx;
    const centerY = height / 2 - inspection.shiftUpPx;
    const mapped = stageToHandLocal(
      centerX,
      centerY,
      inspection.targetWidthPx,
      state.stage,
      activeFovDeg,
      FOREGROUND_DEPTH - PHYSICAL_STACK_INSPECT_Z_OFFSET,
    );
    const tilt = computePhysicalCardTilt(inspectPointer.x, inspectPointer.y, {
      mode: "inspect",
      timeSec: reducedMotion ? 0 : timeSec,
      reducedMotion,
    });
    _inspectBaseQuat.copy(cardTargetQuaternion("hand", false, 0));
    const hasFlip = Boolean(card.backFaceUrl);
    const flip = hasFlip
      ? computePhysicalFlipPose("back", actor.flipProgress, {
          baseQuaternion: _inspectBaseQuat,
          liftHeight: 0.08,
          reducedMotion,
        })
      : { quaternion: _inspectBaseQuat, liftZ: 0, angleRad: 0 };
    actor.targetPosition.set(
      mapped.x,
      mapped.y,
      PHYSICAL_STACK_INSPECT_Z_OFFSET + flip.liftZ,
    );
    actor.targetScale = mapped.scale;
    actor.targetQuaternion.copy(tilt.quaternion).multiply(flip.quaternion).normalize();
  }

  function syncPhysicalDecisionTray(
    nextTray: LivePhysicalDecisionTrayState | null,
    nextInspect: LivePhysicalInspectionState | null,
    state: LiveMatchSceneState,
    fastUpdate = false,
  ): boolean {
    let dirtyLayers = false;
    const prevDecisionId = activeDecisionTray?.decisionId ?? null;
    const trayClosingOrChanged =
      !nextTray ||
      (prevDecisionId !== null && prevDecisionId !== nextTray.decisionId);
    if (nextTray && !forceImmediateReconcile && hasHydratedInitialScene) {
      const reason = decisionTrayMotion(activeDecisionTray, nextTray);
      if (reason) {
        lifecycleBus.emitQuick({
          phase: "leave",
          visualId: nextTray.decisionId,
          actorInstanceId: 0,
          reason,
          fromSpace: reason === "pile-expand" ? "world" : "foreground",
          toSpace: "foreground",
          progress: 0,
          category: "zone",
        });
      }
    }
    activeDecisionTray = nextTray;
    if (!fastUpdate) {
      activeDecisionHoverKey = nextTray?.hoveredKey ?? null;
      activeDecisionFocusKey = nextTray?.focusedKey ?? null;
      activeDecisionDrag = nextTray?.draggedCard ?? null;
    }
    decisionDragGrip = activeDecisionDrag
      ? syncDragGripState(
          decisionDragGrip,
          activeDecisionDrag.key,
          activeDecisionDrag.stageX,
          activeDecisionDrag.stageY,
        )
      : null;
    decisionAnimateRims = false;

    function retireDecisionActor(actor: CardActor, allowReturnAnimation: boolean): void {
      const originKey = actor.decisionOriginKey ?? null;
      if (
        allowReturnAnimation &&
        actor.group.visible &&
        originKey &&
        !reducedMotion &&
        !forceImmediateReconcile
      ) {
        const sep = originKey.lastIndexOf(":");
        const seatId = sep > 0 ? originKey.slice(0, sep) : "";
        const pileKind = sep > 0 ? originKey.slice(sep + 1) : "library";
        const dstPose = resolveBoardPileWorldPose(
          seatId,
          pileKind,
          state.cards,
          state.stage,
        );
        if (dstPose) {
          launchTransientTravel({
            actor,
            toPos: dstPose.position,
            toQuat: dstPose.quaternion,
            toScale: dstPose.scale,
            fromSpace: actor.currentSpace,
            toSpace: "world",
            delaySec: 0,
            durationSec: 0.24,
            arcHeight: 0.45,
            flipFaceDown: !actor.faceDown && pileKind === "library",
            flipFaceUp: false,
            breaksContinuity: pileKind === "library",
            reason: "decision-return",
            batchId: `decision-return:${++transientTravelSeq}`,
            category: "zone",
            visualId: actor.visualId ?? actor.key,
          });
          return;
        }
      }
      disposeActor(actor);
    }

    if (!nextTray || nextTray.zones.every((z) => z.cards.length === 0)) {
      clearDecisionZonePanels();
      if (decisionActors.size > 0) {
        const toRetire = Array.from(decisionActors.values());
        decisionActors.clear();
        decisionCardsByKey.clear();
        for (const actor of toRetire) {
          retireDecisionActor(actor, trayClosingOrChanged);
        }
        dirtyLayers = true;
      }
      animateRims =
        boardAnimateRims ||
        pileAnimateRims ||
        stackAnimateRims ||
        openingAnimateRims ||
        decisionAnimateRims;
      return dirtyLayers;
    }

    const layout = computeDecisionTrayLayout({
      zones: nextTray.zones,
      viewportWidth: state.stage.width,
      viewportHeight: state.stage.height,
      hoveredKey: activeDecisionHoverKey,
      draggedCard: activeDecisionDrag,
      inspectedKey: nextInspect?.key ?? null,
      bounds: nextTray.bounds ?? null,
    });

    // Render subtle smoked dark-glass rounded-rect zone backdrops inside
    // foregroundGroup strictly behind the 3D decision cards (z = -0.04) and in
    // front of inspectScrimMesh, so cards sit crisply above tinted zone surfaces.
    const desiredZonePanelIds = new Set<string>();
    const showZoneBackdrops = !nextTray.peeking && !nextInspect;
    const dropZoneId = activeDecisionDrag?.previewZoneId ?? null;
    for (const zRect of layout.zones) {
      if (!showZoneBackdrops || zRect.zoneId === "subject") continue;
      desiredZonePanelIds.add(zRect.zoneId);
      const panelZ = -0.04;
      const mapped = stageToHandLocal(
        zRect.left + zRect.width * 0.5,
        zRect.top + zRect.height * 0.5,
        zRect.width,
        state.stage,
        activeFovDeg,
        FOREGROUND_DEPTH - panelZ,
      );
      const worldW = Math.max(0.05, mapped.scale * SLEEVE_WIDTH);
      const worldH = Math.max(
        0.05,
        worldW * (zRect.height / Math.max(1, zRect.width)),
      );
      const worldRadius = Math.max(0.03, (16 / Math.max(1, zRect.width)) * worldW);
      let panel = decisionZonePanels.get(zRect.zoneId);
      if (
        !panel ||
        Math.abs(panel.width - worldW) > 0.004 ||
        Math.abs(panel.height - worldH) > 0.004
      ) {
        if (panel) disposeDecisionZonePanel(panel);
        panel = buildDecisionZonePanel(worldW, worldH, worldRadius);
        decisionZonePanels.set(zRect.zoneId, panel);
      }
      panel.group.position.set(mapped.x, mapped.y, panelZ);
      panel.group.visible = true;
      const isHighlighted =
        dropZoneId === zRect.zoneId || nextTray.selectedZoneId === zRect.zoneId;
      panel.fill.material.opacity = isHighlighted ? 0.64 : 0.54;
      panel.border.material.color.setHex(isHighlighted ? 0xf2deb0 : 0xd4c39e);
      panel.border.material.opacity = isHighlighted ? 0.72 : 0.22;
    }
    for (const [panelId, panel] of decisionZonePanels) {
      if (desiredZonePanelIds.has(panelId)) continue;
      disposeDecisionZonePanel(panel);
      decisionZonePanels.delete(panelId);
    }

    const desiredCards = new Map<string, LivePhysicalDecisionCard>();
    for (const zone of nextTray.zones) {
      for (const card of zone.cards) {
        desiredCards.set(card.key, card);
      }
    }

    for (const [oldKey, oldActor] of decisionActors) {
      if (desiredCards.has(oldKey)) continue;
      decisionActors.delete(oldKey);
      decisionCardsByKey.delete(oldKey);
      retireDecisionActor(oldActor, trayClosingOrChanged);
      dirtyLayers = true;
    }

    let cachedOriginFgPose: ReturnType<typeof resolvePileOriginForegroundPose> | null | undefined =
      undefined;
    const getOriginFgPose = () => {
      if (cachedOriginFgPose !== undefined) return cachedOriginFgPose;
      cachedOriginFgPose = nextTray.originPileKey
        ? (() => {
            const sep = nextTray.originPileKey.lastIndexOf(":");
            const seatId = sep > 0 ? nextTray.originPileKey.slice(0, sep) : "";
            const kind = (sep > 0
              ? nextTray.originPileKey.slice(sep + 1)
              : "library") as LivePhysicalPileKind;
            return resolvePileOriginForegroundPose(nextTray.originPileKey, kind, seatId);
          })()
        : null;
      return cachedOriginFgPose;
    };

    const hasInspect = Boolean(nextInspect);
    const nowSec = performance.now() * 0.001;

    for (const [key, card] of desiredCards) {
      const slot = layout.slotsByKey.get(key);
      if (!slot) continue;
      const { id: surfaceId, surface } = surfaceFor(card.deck);
      let actor = decisionActors.get(key);
      let freshlySpawned = false;

      if (actor && actor.surfaceId !== surfaceId) {
        decisionActors.delete(key);
        disposeActor(actor);
        actor = undefined;
        dirtyLayers = true;
      }

      if (!actor && !forceImmediateReconcile && key.startsWith("subject:")) {
        // Claim existing tabletop/hand or casting 3D actor when opening a modal
        // ModeChoice or subject decision so the exact same actor glides into the tray.
        const subjectHandle = key.slice("subject:".length);
        const activeBoardKeys = new Set(state.cards.map((c) => c.key));
        if (
          !state.casting &&
          pendingCastingHandoff &&
          pendingCastingHandoff.actor.surfaceId === surfaceId &&
          ((Boolean(card.visualId) &&
            (pendingCastingHandoff.visualId === card.visualId ||
              pendingCastingHandoff.actor.visualId === card.visualId)) ||
            ((!card.visualId ||
              !pendingCastingHandoff.visualId ||
              card.visualId === pendingCastingHandoff.visualId) &&
              (pendingCastingHandoff.key === subjectHandle ||
                pendingCastingHandoff.submittedFromKey === subjectHandle)))
        ) {
          actor = pendingCastingHandoff.actor;
          pendingCastingHandoff = null;
          actor.currentSpace = "foreground";
          actor.homeSpace = "foreground";
          if (actor.group.parent !== foregroundGroup) {
            foregroundGroup.add(actor.group);
          }
          decisionActors.set(key, actor);
          dirtyLayers = true;
        } else if (
          !state.casting &&
          castingActor &&
          castingActor.surfaceId === surfaceId &&
          ((Boolean(card.visualId) &&
            (castingActor.visualId === card.visualId ||
              castingVisualId === card.visualId)) ||
            ((!card.visualId ||
              !castingActor.visualId ||
              card.visualId === castingActor.visualId) &&
              (castingActor.key === subjectHandle ||
                castingSubmittedFromKey === subjectHandle)))
        ) {
          actor = castingActor;
          clearCastingState();
          actor.currentSpace = "foreground";
          actor.homeSpace = "foreground";
          if (actor.group.parent !== foregroundGroup) {
            foregroundGroup.add(actor.group);
          }
          decisionActors.set(key, actor);
          dirtyLayers = true;
        } else {
          let claimedKey: string | null = null;
          if (card.visualId) {
            for (const [k, candidate] of actors) {
              if (
                candidate.surfaceId === surfaceId &&
                candidate.visualId === card.visualId &&
                !activeBoardKeys.has(k)
              ) {
                claimedKey = k;
                break;
              }
            }
          }
          if (!claimedKey && actors.has(subjectHandle) && !activeBoardKeys.has(subjectHandle)) {
            const candidate = actors.get(subjectHandle)!;
            if (
              candidate.surfaceId === surfaceId &&
              (!card.visualId || !candidate.visualId || candidate.visualId === card.visualId)
            ) {
              claimedKey = subjectHandle;
            }
          }
          if (claimedKey) {
            const claimed = actors.get(claimedKey)!;
            actors.delete(claimedKey);
            if (claimed.currentSpace !== "foreground") {
              spaceRig.updateMatrices();
              const transferred = reparentCardPreservingWorldPose(
                claimed.group,
                claimed.currentSpace,
                "foreground",
                spaceRig,
                {
                  linear: claimed.posVel.clone(),
                  angular: new THREE.Vector3(),
                  scale: new THREE.Vector3(),
                },
              );
              claimed.currentSpace = "foreground";
              claimed.homeSpace = "foreground";
              claimed.currentScale = transferred.pose.scale.x;
              claimed.posVel.copy(transferred.velocity.linear);
              syncActorShadows(claimed);
            }
            abandonCombatMotion(claimed);
            claimed.inspected = false;
            claimed.inspectReturning = false;
            claimed.flipTarget = false;
            claimed.flipProgress = 0;
            actor = claimed;
            decisionActors.set(key, actor);
            dirtyLayers = true;
          } else if (pendingHandHandoffs.size > 0) {
            let handHandoffKey: string | null = null;
            if (card.visualId) {
              for (const [hKey, entry] of pendingHandHandoffs) {
                if (
                  entry.actor.surfaceId === surfaceId &&
                  (entry.visualId === card.visualId || entry.actor.visualId === card.visualId)
                ) {
                  handHandoffKey = hKey;
                  break;
                }
              }
            }
            if (!handHandoffKey && pendingHandHandoffs.has(subjectHandle)) {
              const entry = pendingHandHandoffs.get(subjectHandle)!;
              if (
                entry.actor.surfaceId === surfaceId &&
                (!card.visualId || !entry.visualId || entry.visualId === card.visualId)
              ) {
                handHandoffKey = subjectHandle;
              }
            }
            if (handHandoffKey) {
              const claimed = pendingHandHandoffs.get(handHandoffKey)!.actor;
              pendingHandHandoffs.delete(handHandoffKey);
              if (claimed.currentSpace !== "foreground") {
                spaceRig.updateMatrices();
                const transferred = reparentCardPreservingWorldPose(
                  claimed.group,
                  claimed.currentSpace,
                  "foreground",
                  spaceRig,
                  {
                    linear: claimed.posVel.clone(),
                    angular: new THREE.Vector3(),
                    scale: new THREE.Vector3(),
                  },
                );
                claimed.currentSpace = "foreground";
                claimed.homeSpace = "foreground";
                claimed.currentScale = transferred.pose.scale.x;
                claimed.posVel.copy(transferred.velocity.linear);
                syncActorShadows(claimed);
              }
              abandonCombatMotion(claimed);
              claimed.inspected = false;
              claimed.inspectReturning = false;
              claimed.flipTarget = false;
              claimed.flipProgress = 0;
              actor = claimed;
              decisionActors.set(key, actor);
              dirtyLayers = true;
            }
          }
        }
      }

      if (!actor) {
        const syntheticCard: LiveSceneCard = {
          key,
          visualId: card.faceDown ? undefined : card.visualId,
          kind: card.faceDown ? "back" : "card",
          zone: "hand",
          x: slot.stageCenterX,
          y: slot.stageCenterY,
          width: slot.stageWidth,
          rotateDeg: 0,
          order: slot.depthOrder,
          faceDown: Boolean(card.faceDown),
          deck: card.deck,
        };
        actor = createActor(syntheticCard, surfaceId, surface);
        actor.currentSpace = "foreground";
        actor.homeSpace = "foreground";
        syncActorShadows(actor);
        foregroundGroup.add(actor.group);
        decisionActors.set(key, actor);
        freshlySpawned = true;
        dirtyLayers = true;
      }

      actor.key = key;
      actor.visualId = card.faceDown ? undefined : card.visualId;
      actor.zone = "decision";
      if (freshlySpawned || actor.decisionOriginKey === undefined) {
        actor.decisionOriginKey = nextTray.originPileKey ?? null;
      }
      actor.faceDown = Boolean(card.faceDown);
      actor.raised = slot.raised;
      const nextVisible = !nextTray.peeking && slot.visible;
      if (actor.group.visible !== nextVisible) {
        actor.group.visible = nextVisible;
        dirtyLayers = true;
      }
      decisionCardsByKey.set(key, card);

      const isInspected = Boolean(
        !card.faceDown && nextInspect && nextInspect.key === key,
      );
      if (isInspected && nextInspect) {
        const wasInspected = actor.inspected;
        actor.inspected = true;
        actor.inspectReturning = false;
        actor.emergeDelaySec = 0;
        if (!wasInspected) {
          actor.inspectAge = 0;
          actor.flipTarget = nextInspect.flipped;
          actor.flipProgress = nextInspect.flipped ? 1 : 0;
          if (!forceImmediateReconcile && hasHydratedInitialScene) {
            lifecycleBus.emitQuick({
              phase: "pickup",
              visualId: actor.visualId ?? key,
              actorInstanceId: actor.actorInstanceId,
              reason: "inspect-enter",
              fromSpace: "foreground",
              toSpace: "foreground",
              progress: 0,
              category: "zone",
            });
          }
        } else if (actor.flipTarget !== nextInspect.flipped) {
          flipInspectedCard(actor, nextInspect.flipped);
        }
      } else if (actor.inspected) {
        actor.inspected = false;
        actor.inspectReturning = !reducedMotion && !card.faceDown;
        actor.flipTarget = false;
        actor.flipProgress = 0;
        if (!forceImmediateReconcile && hasHydratedInitialScene) {
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: actor.visualId ?? key,
            actorInstanceId: actor.actorInstanceId,
            reason: "inspect-return",
            fromSpace: "foreground",
            toSpace: "foreground",
            progress: 0,
            category: "zone",
          });
        }
      }

      if (card.faceDown) {
        // Strict hidden-info sanitization: scrub face art & foil whenever a
        // decision card is concealed face-down.
        actor.faceMesh.visible = false;
        if (actor.frontFilmLayer && actor.frontFilmLayer.visible) {
          actor.frontFilmLayer.visible = false;
          dirtyLayers = true;
        }
        if (actor.backFaceMesh && actor.backFaceMesh.visible) {
          actor.backFaceMesh.visible = false;
        }
        if (actor.backLayer && !actor.backLayer.visible) {
          actor.backLayer.visible = true;
          if (actor.backingLayer) actor.backingLayer.visible = true;
          dirtyLayers = true;
        }
        if (actor.faceSourceKey !== "" || actor.faceMaterial.map !== null) {
          actor.releaseFoil?.();
          actor.releaseFoil = undefined;
          actor.faceSourceKey = "";
          actor.faceMaterial.map = null;
          actor.faceMaterial.color.setHex(0xd8d0be);
          actor.faceMaterial.needsUpdate = true;
          pruneUnusedBlobTextures();
        }
      } else {
        if (syncStackActorInspectFaces(actor, card)) dirtyLayers = true;
        syncForegroundCardFace(actor, card);
      }

      const isFocused = activeDecisionFocusKey === key;
      if (!isInspected && !card.disabled && (card.selected || card.rim === "gold")) {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = decisionRimGeo;
        actor.rimMesh.material = decisionSelectedRimMat;
      } else if (!isInspected && !card.disabled && isFocused) {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = decisionRimGeo;
        actor.rimMesh.material = decisionFocusRimMat;
      } else if (!isInspected && !card.disabled && (slot.raised || slot.dragged)) {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = decisionRimGeo;
        actor.rimMesh.material = decisionHoverRimMat;
      } else if (!isInspected && !card.disabled && card.rim) {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = true;
        actor.rimMesh.geometry = decisionRimGeo;
        actor.rimMesh.material =
          card.rim === "offered" ? sharedRimMaterials.offered : decisionHoverRimMat;
      } else {
        actor.sourceGlow.visible = false;
        actor.rimMesh.visible = false;
      }

      if (isInspected && nextInspect) {
        applyDecisionInspectPose(
          actor,
          card,
          nextInspect,
          state,
          !reducedMotion && actorHasLiveInspectEffect(actor) ? nowSec : 0,
        );
      } else {
        applyDecisionSlotPose(
          actor,
          slot,
          state.stage,
          Boolean(card.faceDown),
          hasInspect,
        );
      }

      if (freshlySpawned) {
        const originFgPose = getOriginFgPose();
        if (originFgPose && !reducedMotion && !forceImmediateReconcile) {
          actor.group.position.copy(originFgPose.position);
          actor.group.quaternion.copy(cardTargetQuaternion("hand", true, 0));
          actor.currentScale = originFgPose.scale;
          actor.emergeDelaySec = Math.min(0.14, slot.index * 0.025);
          if (actor.backLayer && !actor.backLayer.visible) {
            actor.backLayer.visible = true;
            if (actor.backingLayer) actor.backingLayer.visible = true;
            dirtyLayers = true;
          }
        } else {
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          actor.emergeDelaySec = 0;
        }
        actor.posVel.set(0, 0, 0);
        applyCardScale(actor);
        actor.initialized = true;
      } else if (reducedMotion || forceImmediateReconcile) {
        actor.posVel.set(0, 0, 0);
        actor.emergeDelaySec = 0;
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        actor.initialized = true;
      } else if (slot.dragged) {
        actor.emergeDelaySec = 0;
      }
    }

    animateRims =
      boardAnimateRims ||
      pileAnimateRims ||
      stackAnimateRims ||
      openingAnimateRims ||
      decisionAnimateRims;
    return dirtyLayers;
  }

  function isSameCardSceneState(
    prev: LiveMatchSceneState | null,
    next: LiveMatchSceneState,
  ): boolean {
    if (!prev || prev.draggedCard || next.draggedCard) return false;
    return (
      prev.cards === next.cards &&
      prev.planarDie === next.planarDie &&
      prev.playmats === next.playmats &&
      prev.seatPets === next.seatPets &&
      prev.combat === next.combat &&
      prev.movementFrame === next.movementFrame &&
      sameOpeningHandState(prev.openingHand, next.openingHand) &&
      sameDecisionTrayState(prev.decisionTray, next.decisionTray) &&
      prev.stage.width === next.stage.width &&
      prev.stage.height === next.stage.height &&
      prev.tilted === next.tilted &&
      prev.roomReversed === next.roomReversed &&
      prev.focusedSeatId === next.focusedSeatId &&
      prev.openingFrame === next.openingFrame &&
      prev.cameraDrag === next.cameraDrag &&
      prev.clearTop === next.clearTop &&
      prev.clearBottom === next.clearBottom &&
      prev.handRightInset === next.handRightInset &&
      prev.handBottomInset === next.handBottomInset &&
      prev.quickCamera === next.quickCamera &&
      prev.cameraCue === next.cameraCue &&
      prev.cameraTuning === next.cameraTuning &&
      prev.reducedMotion === next.reducedMotion &&
      prev.fastMode === next.fastMode &&
      prev.seatCount === next.seatCount &&
      prev.graphicsQuality === next.graphicsQuality &&
      prev.cameraAngle === next.cameraAngle &&
      prev.freeLook === next.freeLook &&
      prev.lightingMode === next.lightingMode
    );
  }

  function isSameBaseSceneState(
    prev: LiveMatchSceneState | null,
    next: LiveMatchSceneState,
  ): boolean {
    return isSameCardSceneState(prev, next) && prev?.seatSeals === next.seatSeals;
  }

  function isHoverOnlyUpdate(
    prev: LiveMatchSceneState | null,
    next: LiveMatchSceneState,
  ): boolean {
    return (
      isSameBaseSceneState(prev, next) &&
      sameInspection(prev?.inspection, next.inspection) &&
      samePileState(prev?.pile, next.pile) &&
      sameCastingState(prev?.casting, next.casting) &&
      sameStackState(prev?.stack, next.stack)
    );
  }

  function isInspectionOrPileOnlyUpdate(
    prev: LiveMatchSceneState | null,
    next: LiveMatchSceneState,
  ): boolean {
    return (
      isSameBaseSceneState(prev, next) &&
      sameCastingState(prev?.casting, next.casting) &&
      (!sameInspection(prev?.inspection, next.inspection) ||
        !samePileState(prev?.pile, next.pile) ||
        !sameStackState(prev?.stack, next.stack))
    );
  }

  function applyHoverFastPath(
    prevHovered: string | null,
    nextHovered: string | null,
    state: LiveMatchSceneState,
  ): void {
    const prevHandIdx = prevHovered ? (lastHandIndexByKey.get(prevHovered) ?? null) : null;
    const nextHandIdx = nextHovered ? (lastHandIndexByKey.get(nextHovered) ?? null) : null;
    const affectedKeys = new Set<string>();
    if (prevHovered) affectedKeys.add(prevHovered);
    if (nextHovered) affectedKeys.add(nextHovered);
    for (const idx of [
      prevHandIdx !== null ? prevHandIdx - 1 : -1,
      prevHandIdx !== null ? prevHandIdx + 1 : -1,
      nextHandIdx !== null ? nextHandIdx - 1 : -1,
      nextHandIdx !== null ? nextHandIdx + 1 : -1,
    ]) {
      const neighborKey = idx >= 0 ? lastHandKeysByIndex[idx] : undefined;
      if (neighborKey) affectedKeys.add(neighborKey);
    }

    const nextPaying = computeHoverPayingSet(state);
    const rimAffectedKeys = new Set<string>(affectedKeys);
    for (const key of lastHoverPayingKeys) rimAffectedKeys.add(key);
    for (const key of nextPaying) rimAffectedKeys.add(key);
    // Include any land stacks whose folded copies changed payment preview status.
    if (lastHoverPayingKeys.size > 0 || nextPaying.size > 0) {
      for (const [key, card] of lastCardsByKey) {
        if (
          card.foldedKeys?.some(
            (folded) => lastHoverPayingKeys.has(folded) || nextPaying.has(folded),
          )
        ) {
          rimAffectedKeys.add(key);
        }
      }
    }
    lastHoverPayingKeys = nextPaying;
    const flame = usesFlame(activeQuality, reducedMotion);

    for (const key of affectedKeys) {
      const actor = actors.get(key);
      const card = lastCardsByKey.get(key);
      if (!actor || !card || actor.inspected) continue;
      const isHovered = nextHovered === key;
      if (actor.raised !== isHovered) {
        actor.raised = isHovered;
        actor.hoverAge = 0;
      }
      if (card.zone === "hand") {
        applyHandRestPose(
          actor,
          card,
          lastHandIndexByKey.get(key) ?? 0,
          lastHandCount,
          state,
          isHovered,
          nextHandIdx,
        );
      } else {
        applyBattlefieldPose(actor, card, state, isHovered);
        boardShadowCheckNeeded = true;
      }
      if (reducedMotion) {
        actor.posVel.set(0, 0, 0);
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
      }
    }

    for (const key of rimAffectedKeys) {
      const actor = actors.get(key);
      const card = lastCardsByKey.get(key);
      if (!actor || !card) continue;
      syncActorRim(actor, card, false, null, nextHovered === key, nextPaying, flame);
    }
  }

  function applyState(state: LiveMatchSceneState): void {
    const prevState = latestState;
    latestState = state;
    reducedMotion = state.reducedMotion;
    fastMode = Boolean(state.fastMode);
    activeCameraCue = state.cameraCue ?? "idle";
    const { width, height } = state.stage;
    if (width <= 0 || height <= 0) return;

    if (isHoverOnlyUpdate(prevState, state)) {
      const prevHovered = prevState?.hoveredKey ?? null;
      const nextHovered = state.hoveredKey;
      if (prevHovered === nextHovered) return;
      if (isCardDiagnosticsEnabled()) {
        diagHoverFastPathUpdates += 1;
      }
      applyHoverFastPath(prevHovered, nextHovered, state);
      forceProject = true;
      scheduleRender();
      return;
    }

    if (isInspectionOrPileOnlyUpdate(prevState, state)) {
      const prevInspect = activeInspection;
      const nextInspect = state.inspection ?? null;
      const isPileOwnedInspect = Boolean(
        nextInspect && state.pile?.inspectedKey === nextInspect.key,
      );
      const isStackOwnedInspect = Boolean(
        nextInspect &&
          state.stack?.items.some((item) => item.stackHandle === nextInspect.key),
      );
      const isOpeningOwnedInspect = Boolean(
        nextInspect &&
          state.openingHand?.cards.some((card) => card.key === nextInspect.key),
      );
      const isDecisionOwnedInspect = Boolean(
        nextInspect &&
          state.decisionTray?.zones.some((z) =>
            z.cards.some((c) => c.key === nextInspect.key && !c.faceDown),
          ),
      );
      activeInspection = nextInspect;
      if (!nextInspect || prevInspect?.key !== nextInspect.key) {
        inspectPointer.x = 0;
        inspectPointer.y = 0;
      }
      const flame = usesFlame(activeQuality, reducedMotion);
      let dirtyLayers = false;
      if (
        prevInspect &&
        (isPileOwnedInspect ||
          isStackOwnedInspect ||
          isOpeningOwnedInspect ||
          isDecisionOwnedInspect ||
          prevInspect.key !== nextInspect?.key)
      ) {
        const prevActor = actors.get(prevInspect.key);
        const prevCard = lastCardsByKey.get(prevInspect.key);
        if (prevActor && prevCard && prevActor.inspected) {
          if (exitActorInspection(prevActor, prevCard, state, flame)) {
            dirtyLayers = true;
          }
        }
      }
      if (
        nextInspect &&
        !isPileOwnedInspect &&
        !isStackOwnedInspect &&
        !isOpeningOwnedInspect &&
        !isDecisionOwnedInspect
      ) {
        const nextActor = actors.get(nextInspect.key);
        const nextCard = lastCardsByKey.get(nextInspect.key);
        if (nextActor && nextCard) {
          if (enterActorInspection(nextActor, nextCard, nextInspect, state)) {
            dirtyLayers = true;
          }
        }
      }
      const currentBoardKeys = new Set(lastCardsByKey.keys());
      if (
        syncPhysicalCastingAndStack(
          state.casting ?? null,
          state.stack ?? null,
          nextInspect,
          state,
          currentBoardKeys,
        )
      ) {
        dirtyLayers = true;
      }
      if (
        syncPhysicalOpeningHand(
          state.openingHand ?? null,
          nextInspect,
          state,
          currentBoardKeys,
          true,
        )
      ) {
        dirtyLayers = true;
      }
      if (syncPhysicalDecisionTray(state.decisionTray ?? null, nextInspect, state, true)) {
        dirtyLayers = true;
      }
      if (syncPhysicalPile(state.pile ?? null, nextInspect, state)) {
        dirtyLayers = true;
      }
      if (prevState && prevState.hoveredKey !== state.hoveredKey) {
        applyHoverFastPath(prevState.hoveredKey, state.hoveredKey, state);
      }
      if (dirtyLayers) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
      return;
    }

    if (
      isSameCardSceneState(prevState, state) &&
      prevState?.seatSeals !== state.seatSeals &&
      sameInspection(prevState?.inspection, state.inspection) &&
      samePileState(prevState?.pile, state.pile) &&
      sameCastingState(prevState?.casting, state.casting) &&
      sameStackState(prevState?.stack, state.stack)
    ) {
      if (seatSealsRig) {
        seatSealsRig.sync(matPoses, state.seatSeals ?? [], !state.tilted);
      }
      if (prevState && prevState.hoveredKey !== state.hoveredKey) {
        if (isCardDiagnosticsEnabled()) diagHoverFastPathUpdates += 1;
        applyHoverFastPath(prevState.hoveredKey, state.hoveredKey, state);
      }
      forceProject = true;
      scheduleRender();
      return;
    }

    if (isCardDiagnosticsEnabled()) {
      diagFullSceneRebuilds += 1;
    }
    const isInitialHydration = !hasHydratedInitialScene;
    const isFreshNonForwardFrame =
      state.movementFrame !== null &&
      state.movementFrame !== undefined &&
      state.movementFrame !== lastMovementFrame &&
      state.movementFrame.continuityMode !== "forward";
    if (isInitialHydration || isFreshNonForwardFrame) {
      lifecycleFx.setSuppressed(true);
    }
    boardShadowCheckNeeded = true;
    forceProject = true;

    const nextQuality = state.graphicsQuality ?? "high";
    const nextLighting = state.lightingMode ?? "baked";
    const nextAngle = state.cameraAngle ?? "classic";
    const nextSeatCount = state.seatCount ?? 2;
    const roomYaw = state.roomReversed ? Math.PI : 0;
    loadedRoom?.setReversed(Boolean(state.roomReversed));
    if (roomContainer.rotation.y !== roomYaw) {
      roomContainer.rotation.y = roomYaw;
      roomContainer.updateMatrixWorld(true);
      if (loadedRoom && activeLightingMode === "baked") {
        scene.environmentRotation.y = loadedRoom.envRotationY + roomYaw;
      }
    }
    const nextFreeLook = Boolean(state.freeLook);
    const nextFov = THREE.MathUtils.clamp(
      state.cameraTuning?.fovDeg ?? FOV_DEG,
      24,
      58,
    );

    const settingsChanged =
      nextQuality !== activeQuality ||
      nextLighting !== activeLightingMode ||
      nextSeatCount !== activeSeatCount;

    activeQuality = nextQuality;
    activeLightingMode = nextLighting;
    activeCameraAngle = nextAngle;
    activeSeatCount = nextSeatCount;

    if (settingsChanged) {
      activeProfile = resolveGraphicsProfile(
        activeQuality,
        window.devicePixelRatio || 1,
      );
      syncEnvironmentAndLighting();
    }
    vfx.configure({
      enabled: activeProfile.vfxEnabled,
      reducedMotion,
      fastMode,
    });
    lifecycleFx.configure({
      vfxEnabled: activeProfile.vfxEnabled,
      reducedMotion,
      fastMode,
    });
    departures.configure({ fastMode });
    if (reducedMotion) {
      cancelDepartures();
      pendingImpacts.length = 0;
      pendingImpulses.length = 0;
      thumps.length = 0;
      shakeDuration = 0;
      shakeStrength = 0;
    }
    tabletopProps.configure({ reducedMotion, fastMode });
    const die = state.planarDie;
    if (die) {
      if (!planar) {
        planar = tablePlanarDie(scheduleRender);
        boardGroup.add(planar.pivot);
      }
      const { x, z } = stageToTableWorld(die.x, die.y, 0, state.stage);
      planar.sync(x, z, d6HalfSize, die.key, die.outcome, die.index, fastMode, reducedMotion);
    } else if (planar) {
      planar.dispose();
      planar = undefined;
    }

    if (nextFreeLook !== freeLookEnabled) {
      freeLookEnabled = nextFreeLook;
      orbitControls.enabled = freeLookEnabled;
      handGroup.visible = !freeLookEnabled && !openingRoll;
      if (freeLookEnabled) {
        orbitControls.target.set(0, 0, 0);
        orbitControls.update();
      }
    }

    const resized =
      width !== currentStage.width || height !== currentStage.height;
    const fovChanged = nextFov !== activeFovDeg;
    if (resized || fovChanged) {
      currentStage = { width, height };
      activeFovDeg = nextFov;
      if (resized) {
        const size = renderer.getSize(new THREE.Vector2());
        if (size.x !== width || size.y !== height) renderer.setSize(width, height, false);
      }
      camera.fov = activeFovDeg;
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
    }
    // Sync physical 3D playmats resting cleanly on the walnut tabletop for every visible seat.
    const activePlaymats = new Set<string>();
    const playmatChairTargets: Array<{ worldX: number; worldZ: number }> = [];
    const seatPlaymatWorldPoses: SeatPlaymatWorldPose[] = [];
    const safeW = Math.max(1, state.stage.width);
    const safeH = Math.max(1, state.stage.height);
    const worldW = WORLD_TABLE_HEIGHT * (safeW / safeH);
    let viewerMatBounds: { cx: number; cz: number; halfW: number; halfH: number } | null =
      null;
    for (const matSpec of state.playmats ?? []) {
      // Seat layout, companions and labels are independent of owning a playmat.
      const cx = (matSpec.x / safeW - 0.5) * worldW;
      const cz = (matSpec.y / safeH - 0.5) * WORLD_TABLE_HEIGHT;
      const mw = (matSpec.width / safeW) * worldW;
      const mh = (matSpec.height / safeH) * WORLD_TABLE_HEIGHT;
      playmatChairTargets.push({ worldX: cx, worldZ: cz });
      seatPlaymatWorldPoses.push({
        seatId: matSpec.seatId,
        cx,
        cz,
        mw,
        mh,
        isViewer: matSpec.isViewer,
      });
      if (matSpec.isViewer) {
        viewerMatBounds = { cx, cz, halfW: mw / 2, halfH: mh / 2 };
      }
      const resolvedSpec = matSpec.playmatId === undefined && matSpec.isViewer
        ? equippedPlaymat
        : resolvePlaymat(matSpec.playmatId);
      if (!resolvedSpec) continue;
      activePlaymats.add(matSpec.seatId);
      const effectivePlaymatEffect =
        matSpec.playmatEffect ??
        (matSpec.isViewer ? activePlaymatEffect : undefined);
      let entry = seatPlaymats.get(matSpec.seatId);
      if (
        !entry ||
        entry.seatIndex !== matSpec.seatIndex ||
        entry.playmatId !== matSpec.playmatId ||
        entry.isViewer !== matSpec.isViewer ||
        entry.playmatEffectId !== effectivePlaymatEffect?.id ||
        entry.playmatEffectSeed !== effectivePlaymatEffect?.seed ||
        (matSpec.isViewer && entry.cosmeticVersion !== playmatCosmeticVersion)
      ) {
        if (entry) removeSeatPlaymat(matSpec.seatId);
        const group = new THREE.Group();
        group.visible = false;
        reportedPlaymatsReady = false;
        let settled = false;
        pendingPlaymatLoads += 1;
        const finishPlaymatLoad = (shouldRender: boolean): void => {
          if (settled) return;
          settled = true;
          pendingPlaymatLoads = Math.max(0, pendingPlaymatLoads - 1);
          if (shouldRender && !lifetime.disposed) {
            materialsChanged = true;
            scheduleRender();
          }
          // Wait for sibling seats to register even when the compositor is synchronous.
          if (pendingPlaymatLoads === 0) queueMicrotask(reportPlaymatsReady);
        };
        const {
          texture: rawTex,
          finish,
          maps: bakedMaps,
          metallicTexture: rawMetallicTex,
          cancel: cancelArt,
        } = createPlaymatThreeTexture(resolvedSpec, {
          acquireDataMap,
          assetBaseUrl: activePlaymatAssetBaseUrl ?? "/",
          effect:
            effectivePlaymatEffect && effectivePlaymatEffect.id !== "clean"
              ? effectivePlaymatEffect
              : undefined,
          onReady: () => {
            // The compositor can finish inline, before the textures are
            // assigned. Upload the print while the result is still held.
            queueMicrotask(() => {
              if (settled || lifetime.disposed) return;
              if (openingRoll) {
                renderer.initTexture(rawTex);
                if (rawMetallicTex) renderer.initTexture(rawMetallicTex);
              }
              group.visible = true;
              finishPlaymatLoad(true);
            });
          },
          onError: (error) => {
            console.error(error);
            finishPlaymatLoad(false);
          },
        });
        let pbrCancelled = false;
        const cancel = (): void => {
          pbrCancelled = true;
          cancelArt();
          releaseFinish?.();
          finishPlaymatLoad(false);
        };
        const tex = ownTex(rawTex);
        tex.anisotropy = Math.min(8, maxAnisotropy);
        const metallicTex = rawMetallicTex ? ownTex(rawMetallicTex) : undefined;
        if (metallicTex) {
          metallicTex.anisotropy = Math.min(8, maxAnisotropy);
        }
        const pbrProfile: PlaymatPbrProfile =
          resolvePlaymatPbrProfile(resolvedSpec);
        const assetBase = (activePlaymatAssetBaseUrl ?? "/").endsWith("/")
          ? (activePlaymatAssetBaseUrl ?? "/")
          : `${activePlaymatAssetBaseUrl}/`;

        const mat = ownMat(
          new THREE.MeshPhysicalMaterial({
            map: tex,
            ...(bakedMaps ? bakedPlaymatMaterial(resolvedSpec, pbrProfile, bakedMaps) : {
              normalScale: new THREE.Vector2(pbrProfile.normalScale, pbrProfile.normalScale),
              roughness: 1,
              metalness: metallicTex ? 1 : 0,
              metalnessMap: metallicTex ?? null,
              aoMapIntensity: pbrProfile.aoMapIntensity,
              clearcoat: pbrProfile.clearcoat,
              clearcoatRoughness: pbrProfile.clearcoatRoughness,
              sheen: pbrProfile.sheen,
              sheenRoughness: 0.45,
              sheenColor: new THREE.Color(pbrProfile.sheenColor),
            }),
          }),
        );
        if (pbrProfile.hasFoilGlint) {
          patchPlaymatFoilGlintShader(
            mat,
            pbrProfile.foilGlintTint,
            playmatGlintTime,
            resolvedSpec.slug,
          );
        }
        if (!bakedMaps) {
          void resolvePlaymatPbrMaps(
            pbrProfile.surface,
            pbrProfile.edge,
            assetBase,
          ).then((maps) => {
            if (!maps || pbrCancelled || lifetime.disposed) return;
            mat.normalMap = maps.normalMap;
            mat.roughnessMap = maps.roughnessMap;
            mat.aoMap = maps.aoMap;
            mat.needsUpdate = true;
            materialsChanged = true;
            scheduleRender();
          });
        }
        const { face, backing } = seatShape(resolvedSpec.edge.kind);
        const baseMesh = new THREE.Mesh(backing, seatMatBaseMat);
        baseMesh.rotation.x = -Math.PI / 2;
        baseMesh.castShadow = true;
        baseMesh.receiveShadow = true;
        const topMesh = new THREE.Mesh(face, mat);
        topMesh.rotation.x = -Math.PI / 2;
        topMesh.castShadow = false;
        topMesh.receiveShadow = true;
        group.add(baseMesh, topMesh);
        const releaseFinish = attachPlaymatFinish(finish, group, baseMesh, topMesh);
        atmosphere.attachGroup(group);
        seatPlaymatGroup.add(group);
        entry = {
          group,
          mat,
          tex,
          ...(metallicTex ? { metallicTex } : {}),
          cancel,
          seatIndex: matSpec.seatIndex,
          isViewer: matSpec.isViewer,
          playmatId: matSpec.playmatId,
          playmatEffectId: effectivePlaymatEffect?.id,
          playmatEffectSeed: effectivePlaymatEffect?.seed,
          finish,
          cosmeticVersion: playmatCosmeticVersion,
        };
        seatPlaymats.set(matSpec.seatId, entry);
      }
      if (entry.finish?.id === "lgs_grime") {
        const library = state.cards.find(
          (card) => card.kind === "library" && card.key === matSpec.seatId + ":library",
        );
        positionPlaymatLibrary(entry.finish, matSpec, library);
      }
      entry.group.position.set(cx, 0.002, cz);
      entry.group.scale.set(
        Math.max(0.5, mw) / PLAYMAT_UNIT_W,
        1,
        Math.max(0.5, mh) / PLAYMAT_UNIT_H,
      );
    }
    matPoses = seatPlaymatWorldPoses;
    syncAtmosphere();
    syncDice();
    syncCamera(state, resized || fovChanged);
    companions.sync(seatPlaymatWorldPoses, state.seatPets);
    if (seatSealsRig) {
      seatSealsRig.sync(
        seatPlaymatWorldPoses,
        state.seatSeals ?? [],
        !state.tilted,
      );
    }
    if (loadedRoom && playmatChairTargets.length > 0) {
      const chairKey =
        (state.roomReversed ? "R:" : "N:") +
        playmatChairTargets
          .map((t) => `${Math.round(t.worldX * 100)},${Math.round(t.worldZ * 100)}`)
          .join("|");
      if (chairKey !== lastChairTargetKey) {
        lastChairTargetKey = chairKey;
        loadedRoom.alignChairsToPlaymats(playmatChairTargets);
      }
    }
    if (viewerMatBounds) {
      tabletopProps.alignToViewerPlaymat(
        viewerMatBounds.cx,
        viewerMatBounds.cz,
        viewerMatBounds.halfW,
        viewerMatBounds.halfH,
        true,
      );
    } else {
      tabletopProps.alignToViewerPlaymat(0, 0, 10, 6, false);
    }
    for (const seatId of seatPlaymats.keys()) {
      if (!activePlaymats.has(seatId)) removeSeatPlaymat(seatId);
    }
    // The opening roll reserves the room before the gameplay layout arrives.
    if (state.playmats?.length || state.cards.length) reportPlaymatsReady();

    const activeKeys = new Set<string>();
    rearFaces.length = 0;
    const pileRows: PileRow[] = [];
    const flame = usesFlame(activeQuality, reducedMotion);
    boardAnimateRims = false;
    animateRims = false;
    let layersDirty = processAuthoritativeMovementFrame(state.movementFrame, state);

    // 1. Authoritative VisualCardId handle-rotation continuity across stationary
    //    tabletop/hand cards (works even for duplicate identical printings and
    //    handle swaps A <-> B).
    if (!forceImmediateReconcile) {
      const actorsByVisual = new Map<string, string>();
      for (const [oldKey, actor] of actors) {
        if (actor.visualId) actorsByVisual.set(actor.visualId, oldKey);
      }
      const stagedVisualRebinds: Array<{ oldKey: string; newKey: string; actor: CardActor }> = [];
      const reboundOldKeys = new Set<string>();
      for (const card of state.cards) {
        if (!card.visualId) continue;
        const existingAtKey = actors.get(card.key);
        if (existingAtKey?.visualId === card.visualId) continue;
        const oldKey = actorsByVisual.get(card.visualId);
        if (!oldKey || oldKey === card.key || reboundOldKeys.has(oldKey)) continue;
        const retained = actors.get(oldKey);
        if (!retained) continue;
        reboundOldKeys.add(oldKey);
        stagedVisualRebinds.push({ oldKey, newKey: card.key, actor: retained });
      }
      for (const { oldKey } of stagedVisualRebinds) actors.delete(oldKey);
      for (const { newKey, actor } of stagedVisualRebinds) {
        const displaced = actors.get(newKey);
        if (displaced && displaced !== actor) {
          actors.delete(newKey);
          if (
            displaced.zone === "battlefield" &&
            displaced.initialized &&
            displaced.group.visible &&
            !reducedMotion
          ) {
            const stale = leaving.get(newKey);
            if (stale) disposeActor(stale.actor);
            leaving.set(newKey, { actor: displaced, card: lastCardsByKey.get(newKey) });
          } else {
            disposeActor(displaced);
          }
          layersDirty = true;
        }
        actor.key = newKey;
        actors.set(newKey, actor);
      }
    }

    // 1b. Reclaim Opening Hand actors directly into the ordinary Camera-space
    //     hand (`actors`) on Keep so the exact same 3D actorInstanceId and
    //     materialInstanceId glide smoothly from Opening Hand into Hand!
    if (
      !forceImmediateReconcile &&
      openingActors.size > 0 &&
      (!state.openingHand || state.openingHand.cards.length === 0)
    ) {
      for (const card of state.cards) {
        if (card.zone !== "hand" || actors.has(card.key)) continue;
        const { id: targetSurfaceId } = surfaceFor(card.deck);
        let reclaimedKey: string | null = null;
        if (card.visualId) {
          for (const [oKey, oActor] of openingActors) {
            if (oActor.surfaceId === targetSurfaceId && oActor.visualId === card.visualId) {
              reclaimedKey = oKey;
              break;
            }
          }
        }
        if (!reclaimedKey && openingActors.has(card.key)) {
          const candidate = openingActors.get(card.key)!;
          if (
            candidate.surfaceId === targetSurfaceId &&
            (!candidate.visualId || !card.visualId || candidate.visualId === card.visualId)
          ) {
            reclaimedKey = card.key;
          }
        }
        if (reclaimedKey) {
          const reclaimed = openingActors.get(reclaimedKey)!;
          openingActors.delete(reclaimedKey);
          openingCardsByKey.delete(reclaimedKey);
          reclaimed.key = card.key;
          if (card.visualId) reclaimed.visualId = card.visualId;
          reclaimed.inspected = false;
          reclaimed.inspectReturning = false;
          reclaimed.flipTarget = false;
          reclaimed.flipProgress = 0;
          reclaimed.emergeDelaySec = 0;
          reclaimed.motionMode = "zoneTravel";
          actors.set(card.key, reclaimed);
          layersDirty = true;
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: card.visualId ?? card.key,
            actorInstanceId: reclaimed.actorInstanceId,
            reason: "opening-keep",
            fromSpace: "foreground",
            toSpace: "camera",
            progress: 0,
            category: "zone",
          });
        }
      }
    }

    // 1c. Reclaim returning/resolved physical Decision actors (e.g. searched cards
    //     entering hand/battlefield or cancelled modal `ModeChoice` returning to hand)
    //     back into `actors` preserving actorInstanceId & pose continuity!
    if (!forceImmediateReconcile && decisionActors.size > 0) {
      const nextDecisionKeys = new Set(
        (state.decisionTray?.zones ?? []).flatMap((z) => z.cards.map((c) => c.key)),
      );
      for (const card of state.cards) {
        if (card.zone === "pile" || card.kind === "exile" || actors.has(card.key)) continue;
        const { id: targetSurfaceId } = surfaceFor(card.deck);
        let reclaimedKey: string | null = null;
        if (card.visualId) {
          for (const [dKey, dActor] of decisionActors) {
            if (
              !nextDecisionKeys.has(dKey) &&
              dActor.surfaceId === targetSurfaceId &&
              dActor.visualId === card.visualId
            ) {
              reclaimedKey = dKey;
              break;
            }
          }
        }
        const subjectKey = `subject:${card.key}`;
        if (!reclaimedKey && decisionActors.has(subjectKey) && !nextDecisionKeys.has(subjectKey)) {
          const candidate = decisionActors.get(subjectKey)!;
          if (
            candidate.surfaceId === targetSurfaceId &&
            (!candidate.visualId || !card.visualId || candidate.visualId === card.visualId)
          ) {
            reclaimedKey = subjectKey;
          }
        }
        if (reclaimedKey) {
          const reclaimed = decisionActors.get(reclaimedKey)!;
          decisionActors.delete(reclaimedKey);
          decisionCardsByKey.delete(reclaimedKey);
          const targetSpace: CardCoordinateSpace = card.zone === "hand" ? "camera" : "world";
          if (reclaimed.currentSpace !== targetSpace) {
            spaceRig.updateMatrices();
            const transferred = reparentCardPreservingWorldPose(
              reclaimed.group,
              reclaimed.currentSpace,
              targetSpace,
              spaceRig,
              {
                linear: reclaimed.posVel.clone(),
                angular: new THREE.Vector3(),
                scale: new THREE.Vector3(),
              },
            );
            reclaimed.currentSpace = targetSpace;
            reclaimed.homeSpace = targetSpace;
            reclaimed.currentScale = transferred.pose.scale.x;
            reclaimed.posVel.copy(transferred.velocity.linear);
            syncActorShadows(reclaimed);
          }
          reclaimed.key = card.key;
          reclaimed.decisionOriginKey = undefined;
          if (card.visualId) reclaimed.visualId = card.visualId;
          reclaimed.inspected = false;
          reclaimed.inspectReturning = false;
          reclaimed.flipTarget = false;
          reclaimed.flipProgress = 0;
          reclaimed.emergeDelaySec = 0;
          reclaimed.motionMode = "zoneTravel";
          actors.set(card.key, reclaimed);
          layersDirty = true;
        }
      }
    }

    // 2. Reclaim returning Casting actor (or pending handoff) back into tabletop/hand (`actors`) on
    //    cancel or server rejection so the exact same 3D actor glides smoothly home!
    if (!forceImmediateReconcile && castingActor) {
      const stillCastingSame =
        state.casting !== null &&
        state.casting !== undefined &&
        ((Boolean(state.casting.visualId) &&
          (state.casting.visualId === castingVisualId ||
            state.casting.visualId === castingActor.visualId)) ||
          state.casting.key === castingActor.key ||
          (Boolean(state.casting.submittedFromKey) &&
            (state.casting.submittedFromKey === castingActor.key ||
              state.casting.submittedFromKey === castingSubmittedFromKey)));
      if (!stillCastingSame) {
        const returningCard = state.cards.find(
          (card) =>
            card.kind !== "exile" &&
            !actors.has(card.key) &&
            surfaceFor(card.deck).id === castingActor!.surfaceId &&
            ((Boolean(card.visualId) &&
              (card.visualId === castingVisualId ||
                card.visualId === castingActor!.visualId)) ||
              ((!card.visualId || !castingActor!.visualId || card.visualId === castingActor!.visualId) &&
                (card.key === castingActor!.key ||
                  (Boolean(castingSubmittedFromKey) &&
                    card.key === castingSubmittedFromKey)))),
        );
        if (returningCard) {
          castingActor.key = returningCard.key;
          if (returningCard.visualId) castingActor.visualId = returningCard.visualId;
          castingActor.motionMode = "normal";
          actors.set(returningCard.key, castingActor);
          clearCastingState();
        }
      }
    }
    if (!forceImmediateReconcile && pendingCastingHandoff) {
      const held = pendingCastingHandoff;
      const returningCard = state.cards.find(
        (card) =>
          card.kind !== "exile" &&
          !actors.has(card.key) &&
          surfaceFor(card.deck).id === held.actor.surfaceId &&
          ((Boolean(card.visualId) &&
            (card.visualId === held.visualId ||
              card.visualId === held.actor.visualId)) ||
            ((!card.visualId || !held.actor.visualId || card.visualId === held.actor.visualId) &&
              (card.key === held.key ||
                (Boolean(held.submittedFromKey) && card.key === held.submittedFromKey)))),
      );
      if (returningCard) {
        held.actor.key = returningCard.key;
        if (returningCard.visualId) held.actor.visualId = returningCard.visualId;
        held.actor.motionMode = "normal";
        actors.set(returningCard.key, held.actor);
        pendingCastingHandoff = null;
        layersDirty = true;
      }
    }
    if (!forceImmediateReconcile && pendingHandHandoffs.size > 0) {
      for (const card of state.cards) {
        if (card.kind === "exile" || actors.has(card.key)) continue;
        const { id: targetSurfaceId } = surfaceFor(card.deck);
        let reclaimedKey: string | null = null;
        if (card.visualId) {
          for (const [hKey, entry] of pendingHandHandoffs) {
            if (
              entry.actor.surfaceId === targetSurfaceId &&
              (entry.visualId === card.visualId || entry.actor.visualId === card.visualId)
            ) {
              reclaimedKey = hKey;
              break;
            }
          }
        }
        if (!reclaimedKey && pendingHandHandoffs.has(card.key)) {
          const entry = pendingHandHandoffs.get(card.key)!;
          if (
            entry.actor.surfaceId === targetSurfaceId &&
            (!card.visualId || !entry.visualId || entry.visualId === card.visualId)
          ) {
            reclaimedKey = card.key;
          }
        }
        if (reclaimedKey) {
          const held = pendingHandHandoffs.get(reclaimedKey)!;
          pendingHandHandoffs.delete(reclaimedKey);
          held.actor.key = card.key;
          if (card.visualId) held.actor.visualId = card.visualId;
          held.actor.motionMode = "normal";
          actors.set(card.key, held.actor);
          layersDirty = true;
        }
      }
    }

    // 3. Zero-latency Phase 6 prep: reclaim resolving Stack actors directly into
    //    tabletop/hand (`actors`) when their authoritative VisualCardId (or handle)
    //    leaves the stack and arrives on the battlefield/hand.
    if (!forceImmediateReconcile && stackActors.size > 0) {
      const nextStackHandles = new Set(
        (state.stack?.items ?? []).map((item) => item.stackHandle),
      );
      const nextStackVisualIds = new Set(
        (state.stack?.items ?? []).flatMap((item) =>
          item.visualId ? [item.visualId] : [],
        ),
      );
      for (const card of state.cards) {
        if (card.zone === "pile" || card.kind === "exile" || actors.has(card.key)) continue;
        const { id: targetSurfaceId } = surfaceFor(card.deck);
        let reclaimedHandle: string | null = null;
        for (const [sHandle, sActor] of stackActors) {
          if (sActor.surfaceId !== targetSurfaceId) continue;
          const stillOnStack =
            nextStackHandles.has(sHandle) ||
            (Boolean(sActor.visualId) && nextStackVisualIds.has(sActor.visualId!));
          if (stillOnStack) continue;
          const matchesVisual =
            Boolean(card.visualId) && sActor.visualId === card.visualId;
          const matchesHandle =
            Boolean(sActor.stackSourceHandle && sActor.stackSourceHandle === card.key) &&
            (!card.visualId || !sActor.visualId || card.visualId === sActor.visualId);
          if (matchesVisual || matchesHandle) {
            reclaimedHandle = sHandle;
            break;
          }
        }
        if (reclaimedHandle) {
          const reclaimed = stackActors.get(reclaimedHandle)!;
          stackActors.delete(reclaimedHandle);
          stackItemsByHandle.delete(reclaimedHandle);
          reclaimed.key = card.key;
          if (card.visualId) reclaimed.visualId = card.visualId;
          reclaimed.inspected = false;
          reclaimed.inspectReturning = false;
          reclaimed.flipTarget = false;
          reclaimed.flipProgress = 0;
          if (!reclaimed.travelLifecycle) {
            reclaimed.motionMode = "normal";
          }
          actors.set(card.key, reclaimed);
        }
      }
    }

    // Emit unified combat posture lifecycle events on attacker/blocker selection changes.
    const nextDeclaredAttackers = new Set<string>();
    const nextDeclaredBlockers = new Map<string, string>();
    const combatBlockerTargetsByKey = new Map<string, string[]>();
    const combatAttackerTargetByKey = new Map<string, { seat?: string; card?: string }>();
    const combatAttackerSet = new Set<string>();
    if (state.combat) {
      for (const entry of state.combat.attackers) {
        combatAttackerSet.add(entry.attacker);
        nextDeclaredAttackers.add(entry.attacker);
        if (entry.targetObjectHandle || entry.targetSeatId) {
          combatAttackerTargetByKey.set(entry.attacker, {
            ...(entry.targetSeatId ? { seat: entry.targetSeatId } : {}),
            ...(entry.targetObjectHandle ? { card: entry.targetObjectHandle } : {}),
          });
        }
      }
      for (const entry of state.combat.blockers) {
        const list = combatBlockerTargetsByKey.get(entry.blocker) ?? [];
        list.push(entry.attacker);
        combatBlockerTargetsByKey.set(entry.blocker, list);
        nextDeclaredBlockers.set(entry.blocker, list.join(","));
      }
    }
    const newlyDeclaredAttackerKeys = new Set<string>();
    if (!forceImmediateReconcile) {
      for (const attacker of nextDeclaredAttackers) {
        if (!prevDeclaredAttackers.has(attacker)) {
          newlyDeclaredAttackerKeys.add(attacker);
          const a = actors.get(attacker);
          if (a) {
            lifecycleBus.emitQuick({
              phase: "pickup",
              visualId: a.visualId ?? attacker,
              actorInstanceId: a.actorInstanceId,
              reason: "declare-attacker",
              fromSpace: "world",
              toSpace: "world",
              progress: 0,
              category: "combat",
            });
          }
        }
      }
      for (const prevAtt of prevDeclaredAttackers) {
        if (!nextDeclaredAttackers.has(prevAtt)) {
          const a = actors.get(prevAtt);
          if (a) {
            lifecycleBus.emitQuick({
              phase: "settle",
              visualId: a.visualId ?? prevAtt,
              actorInstanceId: a.actorInstanceId,
              reason: "combat-return",
              fromSpace: "world",
              toSpace: "world",
              progress: 1,
              category: "combat",
            });
          }
        }
      }
      for (const [blocker, targetAtt] of nextDeclaredBlockers) {
        if (prevDeclaredBlockers.get(blocker) !== targetAtt) {
          const b = actors.get(blocker);
          if (b) {
            lifecycleBus.emitQuick({
              phase: "pickup",
              visualId: b.visualId ?? blocker,
              actorInstanceId: b.actorInstanceId,
              reason: "declare-blocker",
              fromSpace: "world",
              toSpace: "world",
              progress: 0,
              category: "combat",
            });
          }
        }
      }
    }
    prevDeclaredAttackers = nextDeclaredAttackers;
    prevDeclaredBlockers = nextDeclaredBlockers;
    const cardsByKeyForCombat = new Map<string, LiveSceneCard>();
    for (const card of state.cards) cardsByKeyForCombat.set(card.key, card);
    const frameTapEvents: Array<{
      actor: CardActor;
      card: LiveSceneCard;
      reason: "tap" | "untap";
    }> = [];
    const viewerSeatIdForFx = state.playmats?.find((m) => m.isViewer)?.seatId;
    lastHandIndexByKey.clear();
    lastHandKeysByIndex = [];
    const previousCards = new Map(lastCardsByKey);
    lastCardsByKey.clear();
    let handCount = 0;
    for (const card of state.cards) {
      lastCardsByKey.set(card.key, card);
      if (card.zone === "hand") {
        lastHandIndexByKey.set(card.key, handCount);
        lastHandKeysByIndex.push(card.key);
        handCount += 1;
      }
    }
    lastHandCount = handCount;
    const dragged = state.draggedCard ?? null;
    handDragGrip = dragged
      ? syncDragGripState(handDragGrip, dragged.key, dragged.x, dragged.y)
      : null;
    const nextInspect = state.inspection ?? null;
    const isPileOwnedInspect = Boolean(
      nextInspect && state.pile?.inspectedKey === nextInspect.key,
    );
    const isStackOwnedInspect = Boolean(
      nextInspect &&
        state.stack?.items.some((item) => item.stackHandle === nextInspect.key),
    );
    const isOpeningOwnedInspect = Boolean(
      nextInspect &&
        state.openingHand?.cards.some((card) => card.key === nextInspect.key),
    );
    const isDecisionOwnedInspect = Boolean(
      nextInspect &&
        state.decisionTray?.zones.some((z) =>
          z.cards.some((c) => c.key === nextInspect.key && !c.faceDown),
        ),
    );
    const prevInspect = activeInspection;
    activeInspection = nextInspect;
    if (!nextInspect || prevInspect?.key !== nextInspect.key) {
      inspectPointer.x = 0;
      inspectPointer.y = 0;
    }
    lastHoverPayingKeys = computeHoverPayingSet(state);
    const hoveredHandIdx =
      !dragged && state.hoveredKey
        ? (lastHandIndexByKey.get(state.hoveredKey) ?? null)
        : null;
    // Track placed battlefield card bounds so overlapping cards shingle cleanly above each other.
    const placedTableRects: Array<{
      minX: number;
      maxX: number;
      minZ: number;
      maxZ: number;
      topY: number;
    }> = [];

    for (const card of state.cards) {
      if (card.kind === "exile") {
        if (!card.count) continue;
        activeKeys.add(card.key);
        let marker = exileMarkers.get(card.key);
        if (!marker) {
          marker = createExileMarker(markerGeometry);
          boardGroup.add(marker);
          exileMarkers.set(card.key, marker);
        }
        const pose = stageToTableWorld(card.x, card.y, card.width, state.stage);
        marker.position.set(pose.x, BOARD_Y - 0.024, pose.z);
        marker.quaternion.copy(cardTargetQuaternion("pile", false, card.rotateDeg));
        const { bare } = surfaceFor(card.deck).surface;
        const width = (bare ? CARD_WIDTH : SLEEVE_WIDTH) * pose.scale;
        const height = (bare ? CARD_HEIGHT : SLEEVE_HEIGHT) * pose.scale;
        const landscape = Math.abs(card.rotateDeg % 180) === 90;
        marker.scale.set(width / (2 * LIP_X), height / (2 * LIP_Y), 1);
        const face = {
          position: marker.position,
          rowZ: pose.z,
          faceY: marker.position.y,
          halfDepth: (landscape ? width : height) / 2,
        };
        const pileGroup = card.pileSeatId
          ?? (card.key === "plane:departed"
            ? "planar"
            : card.key === "scheme:departed"
              ? "scheme"
              : undefined);
        if (pileGroup) {
          pileRows.push({ seatId: pileGroup, kind: "exile", face });
        }
        rearFaces.push(face);
        continue;
      }
      activeKeys.add(card.key);
      const { id, surface } = surfaceFor(card.deck);
      let actor = actors.get(card.key);
      const actorVisualMismatch = Boolean(
        actor?.visualId && card.visualId && actor.visualId !== card.visualId,
      );
      if (!actor || actor.surfaceId !== id || actorVisualMismatch) {
        if (actor) {
          actors.delete(card.key);
          disposeActor(actor);
        }
        actor = createActor(card, id, surface);
        actors.set(card.key, actor);
        layersDirty = true;
      }

      const desiredHomeSpace: CardCoordinateSpace = card.zone === "hand" ? "camera" : "world";
      const desiredParent = card.zone === "hand" ? handGroup : boardGroup;
      const isPhysicallyInspected =
        !isPileOwnedInspect &&
        !isStackOwnedInspect &&
        !isOpeningOwnedInspect &&
        !isDecisionOwnedInspect &&
        nextInspect?.key === card.key;
      actor.homeSpace = desiredHomeSpace;
      actor.zone = card.zone;
      if (card.visualId) actor.visualId = card.visualId;
      actor.thickness = card.thickness ?? 1;
      applyCardScale(actor);
      if (!isPhysicallyInspected) {
        if (actor.inspected) {
          if (exitActorInspection(actor, card, state, flame)) layersDirty = true;
        } else if (actor.group.parent !== desiredParent) {
          if (actor.initialized && actor.currentSpace !== desiredHomeSpace) {
            spaceRig.updateMatrices();
            const transferred = reparentCardPreservingWorldPose(
              actor.group,
              actor.currentSpace,
              desiredHomeSpace,
              spaceRig,
              {
                linear: actor.posVel.clone(),
                angular: new THREE.Vector3(),
                scale: new THREE.Vector3(),
              },
            );
            actor.currentScale = transferred.pose.scale.x;
            actor.posVel.copy(transferred.velocity.linear);
          } else {
            desiredParent.add(actor.group);
            actor.initialized = false;
          }
          actor.currentSpace = desiredHomeSpace;
          syncActorShadows(actor);
          layersDirty = true;
        }
      }

      const empty = card.zone === "pile" && card.count === 0;
      // Physically inspected tabletop actors ALWAYS remain visible and active!
      // A board pile currently expanded into a physical 3D fan hides its board
      // top face until the fanned cards converge back onto the table.
      const hiddenByExpandedPile = card.key === hiddenOriginPileKey;
      const visible = !empty && !hiddenByExpandedPile && (!card.inspecting || isPhysicallyInspected);
      if (card.zone !== "battlefield" || !visible || reducedMotion) {
        abandonCombatMotion(actor);
      }
      if (actor.group.visible !== visible) {
        actor.group.visible = visible;
        layersDirty = true;
      }
      const faceDown =
        card.kind === "back" || card.kind === "library" || Boolean(card.faceDown);
      actor.faceDown = faceDown;
      if (syncActorInspectFaces(actor, card)) layersDirty = true;
      if (actor.frontFilmLayer && actor.frontFilmLayer.visible !== !faceDown) {
        actor.frontFilmLayer.visible = !faceDown;
        layersDirty = true;
      }

      const nextOverlayUrl = faceDown && !empty && card.faceDownOverlayUrl
        ? card.faceDownOverlayUrl
        : "";
      if (actor.faceDownOverlayUrl !== nextOverlayUrl) {
        actor.faceDownOverlayUrl = nextOverlayUrl;
        if (!nextOverlayUrl) {
          if (actor.faceDownOverlayMesh) {
            actor.faceDownOverlayMesh.visible = false;
          }
        } else {
          if (!actor.faceDownOverlayMesh || !actor.faceDownOverlayMaterial) {
            const overlayMat = ownMat(
              new THREE.MeshStandardMaterial({
                color: 0xffffff,
                transparent: true,
                opacity: 0.64,
                depthWrite: false,
                roughness: 0.62,
                metalness: 0,
                envMapIntensity: 0.16,
                polygonOffset: true,
                polygonOffsetFactor: -3,
                polygonOffsetUnits: -3,
              }),
            );
            const overlayMesh = new THREE.Mesh(faceDownOverlayGeo, overlayMat);
            overlayMesh.renderOrder = actor.currentSpace === "foreground" ? 15 : 3;
            overlayMesh.visible = false;
            actor.group.add(overlayMesh);
            actor.faceDownOverlayMaterial = overlayMat;
            actor.faceDownOverlayMesh = overlayMesh;
          }
          const bindOverlay = (texture: THREE.Texture | null): void => {
            if (
              !texture ||
              lifetime.disposed ||
              actors.get(actor.key) !== actor ||
              actor.faceDownOverlayUrl !== nextOverlayUrl ||
              !actor.faceDownOverlayMaterial ||
              !actor.faceDownOverlayMesh
            ) {
              return;
            }
            actor.faceDownOverlayMaterial.map = texture;
            actor.faceDownOverlayMaterial.needsUpdate = true;
            actor.faceDownOverlayMesh.visible = actor.faceDown && actor.group.visible;
            materialsChanged = true;
            scheduleRender();
          };
          const cachedOverlay = urlTextures.get(nextOverlayUrl);
          if (cachedOverlay) {
            urlTextures.delete(nextOverlayUrl);
            urlTextures.set(nextOverlayUrl, cachedOverlay);
            bindOverlay(cachedOverlay);
          } else {
            if (actor.faceDownOverlayMaterial.map !== null) {
              actor.faceDownOverlayMaterial.map = null;
              actor.faceDownOverlayMaterial.needsUpdate = true;
            }
            actor.faceDownOverlayMesh.visible = false;
            void loadFaceTexture(nextOverlayUrl).then(bindOverlay);
          }
        }
      } else if (actor.faceDownOverlayMesh) {
        actor.faceDownOverlayMesh.visible =
          Boolean(nextOverlayUrl) &&
          actor.faceDown &&
          !empty &&
          Boolean(actor.faceDownOverlayMaterial?.map);
      }

      // The same pile can reveal successive copies of one scan with different finishes.
      syncActorFaceGeometry(actor, Boolean(card.print?.squareCorners));
      const { key: nextSourceKey, url: faceUrlForSlot } = buildFaceSourceKey(
        card,
        faceDown,
        empty,
        isPhysicallyInspected,
      );
      if (actor.faceSourceKey !== nextSourceKey) {
        materialsChanged = true;
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.faceSourceKey = nextSourceKey;
        actor.faceMaterial.map =
          nextSourceKey.startsWith("text:") && card.fallback
            ? fallbackTextureFor(card.fallback)
            : null;
        actor.faceMaterial.color.setHex(actor.faceMaterial.map ? 0xffffff : 0xd8d0be);
        actor.faceMaterial.needsUpdate = true;
        if (faceUrlForSlot) {
          requestFaceTexture(faceUrlForSlot, actor, nextSourceKey, card.print, card.fallback);
        }
      }

      const isDragged = dragged !== null && dragged.key === card.key;
      const isHovered = !isDragged && !isPhysicallyInspected && state.hoveredKey === card.key;
      syncActorRim(actor, card, isDragged, dragged, isHovered, lastHoverPayingKeys, flame);

      syncStack(actor, card, surface);

      if (!isPhysicallyInspected && actor.raised !== isHovered) {
        actor.raised = isHovered;
        actor.hoverAge = 0;
      }

      if (card.zone === "hand") {
        if (!isPhysicallyInspected) {
          if (isDragged) {
            const dragCenterX = dragged.x - (dragged.gripOffsetX ?? 0);
            const dragCenterY = dragged.y - (dragged.gripOffsetY ?? 0);
            const previewW = handPreviewWidth(
              card.width,
              state.stage.width,
              state.stage.height,
              state.stage.width - (state.handRightInset ?? 0),
            );
            const mapped = stageToHandLocal(
              dragCenterX,
              dragCenterY,
              previewW,
              state.stage,
              activeFovDeg,
              HAND_DEPTH - 0.36,
            );
            const baseQuat = cardTargetQuaternion("hand", faceDown, 0);
            applyDragGripOrientation(
              actor.targetQuaternion,
              baseQuat,
              handDragGrip,
              Boolean(dragged.overPlayZone),
            );
            actor.targetPosition.set(mapped.x, mapped.y, -HAND_DEPTH + 0.36);
            actor.targetScale = mapped.scale;
          } else {
            const handIdx = lastHandIndexByKey.get(card.key) ?? 0;
            applyHandRestPose(actor, card, handIdx, handCount, state, isHovered, hoveredHandIdx);
          }
        }
      } else {
        let blockedAttackerPos: { x: number; y: number } | null = null;
        if (card.zone === "battlefield") {
          const blockedAttackerKeys = combatBlockerTargetsByKey.get(card.key);
          if (blockedAttackerKeys && blockedAttackerKeys.length > 0) {
            let sx = 0;
            let sy = 0;
            let cnt = 0;
            for (const attKey of blockedAttackerKeys) {
              const attCard = cardsByKeyForCombat.get(attKey);
              if (attCard) {
                sx += attCard.x;
                sy += attCard.y;
                cnt += 1;
              }
            }
            if (cnt > 0) blockedAttackerPos = { x: sx / cnt, y: sy / cnt };
          }
        }
        let attackerTargetPos: { x: number; y: number } | null = null;
        if (card.zone === "battlefield" && combatAttackerSet.has(card.key)) {
          const target = combatAttackerTargetByKey.get(card.key);
          if (target?.card) {
            const targetCard = cardsByKeyForCombat.get(target.card);
            if (targetCard) attackerTargetPos = { x: targetCard.x, y: targetCard.y };
          } else if (target?.seat) {
            const targetMat = state.playmats?.find((m) => m.seatId === target.seat);
            if (targetMat) attackerTargetPos = { x: targetMat.x, y: targetMat.y };
          }
        }
        const combatPosture =
          card.zone === "battlefield"
            ? computeCombatPostureOffset({
                cardX: card.x,
                cardY: card.y,
                cardWidth: card.width,
                stageHeight: state.stage.height,
                isAttacking: combatAttackerSet.has(card.key),
                blockedAttackerPos,
                attackerTargetPos,
              })
            : { dx: 0, dy: 0, pitchRad: 0, liftUnits: 0 };
        const mapped = stageToTableWorld(
          card.x + combatPosture.dx,
          card.y + combatPosture.dy,
          card.width,
          state.stage,
        );
        const stackHeight =
          actor.stackCount * surface.effectiveStackLayerStep * mapped.scale;
        const tapped = Math.abs(card.rotateDeg % 180) > 45;
        const halfW = ((tapped ? SLEEVE_HEIGHT : SLEEVE_WIDTH) * mapped.scale) / 2;
        const halfH = ((tapped ? SLEEVE_WIDTH : SLEEVE_HEIGHT) * mapped.scale) / 2;
        const minX = mapped.x - halfW;
        const maxX = mapped.x + halfW;
        const minZ = mapped.z - halfH;
        const maxZ = mapped.z + halfH;
        let baseY = BOARD_Y;
        for (const prior of placedTableRects) {
          if (
            maxX > prior.minX &&
            minX < prior.maxX &&
            maxZ > prior.minZ &&
            minZ < prior.maxZ
          ) {
            baseY = Math.max(baseY, prior.topY);
          }
        }
        const shingleStep = 0.068 * mapped.scale * actor.thickness;
        actor.baseBoardY = baseY + stackHeight;
        if (!empty)
          placedTableRects.push({
            minX,
            maxX,
            minZ,
            maxZ,
            topY: baseY + stackHeight + shingleStep,
          });
        const pitchClearance =
          Math.abs(combatPosture.pitchRad) > 1e-4
            ? edgeClearance(halfH, combatPosture.pitchRad) + 0.03
            : 0;
        actor.baseBoardPos.set(
          mapped.x,
          actor.baseBoardY + Math.max(combatPosture.liftUnits, pitchClearance),
          mapped.z,
        );
        actor.baseBoardScale = mapped.scale;
        actor.baseBoardQuat.copy(
          cardTargetQuaternion(card.zone, faceDown, card.rotateDeg),
        );
        if (Math.abs(combatPosture.pitchRad) > 1e-4) {
          _bfTiltQuat.setFromAxisAngle(AXIS_X, combatPosture.pitchRad);
          actor.baseBoardQuat.premultiply(_bfTiltQuat);
        }
        if (
          card.zone === "battlefield" &&
          actor.initialized &&
          actor.lastRotateDeg !== null &&
          actor.lastRotateDeg !== card.rotateDeg &&
          !isPhysicallyInspected
        ) {
          actor.tapping = true;
          const prevTapped = Math.abs(actor.lastRotateDeg % 180) > 45;
          const nextTapped = Math.abs(card.rotateDeg % 180) > 45;
          if (
            prevTapped !== nextTapped &&
            !forceImmediateReconcile &&
            !newlyDeclaredAttackerKeys.has(card.key)
          ) {
            const tapReason: "tap" | "untap" = nextTapped ? "tap" : "untap";
            actor.tappingReason = tapReason;
            frameTapEvents.push({ actor, card, reason: tapReason });
          }
        }
        actor.lastRotateDeg = card.rotateDeg;

        if (!isPhysicallyInspected) {
          applyBattlefieldPose(actor, card, state, isHovered);
        }
        if (card.zone === "pile" || card.rearRow) {
          const faceY = actor.baseBoardY + Math.abs(faceOffset(faceDown)) * mapped.scale * actor.thickness;
          const face = {
            position: actor.group.position,
            target: actor.baseBoardPos,
            extraTarget: isPhysicallyInspected ? undefined : actor.targetPosition,
            skipPosition: () => actor.inspected,
            rowZ: mapped.z,
            faceY,
            halfDepth: halfH,
            snap: !actor.initialized || reducedMotion || resized || fovChanged,
          };
          rearFaces.push(face);
          if (card.pileSeatId && (card.kind === "graveyard" || card.kind === "library")) {
            if (surface.bare) face.halfDepth = (tapped ? CARD_WIDTH : CARD_HEIGHT) * mapped.scale / 2;
            pileRows.push({ seatId: card.pileSeatId, kind: card.kind, face });
          } else if (card.key.startsWith("plane:")) {
            if (surface.bare) face.halfDepth = (tapped ? CARD_WIDTH : CARD_HEIGHT) * mapped.scale / 2;
            pileRows.push({
              seatId: "planar",
              kind: card.key === "plane:0" ? "library" : "graveyard",
              face,
            });
          } else if (card.key.startsWith("scheme:")) {
            if (surface.bare) face.halfDepth = (tapped ? CARD_WIDTH : CARD_HEIGHT) * mapped.scale / 2;
            pileRows.push({
              seatId: "scheme",
              kind: card.key === "scheme:top" ? "library" : "graveyard",
              face,
            });
          }
        }
      }

      if (isPhysicallyInspected && nextInspect) {
        if (!actor.initialized) {
          // If an actor was freshly allocated/recreated mid-inspection (e.g. via
          // cosmetics hot-swap), mount it directly in Foreground space at its
          // foreground target pose so it never flashes at the camera origin.
          foregroundGroup.add(actor.group);
          actor.currentSpace = "foreground";
          syncActorShadows(actor);
          actor.inspected = true;
          actor.flipTarget = nextInspect.flipped;
          actor.flipProgress = nextInspect.flipped ? 1 : 0;
          if (syncActorInspectFaces(actor, card)) layersDirty = true;
          actor.sourceGlow.visible = false;
          actor.rimMesh.visible = false;
          applyForegroundInspectPose(
            actor,
            card,
            nextInspect,
            state,
            !reducedMotion && actorHasLiveInspectEffect(actor) ? performance.now() * 0.001 : 0,
          );
          actor.posVel.set(0, 0, 0);
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          applyCardScale(actor);
          actor.initialized = true;
          layersDirty = true;
        } else if (enterActorInspection(actor, card, nextInspect, state)) {
          layersDirty = true;
        }
      } else if (!actor.initialized || reducedMotion || resized || fovChanged || forceImmediateReconcile) {
        // A viewport change or replay-seek/snapshot-reset reconciles immediately
        // with zero invented forward gameplay transitions.
        let rawAuthArrival =
          !actor.initialized &&
          !resized &&
          !fovChanged &&
          !forceImmediateReconcile
            ? (pendingArrivalsByKey.get(card.key) ??
                (card.visualId ? pendingArrivalsByVisual.get(card.visualId) : undefined))
            : undefined;
        if (
          !rawAuthArrival &&
          !actor.initialized &&
          !resized &&
          !fovChanged &&
          !forceImmediateReconcile &&
          card.kind === "back" &&
          !previousCards.has(card.key)
        ) {
          const backMatch = /^(.+):back:(\d+)$/.exec(card.key);
          if (backMatch) {
            const queue = pendingAnonymousHandArrivals.get(backMatch[1]!);
            if (queue && queue.length > 0) {
              rawAuthArrival = queue.shift();
            }
          }
        }
        const authArrival = !reducedMotion ? rawAuthArrival : undefined;
        const arriving =
          !actor.initialized &&
          !rawAuthArrival &&
          card.arrival &&
          !reducedMotion &&
          !resized &&
          !fovChanged &&
          !forceImmediateReconcile;
        actor.posVel.set(0, 0, 0);
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        if (rawAuthArrival && reducedMotion && hasHydratedInitialScene) {
          // Under reducedMotion, snap immediately without 3D motion/VFX bursts
          // while emitting authoritative lifecycle hooks so physical audio stays alive.
          const toSpace: CardCoordinateSpace = card.zone === "hand" ? "camera" : "world";
          const reducedMeta: MovementLifecycleMetadata = {
            key: card.key,
            colorHex: card.colorHex,
            isLand: card.isLand,
            isPermanent: card.isPermanent ?? card.zone === "battlefield",
            impactTier: card.impactTier,
            isViewer: card.isViewer ?? (card.zone === "hand" ? true : undefined),
            batchIndex: rawAuthArrival.batchIndex,
            batchSize: rawAuthArrival.batchSize,
            worldPos:
              toSpace === "world"
                ? { x: actor.targetPosition.x, z: actor.targetPosition.z }
                : undefined,
          };
          for (const phase of ["pickup", "leave", "impact", "settle"] as const) {
            lifecycleBus.emitQuick({
              phase,
              visualId: rawAuthArrival.visualId ?? card.visualId ?? card.key,
              actorInstanceId: actor.actorInstanceId,
              reason: rawAuthArrival.reason,
              fromSpace: rawAuthArrival.sourceSpace,
              toSpace,
              progress: phase === "impact" || phase === "settle" ? 1 : 0,
              batchId: rawAuthArrival.batchId,
              category: rawAuthArrival.category,
              meta: reducedMeta,
            });
          }
        } else if (authArrival) {
          const toSpace: CardCoordinateSpace = card.zone === "hand" ? "camera" : "world";
          const arrivalMeta: MovementLifecycleMetadata = {
            key: card.key,
            colorHex: card.colorHex,
            isLand: card.isLand,
            isPermanent: card.isPermanent ?? card.zone === "battlefield",
            impactTier: card.impactTier,
            isViewer: card.isViewer ?? (card.zone === "hand" ? true : undefined),
            batchIndex: authArrival.batchIndex,
            batchSize: authArrival.batchSize,
            worldPos:
              toSpace === "world"
                ? { x: actor.targetPosition.x, z: actor.targetPosition.z }
                : undefined,
          };
          if (authArrival.tokenSpawn) {
            actor.group.position.set(
              actor.targetPosition.x,
              actor.targetPosition.y + 0.55,
              actor.targetPosition.z,
            );
            actor.currentScale = actor.targetScale * 0.72;
          } else if (authArrival.sourceWorldPos && authArrival.sourceWorldQuat) {
            if (toSpace === "camera") {
              spaceRig.updateMatrices();
              const transferred = transferPoseBetweenSpaces({
                pose: createCardPose({
                  position: authArrival.sourceWorldPos,
                  quaternion: authArrival.sourceWorldQuat,
                  scale: authArrival.sourceScale ?? actor.targetScale,
                }),
                fromSpace: "world",
                toSpace: "camera",
                roots: spaceRig,
              });
              actor.group.position.copy(transferred.pose.position);
              actor.group.quaternion.copy(
                authArrival.flipFaceUp
                  ? cardTargetQuaternion("hand", true, 0)
                  : transferred.pose.quaternion,
              );
              actor.currentScale = transferred.pose.scale.x;
            } else {
              actor.group.position.copy(authArrival.sourceWorldPos);
              actor.group.quaternion.copy(authArrival.sourceWorldQuat);
              actor.currentScale = authArrival.sourceScale ?? actor.targetScale;
            }
          }
          actor.emergeDelaySec = authArrival.delaySec;
          actor.travelLifecycle = {
            reason: authArrival.reason,
            batchId: authArrival.batchId,
            category: authArrival.category,
            fromSpace: authArrival.sourceSpace,
            toSpace,
            totalDistance: Math.max(
              0.01,
              actor.group.position.distanceTo(actor.targetPosition),
            ),
            impactEmitted: false,
            lastTravelQuarter: 0,
            startPos: actor.group.position.clone(),
            arcHeight: toSpace === "world" ? 0.55 : 0.08,
            flipFaceUp: authArrival.flipFaceUp,
            meta: arrivalMeta,
          };
          if (authArrival.flipFaceUp && actor.backLayer && !actor.backLayer.visible) {
            actor.backLayer.visible = true;
            if (actor.backingLayer) actor.backingLayer.visible = true;
            layersDirty = true;
          }
          lifecycleBus.emitQuick({
            phase: "pickup",
            visualId: authArrival.visualId ?? card.visualId ?? card.key,
            actorInstanceId: actor.actorInstanceId,
            reason: authArrival.reason,
            fromSpace: authArrival.sourceSpace,
            toSpace,
            progress: 0,
            batchId: authArrival.batchId,
            category: authArrival.category,
            meta: arrivalMeta,
          });
          if (authArrival.delaySec <= 0) {
            lifecycleBus.emitQuick({
              phase: "leave",
              visualId: authArrival.visualId ?? card.visualId ?? card.key,
              actorInstanceId: actor.actorInstanceId,
              reason: authArrival.reason,
              fromSpace: authArrival.sourceSpace,
              toSpace,
              progress: 0,
              batchId: authArrival.batchId,
              category: authArrival.category,
              meta: arrivalMeta,
            });
          }
        } else if (arriving && card.arrival) {
          // Released land awaiting server confirmation.
          const { x, y, width: faceWidth } = card.arrival;
          const depth = actor.targetPosition.clone().applyMatrix4(camera.matrixWorldInverse);
          const distance = Math.max(camera.near * 2, -depth.z * 0.75);
          const entry = stageToHandLocal(x, y, faceWidth || card.width, state.stage, activeFovDeg, distance);
          actor.group.position.set(entry.x, entry.y, -distance).applyMatrix4(camera.matrixWorld);
          actor.group.quaternion.copy(camera.quaternion);
          actor.currentScale = entry.scale;
          const landMeta: MovementLifecycleMetadata = {
            key: card.key,
            colorHex: card.colorHex,
            isLand: card.isLand ?? true,
            isPermanent: true,
            impactTier: card.impactTier ?? "subtle",
            isViewer: card.isViewer ?? true,
            worldPos: { x: actor.targetPosition.x, z: actor.targetPosition.z },
          };
          actor.travelLifecycle = {
            reason: "zone-change",
            category: "zone",
            fromSpace: "camera",
            toSpace: "world",
            totalDistance: Math.max(
              0.01,
              actor.group.position.distanceTo(actor.targetPosition),
            ),
            impactEmitted: false,
            lastTravelQuarter: 0,
            meta: landMeta,
          };
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: card.visualId ?? card.key,
            actorInstanceId: actor.actorInstanceId,
            reason: "zone-change",
            fromSpace: "camera",
            toSpace: "world",
            progress: 0,
            category: "zone",
            meta: landMeta,
          });
        }
        applyCardScale(actor);
        actor.initialized = true;
      } else if (actor.travelLifecycle) {
        actor.travelLifecycle.totalDistance = Math.max(
          0.01,
          actor.group.position.distanceTo(actor.targetPosition),
        );
      }
    }

    // Drain any remaining unconsumed opponent anonymous hand arrivals (e.g.
    // draw-and-discard batches with zero net hand-size change so no new `back:N`
    // key appeared). Fly a pooled transient back from the source pile into the
    // opponent's hand fan, or emit immediate lifecycle hooks under reducedMotion.
    const lastAnonymousDrawTravelIdBySeat = new Map<string, string>();
    if (pendingAnonymousHandArrivals.size > 0) {
      for (const [seatId, queue] of pendingAnonymousHandArrivals) {
        if (queue.length === 0) continue;
        const targetPose = resolveOpponentHandWorldPose(seatId);
        const seatDeck = lastCardsByKey.get(`${seatId}:library`)?.deck;
        const { id: surfaceId, surface } = surfaceFor(seatDeck);
        for (const arrival of queue) {
          const arrivalVis = arrival.visualId ?? `anon-draw:${++transientTravelSeq}`;
          if (reducedMotion) {
            if (hasHydratedInitialScene) {
              const reducedMeta: MovementLifecycleMetadata = {
                batchIndex: arrival.batchIndex,
                batchSize: arrival.batchSize,
                worldPos: targetPose
                  ? { x: targetPose.position.x, z: targetPose.position.z }
                  : undefined,
              };
              for (const phase of ["pickup", "leave", "impact", "settle"] as const) {
                lifecycleBus.emitQuick({
                  phase,
                  visualId: arrivalVis,
                  actorInstanceId: 0,
                  reason: arrival.reason,
                  fromSpace: arrival.sourceSpace,
                  toSpace: "world",
                  progress: phase === "impact" || phase === "settle" ? 1 : 0,
                  batchId: arrival.batchId,
                  category: arrival.category,
                  meta: reducedMeta,
                });
              }
            }
            continue;
          }
          if (
            !forceImmediateReconcile &&
            !resized &&
            !fovChanged &&
            targetPose &&
            arrival.sourceWorldPos &&
            arrival.sourceWorldQuat
          ) {
            const syntheticCard: LiveSceneCard = {
              key: `transient:${++transientTravelSeq}`,
              kind: "back",
              zone: "battlefield",
              x: state.stage.width * 0.5,
              y: state.stage.height * 0.5,
              width: 110,
              rotateDeg: 0,
              order: 200,
              faceDown: true,
              deck: seatDeck,
            };
            const travelActor = createActor(syntheticCard, surfaceId, surface);
            travelActor.faceDown = true;
            travelActor.faceMesh.visible = false;
            if (travelActor.frontFilmLayer) travelActor.frontFilmLayer.visible = false;
            if (travelActor.backLayer) travelActor.backLayer.visible = true;
            if (travelActor.backingLayer) travelActor.backingLayer.visible = true;
            travelActor.group.position.copy(arrival.sourceWorldPos);
            travelActor.group.quaternion.copy(arrival.sourceWorldQuat);
            travelActor.currentScale = arrival.sourceScale ?? targetPose.scale;
            applyCardScale(travelActor);
            travelActor.initialized = true;
            const travelId = launchTransientTravel({
              actor: travelActor,
              toPos: targetPose.position,
              toQuat: targetPose.quaternion,
              toScale: targetPose.scale,
              fromSpace: arrival.sourceSpace,
              toSpace: "world",
              delaySec: arrival.delaySec,
              durationSec: 0.28,
              arcHeight: 0.65,
              flipFaceDown: false,
              flipFaceUp: false,
              breaksContinuity: false,
              reason: arrival.reason,
              batchId: arrival.batchId,
              category: arrival.category,
              visualId: arrivalVis,
              meta: {
                batchIndex: arrival.batchIndex,
                batchSize: arrival.batchSize,
              },
            });
            if (travelId) lastAnonymousDrawTravelIdBySeat.set(seatId, travelId);
            layersDirty = true;
          }
        }
      }
      pendingAnonymousHandArrivals.clear();
    }
    if (deferredAnonymousHandDepartures.length > 0) {
      const pendingDepartures = deferredAnonymousHandDepartures.splice(0);
      for (const { seatId, launch } of pendingDepartures) {
        if (launch(lastAnonymousDrawTravelIdBySeat.get(seatId))) layersDirty = true;
      }
    }

    // Emit coordinated batched Tap / Untap lifecycle hooks synchronized to the
    // 155ms in-place rotation (with automatic polyphony capping for 5+ lands!).
    if (frameTapEvents.length > 0 && !forceImmediateReconcile && hasHydratedInitialScene) {
      const tapBatchId = `tap:${state.movementFrame?.toEventSequence ?? performance.now()}`;
      const tapSize = frameTapEvents.filter((e) => e.reason === "tap").length;
      const untapSize = frameTapEvents.length - tapSize;
      let tapIdx = 0;
      let untapIdx = 0;
      for (const ev of frameTapEvents) {
        const isTap = ev.reason === "tap";
        const idx = isTap ? tapIdx++ : untapIdx++;
        const total = isTap ? tapSize : untapSize;
        const meta: MovementLifecycleMetadata = {
          key: ev.card.key,
          colorHex: ev.card.colorHex,
          isLand: ev.card.isLand,
          isPermanent: true,
          isViewer:
            ev.card.isViewer ??
            (viewerSeatIdForFx && ev.card.pileSeatId
              ? ev.card.pileSeatId === viewerSeatIdForFx
              : true),
          worldPos: { x: ev.actor.baseBoardPos.x, z: ev.actor.baseBoardPos.z },
          batchIndex: idx,
          batchSize: total,
        };
        lifecycleBus.emitQuick({
          phase: "pickup",
          visualId: ev.actor.visualId ?? ev.card.key,
          actorInstanceId: ev.actor.actorInstanceId,
          reason: ev.reason,
          fromSpace: "world",
          toSpace: "world",
          progress: 0,
          batchId: tapBatchId,
          category: "battlefield-state",
          meta,
        });
        lifecycleBus.emitQuick({
          phase: "leave",
          visualId: ev.actor.visualId ?? ev.card.key,
          actorInstanceId: ev.actor.actorInstanceId,
          reason: ev.reason,
          fromSpace: "world",
          toSpace: "world",
          progress: 0,
          batchId: tapBatchId,
          category: "battlefield-state",
          meta,
        });
      }
    }

    alignPileBases(pileRows);
    alignRearFaces(freeLookEnabled ? null : cameraPose, true);
    // Sync Casting, Stack, Opening Hand & Decision Tray BEFORE Pile collapse and
    // BEFORE tabletop disposal so transitioning actors keep their exact instance!
    if (
      syncPhysicalCastingAndStack(
        state.casting ?? null,
        state.stack ?? null,
        nextInspect,
        state,
        activeKeys,
      )
    ) {
      layersDirty = true;
    }
    if (
      syncPhysicalOpeningHand(
        state.openingHand ?? null,
        nextInspect,
        state,
        activeKeys,
      )
    ) {
      layersDirty = true;
    }
    if (syncPhysicalDecisionTray(state.decisionTray ?? null, nextInspect, state)) {
      layersDirty = true;
    }
    if (pendingCastingHandoff) {
      if (forceImmediateReconcile || reducedMotion || pendingCastingHandoff.remainingUpdates <= 0) {
        if (flushPendingCastingHandoff()) layersDirty = true;
      } else {
        pendingCastingHandoff.remainingUpdates -= 1;
      }
    }
    if (pendingHandHandoffs.size > 0) {
      for (const [hKey, entry] of pendingHandHandoffs) {
        if (forceImmediateReconcile || reducedMotion || entry.remainingUpdates <= 0) {
          pendingHandHandoffs.delete(hKey);
          disposeActor(entry.actor);
          layersDirty = true;
        } else {
          entry.remainingUpdates -= 1;
        }
      }
    }
    if (syncPhysicalPile(state.pile ?? null, nextInspect, state)) {
      layersDirty = true;
    }

    for (const [key, marker] of exileMarkers) {
      if (activeKeys.has(key)) continue;
      marker.removeFromParent();
      marker.material.dispose();
      exileMarkers.delete(key);
    }
    for (const [key, actor] of actors) {
      if (activeKeys.has(key)) continue;
      if (actor.currentSpace === "foreground") {
        // Redirect a card destroyed/moved mid-inspection seamlessly from its
        // live Foreground pose into world space so departures fly cleanly
        // toward its authoritative destination instead of abruptly vanishing.
        spaceRig.updateMatrices();
        const transferred = reparentCardPreservingWorldPose(
          actor.group,
          "foreground",
          "world",
          spaceRig,
        );
        actor.currentSpace = "world";
        syncActorShadows(actor);
        actor.currentScale = transferred.pose.scale.x;
        actor.inspected = false;
        actor.group.visible = true;
      }
      if (actor.zone !== "hand") {
        recentCardPositions.set(key, {
          x: actor.baseBoardPos.x,
          z: actor.baseBoardPos.z,
        });
        while (recentCardPositions.size > 128) {
          const oldest = recentCardPositions.keys().next().value;
          if (oldest === undefined) break;
          recentCardPositions.delete(oldest);
        }
      }
      actors.delete(key);
      layersDirty = true;
      if (
        actor.zone === "battlefield" &&
        actor.initialized &&
        actor.group.visible &&
        !forceImmediateReconcile
      ) {
        if (reducedMotion) {
          const planned = plannedBattlefieldDepartures.get(key);
          if (planned && hasHydratedInitialScene) {
            const depKind: DepartureKind =
              planned.destination.zone === "exile"
                ? "burn"
                : planned.destination.zone === "hand"
                  ? "hand"
                  : planned.destination.zone === "library"
                    ? "library"
                    : "rip";
            const prevCard = previousCards.get(key);
            lifecycleBus.emitQuick({
              phase: "leave",
              visualId: actor.visualId ?? key,
              actorInstanceId: actor.actorInstanceId,
              reason: planned.reason,
              fromSpace: "world",
              toSpace: depKind === "hand" ? "camera" : "world",
              progress: 0,
              batchId: planned.batchId,
              category: planned.category,
              meta: {
                key,
                departureKind: depKind,
                batchIndex: planned.batchIndex,
                batchSize: planned.batchSize,
                accentDelaySec: planned.delaySec,
                speedScale: departures.speed,
                colorHex: prevCard?.colorHex,
                impactTier: prevCard?.impactTier,
                worldPos: { x: actor.baseBoardPos.x, z: actor.baseBoardPos.z },
              },
            });
          }
          disposeActor(actor);
          continue;
        }
        const stale = leaving.get(key);
        if (stale) disposeActor(stale.actor);
        leaving.set(key, { actor, card: previousCards.get(key) });
        continue;
      }
      if (
        actor.zone === "hand" &&
        actor.initialized &&
        actor.group.visible &&
        !forceImmediateReconcile &&
        !reducedMotion &&
        !actor.faceDown
      ) {
        // Hold departing viewer hand actors across a single React commit tick
        // (up to 80ms) so Hand -> ModeChoice (`DecisionStage` subject effect)
        // or delayed Casting registration reclaims the exact same actor instance.
        const prior = pendingHandHandoffs.get(key);
        if (prior) disposeActor(prior.actor);
        pendingHandHandoffs.set(key, {
          actor,
          key,
          visualId: actor.visualId ?? null,
          remainingUpdates: 1,
          expiresAtMs: performance.now() + 80,
        });
        continue;
      }
      disposeActor(actor);
    }

    // Drive authoritative battlefield departures (`destroy`, `sacrifice`, `exile`,
    // `return-to-hand`, `put-top`, `put-bottom`, and `batchId` board wipes) directly
    // from Phase 1 movement facts without legacy snapshot-diff guessing!
    if (
      !reducedMotion &&
      !forceImmediateReconcile &&
      hasHydratedInitialScene &&
      leaving.size > 0 &&
      plannedBattlefieldDepartures.size > 0
    ) {
      const authDepartureItems: LiveDepartureItem[] = [];
      for (const [key, planned] of plannedBattlefieldDepartures) {
        if (!leaving.has(key)) continue;
        const kind: DepartureKind =
          planned.destination.zone === "exile"
            ? "burn"
            : planned.destination.zone === "hand"
              ? "hand"
              : planned.destination.zone === "library"
                ? "library"
                : "rip";
        authDepartureItems.push({
          key,
          kind,
          seatId: planned.destination.ownerSeatId,
        });
      }
      if (authDepartureItems.length > 0) {
        playDepartures(authDepartureItems);
      }
    }

    if (layersDirty) {
      materialsChanged = true;
      rebuildLayers();
    }

    hasHydratedInitialScene = true;
    forceImmediateReconcile = false;
    lifecycleFx.setSuppressed(false);
    scheduleRender();
  }

  const corners = [
    new THREE.Vector3(),
    new THREE.Vector3(),
    new THREE.Vector3(),
    new THREE.Vector3(),
  ];

  function projectActors(): void {
    const onProject = options.onProject;
    if (!onProject || currentStage.width <= 0 || currentStage.height <= 0) {
      return;
    }
    const { width, height } = currentStage;
    const rects = new Map<string, ProjectedCardRect>();
    const project = (key: string, mesh: THREE.Object3D, hw: number, hh: number, z: number, solid = false) => {
      if (!mesh.visible) mesh.updateWorldMatrix(true, false);
      corners[0]!.set(-hw, -hh, z);
      corners[1]!.set(hw, -hh, z);
      corners[2]!.set(hw, hh, z);
      corners[3]!.set(-hw, hh, z);

      let minX = Infinity;
      let maxX = -Infinity;
      let minY = Infinity;
      let maxY = -Infinity;
      let allBehindCamera = true;
      let c0x = 0, c0y = 0, c1x = 0, c1y = 0, c2x = 0, c2y = 0;
      // A die has clickable sides as well as a top face.
      for (let i = 0; i < (solid ? 8 : 4); i++) {
        const corner = corners[i % 4]!;
        if (solid) corner.set(i & 1 ? hw : -hw, i & 2 ? hh : -hh, i & 4 ? z : -z);
        corner.applyMatrix4(mesh.matrixWorld).project(camera);
        if (corner.z <= 1.0) allBehindCamera = false;
        const sx = (corner.x * 0.5 + 0.5) * width;
        const sy = (0.5 - corner.y * 0.5) * height;
        if (!solid) {
          if (i === 0) { c0x = sx; c0y = sy; }
          else if (i === 1) { c1x = sx; c1y = sy; }
          else if (i === 2) { c2x = sx; c2y = sy; }
        }
        if (sx < minX) minX = sx;
        if (sx > maxX) maxX = sx;
        if (sy < minY) minY = sy;
        if (sy > maxY) maxY = sy;
      }
      if (allBehindCamera || !Number.isFinite(minX) || !Number.isFinite(maxX)) {
        return;
      }
      minY = Math.max(minY, 0);
      if (maxY <= minY) return;
      const rectW = Math.max(1, maxX - minX);
      const rectH = Math.max(1, maxY - minY);
      const brX = !solid
        ? c1x + (c0x - c1x) * 0.055 + (c2x - c1x) * 0.025
        : undefined;
      const brY = !solid
        ? c1y + (c0y - c1y) * 0.055 + (c2y - c1y) * 0.025
        : undefined;
      const angleDeg = !solid
        ? Math.atan2(c1y - c0y, c1x - c0x) * (180 / Math.PI)
        : undefined;
      rects.set(key, {
        left: minX,
        top: minY,
        width: rectW,
        height: rectH,
        centerX: (minX + maxX) / 2,
        centerY: (minY + maxY) / 2,
        ...(brX !== undefined && brY !== undefined && angleDeg !== undefined
          ? { brX, brY, angleDeg }
          : {}),
      });
    };
    for (const [key, actor] of actors) {
      if (freeLookEnabled && actor.zone === "hand") continue;
      project(key, actor.group, actor.cardWidth / 2, actor.cardHeight / 2, faceOffset(actor.faceDown));
    }
    for (const [key, actor] of pileActors) {
      project(key, actor.group, actor.cardWidth / 2, actor.cardHeight / 2, faceOffset(actor.faceDown));
    }
    if (castingActor && castingActor.group.visible) {
      project(
        `cast:${castingActor.key}`,
        castingActor.group,
        castingActor.cardWidth / 2,
        castingActor.cardHeight / 2,
        faceOffset(castingActor.faceDown),
      );
      if (!actors.has(castingActor.key)) {
        project(
          castingActor.key,
          castingActor.group,
          castingActor.cardWidth / 2,
          castingActor.cardHeight / 2,
          faceOffset(castingActor.faceDown),
        );
      }
    }
    for (const [stackHandle, actor] of stackActors) {
      if (!actor.group.visible) continue;
      project(
        `stack:${stackHandle}`,
        actor.group,
        actor.cardWidth / 2,
        actor.cardHeight / 2,
        faceOffset(actor.faceDown),
      );
      project(
        stackHandle,
        actor.group,
        actor.cardWidth / 2,
        actor.cardHeight / 2,
        faceOffset(actor.faceDown),
      );
    }
    for (const [key, actor] of openingActors) {
      if (!actor.group.visible) continue;
      project(
        key,
        actor.group,
        actor.cardWidth / 2,
        actor.cardHeight / 2,
        faceOffset(actor.faceDown),
      );
    }
    for (const [key, actor] of decisionActors) {
      if (!actor.group.visible) continue;
      project(
        key,
        actor.group,
        actor.cardWidth / 2,
        actor.cardHeight / 2,
        faceOffset(actor.faceDown),
      );
    }
    for (const [key, marker] of exileMarkers) {
      project(key, marker, LIP_X, LIP_Y, 0);
    }
    if (planar) project("plane:die", planar.pivot, 1, 1, 1, true);
    for (const [key, rect] of projectedSeats) rects.set(key, rect);
    lastProjectedRects.clear();
    for (const [key, rect] of rects) lastProjectedRects.set(key, rect);
    onProject(rects);
  }

  // Use the same camera projection for both the HTML badges and the 3D preview.
  const projectedSeats = new Map<string, ProjectedCardRect>();
  function projectSeats(): void {
    const { width, height } = currentStage;
    projectedSeats.clear();
    const labelPt = corners[0]!;
    const sealEdgePt = corners[1]!;
    for (const mat of matPoses) {
      const { seatId } = mat;
      const anchor3d = seatSealsRig?.getAnchor(seatId) ?? null;

      if (anchor3d) {
        labelPt.set(anchor3d.x, anchor3d.y, anchor3d.z).project(camera);
        sealEdgePt
          .set(anchor3d.x + anchor3d.radiusWorld, anchor3d.y, anchor3d.z)
          .project(camera);
        if (
          labelPt.z <= 1.0 &&
          Number.isFinite(labelPt.x) &&
          Number.isFinite(labelPt.y)
        ) {
          const sx = (labelPt.x * 0.5 + 0.5) * width;
          const sy = (0.5 - labelPt.y * 0.5) * height;
          const ex = (sealEdgePt.x * 0.5 + 0.5) * width;
          const diamPx = Math.max(36, Math.abs(ex - sx) * 2);
          const rect = {
            left: sx - diamPx / 2,
            top: sy - diamPx / 2,
            width: diamPx,
            height: diamPx,
            centerX: sx,
            centerY: sy,
          };
          projectedSeats.set(`seat-board:${seatId}`, rect);
        }
        continue;
      }

      // Fallback anchor when 3D seals are not mounted (pushed cleanly behind lands/playmat).
      const { sealX, z } = seatLanes(mat);
      labelPt.set(sealX, 0.25, z).project(camera);
      if (
        labelPt.z <= 1.0 &&
        Number.isFinite(labelPt.x) &&
        Number.isFinite(labelPt.y)
      ) {
        const bx = (labelPt.x * 0.5 + 0.5) * width;
        const by = (0.5 - labelPt.y * 0.5) * height;
        const rect = {
          left: bx - 32,
          top: by - 32,
          width: 64,
          height: 64,
          centerX: bx,
          centerY: by,
        };
        projectedSeats.set(`seat-board:${seatId}`, rect);
      }
    }
  }

  function flushPendingImpacts(now: number): boolean {
    let anyPending = false;
    for (let i = pendingImpacts.length - 1; i >= 0; i--) {
      const pending = pendingImpacts[i]!;
      if (pending.strikeRef?.abandoned) {
        pendingImpacts.splice(i, 1);
        continue;
      }
      const reachedContact = pending.strikeRef
        ? (pending.strikeRef.elapsed ?? 0) >=
          strikeContactSeconds(pending.strikeRef.profile)
        : now >= pending.at;
      if (!reachedContact) {
        anyPending = true;
        continue;
      }
      pendingImpacts.splice(i, 1);
      if (pending.strikeRef) {
        pending.strikeRef.impactFired = true;
      }
      // Drive combat strike impact VFX + contact foley through the unified
      // lifecycle bus so combat physics stays decoupled from VFX/audio state.
      lifecycleBus.emitQuick({
        phase: "impact",
        visualId: pending.visualId ?? "combat-strike",
        actorInstanceId: pending.actorInstanceId ?? 0,
        reason: "combat-strike",
        fromSpace: "world",
        toSpace: "world",
        progress: 0.9,
        category: "combat",
        meta: {
          impactSeam: pending.seam,
          power: pending.power,
          batchIndex: pending.batchIndex,
          batchSize: pending.batchSize,
          targetIsSeat: pending.targetIsSeat,
          worldPos: { x: pending.seam.at.x, z: pending.seam.at.z },
        },
      });
      if (!reducedMotion && !freeLookEnabled && pending.thump > 0) {
        thumps.push({
          start: now,
          strength: pending.thump * (fastMode ? 0.6 : 1),
          dirX: pending.seam.dir.x,
          dirZ: pending.seam.dir.z,
        });
      }
    }
    return anyPending;
  }

  function renderFrame(now: number): void {
    rafId = 0;
    if (!lifetime.disposed) flushLeaving();
    if (lifetime.disposed || waitingForRoom || linkingMaterials) return;

    const roomSignal = roomLoadAbort?.signal;
    if (materialsChanged && roomSignal && !roomSignal.aborted) {
      materialsChanged = false;
      renderer.compile(scene, camera);
      const warmBoard = reveal?.phase === "prepare" ? reveal : null;
      const behindDice = openingRoll?.settled;
      if (warmBoard || behindDice || hasPendingPrograms(renderer)) {
        linkingMaterials = true;
        const gl = renderer.getContext();
        const warm = async () => {
          // The hidden board may link now. Wait for queued uploads without
          // blocking the browser on a draw or a synchronous uniform lookup.
          // The reveal pass reflects these programs before the glide starts.
          if (behindDice) {
            if ("fenceSync" in gl) await drainUploads(gl, roomSignal);
            return;
          }
          if (warmBoard) {
            await prepareSurfaces(renderer, scene, [], roomSignal);
            if ("fenceSync" in gl) await drainUploads(gl, roomSignal);
            warmBoard.phase = "ready";
          }
          await preparePrograms(renderer, roomSignal, gl);
        };
        void warm().finally(() => {
          linkingMaterials = false;
          scheduleRender();
        });
        return;
      }
    }

    // Never spend the camera move waiting for a late card shader. Its
    // first visible frame starts after all initial gameplay materials link.
    if (reveal && reveal.phase !== "moving") {
      reveal.phase = "moving";
      // Only anonymous backs enter from another seat's library. Public
      // cards, including command-zone shortcuts, retain their own poses.
      if (glide && !fastMode && !reducedMotion && reveal.onDeal) {
        reveal.backs = [];
        for (const actor of actors.values()) {
          const match = /^(.+):back:(\d+)$/.exec(actor.key);
          if (!match) continue;
          const pile = actors.get(match[1] + ":library");
          if (pile) reveal.backs.push({ actor, pile, slot: Number(match[2]) });
        }
      }
      if (glide) glide = { ...glide, start: now, duration: fastMode ? 300 : 910, logarithmicDistance: true };
    }

    const frameCpuStart = performance.now();
    playmatGlintTime.value = now * 0.001;
    if (animateRims && flameLight) advanceFlame(flameLight.map, now);
    const dt = Math.min(0.05, Math.max(0.001, (now - lastTick) / 1000));
    lastTick = now;
    const dampSpeed = fastMode ? 21 : 10.5;
    const alpha = reducedMotion ? 1 : 1 - Math.exp(-dampSpeed * dt);

    let animating = false;
    let handMoved = false;
    let boardMoved = false;
    let cameraMoved = false;
    if (seatSealsRig?.update(now * 0.001, reducedMotion, dt)) {
      animating = true;
      boardMoved = true;
    }

    if (pendingImpulses.length > 0 && !reducedMotion) {
      for (let i = pendingImpulses.length - 1; i >= 0; i--) {
        const queued = pendingImpulses[i]!;
        queued.delay -= dt;
        if (queued.delay <= 0) {
          triggerCameraImpulse(queued.strength, queued.duration);
          pendingImpulses.splice(i, 1);
        } else {
          animating = true;
        }
      }
    }

    let shakeX = 0;
    let shakeY = 0;
    if (flushPendingImpacts(now)) {
      animating = true;
    }
    if (thumps.length > 0) {
      for (let i = thumps.length - 1; i >= 0; i--) {
        const thump = thumps[i]!;
        const seconds = (now - thump.start) * 0.001;
        if (seconds >= 0.42 || reducedMotion || freeLookEnabled) {
          thumps.splice(i, 1);
          cameraMoved = true;
          continue;
        }
        animating = true;
        if (seconds <= 0) continue;
        // Dip toward the table and lean a touch along the blow.
        const offset = thumpOffset(seconds, thump.strength);
        shakeY -= offset;
        shakeX += offset * 0.3 * thump.dirX;
        cameraMoved = true;
      }
    }
    if (shakeDuration > 0 && shakeAge < shakeDuration && !reducedMotion) {
      shakeAge += dt;
      const u = Math.min(1, shakeAge / shakeDuration);
      const decay = Math.pow(1 - u, 2);
      const freq = 42;
      shakeX += Math.sin(shakeAge * freq) * shakeStrength * decay;
      shakeY += Math.cos(shakeAge * freq * 1.37) * shakeStrength * 0.65 * decay;
      cameraMoved = true;
      if (u < 1) {
        animating = true;
      } else {
        shakeDuration = 0;
        shakeStrength = 0;
      }
    }

    if (openingRoll) {
      if (openingRoll.update(now, reducedMotion, fastMode)) animating = true;
      boardMoved = true;
      if (destination) {
        const pose = openingRoll.camera(destination, activeFovDeg);
        cameraMoved ||= pose !== cameraPose;
        cameraPose = pose;
      }
    }
    if (freeLookEnabled) {
      orbitControls.update();
      cameraMoved = true;
    } else {
      if (glide) {
        cameraPose = sampleGlide(glide, now);
        cameraMoved = true;
        if (cameraPose === glide.to) glide = null;
        else animating = true;
      }
      if (cameraMoved || forceProject) {
        applyCamera(cameraPose, shakeX, shakeY);
        loadedRoom?.setOverheadCutaway(
          !!openingRoll || camera.position.y > 26 || latestState?.tilted === false,
        );
      }
    }

    const draggedKeyNow = latestState?.draggedCard?.key ?? null;
    if (cameraMoved || forceProject) {
      if (!freeLookEnabled) alignRearFaces(cameraPose);
      projectSeats();
      const key = latestState?.hoveredKey;
      if (latestState && key && key !== draggedKeyNow) {
        const actor = actors.get(key);
        const card = lastCardsByKey.get(key);
        if (actor && card?.zone === "hand") {
          applyHandRestPose(actor, card, lastHandIndexByKey.get(key) ?? 0, lastHandCount, latestState, true);
        }
      }
    }
    const hasActiveInspect =
      activeInspection !== null &&
      (actors.has(activeInspection.key) ||
        pileActors.has(activeInspection.key) ||
        stackActors.has(activeInspection.key) ||
        openingActors.has(activeInspection.key) ||
        decisionActors.has(activeInspection.key));
    const hasOpenPile = activePile !== null && pileActors.size > 0;
    const hasOpenOpening = Boolean(activeOpeningHand && !activeOpeningHand.peeking && openingActors.size > 0);
    const hasOpenDecision = Boolean(activeDecisionTray && !activeDecisionTray.peeking && decisionActors.size > 0);
    const targetScrimOpacity =
      hasActiveInspect || hasOpenPile || hasOpenOpening || hasOpenDecision
        ? 0.68
        : 0;
    if (Math.abs(inspectScrimOpacity - targetScrimOpacity) > 0.002) {
      const scrimAlpha = reducedMotion ? 1 : 1 - Math.exp(-(fastMode ? 32 : 18) * dt);
      inspectScrimOpacity = THREE.MathUtils.lerp(
        inspectScrimOpacity,
        targetScrimOpacity,
        scrimAlpha,
      );
      if (Math.abs(inspectScrimOpacity - targetScrimOpacity) <= 0.002) {
        inspectScrimOpacity = targetScrimOpacity;
      } else {
        animating = true;
      }
      inspectScrimMat.uniforms.uOpacity!.value = inspectScrimOpacity;
    }
    inspectScrimMesh.visible = inspectScrimOpacity > 0.002;
    let hasForegroundActivity =
      inspectScrimMesh.visible ||
      pileActors.size > 0 ||
      openingActors.size > 0 ||
      decisionActors.size > 0 ||
      collapsingPileActors.size > 0;

    const boardSpringOmega = fastMode ? 15.0 : 11.2;
    const dragFollowOmega = springOmegaForProfile(CARD_MOTION_PROFILES.dragFollow, fastMode);
    const handLiftOmega = springOmegaForProfile(CARD_MOTION_PROFILES.handLift, fastMode);
    const handReturnOmega = springOmegaForProfile(CARD_MOTION_PROFILES.handReturn, fastMode);
    const inspectEnterOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectEnter, fastMode);
    const inspectReturnOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectReturn, fastMode);
    const pileExpandOmega = springOmegaForProfile(CARD_MOTION_PROFILES.pileExpand, fastMode);
    const pileCollapseOmega = springOmegaForProfile(CARD_MOTION_PROFILES.pileCollapse, fastMode);
    const castingEnterOmega = springOmegaForProfile(CARD_MOTION_PROFILES.releaseToCasting, fastMode);
    const stackCommitOmega = springOmegaForProfile(CARD_MOTION_PROFILES.castingToStack, fastMode);
    const zoneTravelOmega = springOmegaForProfile(CARD_MOTION_PROFILES.zoneTravel, fastMode);

    // Step unified physical drag grip sway springs (exact landing-page physics).
    if (handDragGrip && latestState?.draggedCard && !reducedMotion) {
      const draggedNow = latestState.draggedCard;
      const draggedCard = lastCardsByKey.get(draggedNow.key);
      const halfWidthPx = Math.max(40, (draggedCard?.width ?? 120) * 0.5);
      updateCardDragGrip(
        handDragGrip,
        draggedNow.x,
        draggedNow.y,
        dt,
        halfWidthPx,
        { reducedMotion },
      );
      const draggedActor = actors.get(draggedNow.key);
      if (draggedActor && !draggedActor.inspected) {
        const baseQuat = cardTargetQuaternion("hand", draggedActor.faceDown, 0);
        applyDragGripOrientation(
          draggedActor.targetQuaternion,
          baseQuat,
          handDragGrip,
          Boolean(draggedNow.overPlayZone),
        );
      }
      if (
        handDragGrip.lean.lengthSq() > 1e-6 ||
        handDragGrip.leanVelocity.lengthSq() > 1e-4
      ) {
        animating = true;
      }
    }
    if (openingDragGrip && activeOpeningDrag && !reducedMotion) {
      updateCardDragGrip(
        openingDragGrip,
        activeOpeningDrag.stageX,
        activeOpeningDrag.stageY,
        dt,
        72,
        { reducedMotion },
      );
      const draggedOpenActor = openingActors.get(activeOpeningDrag.key);
      if (draggedOpenActor && !draggedOpenActor.inspected) {
        applyDragGripOrientation(
          draggedOpenActor.targetQuaternion,
          cardTargetQuaternion("hand", false, 0),
          openingDragGrip,
        );
      }
      if (
        openingDragGrip.lean.lengthSq() > 1e-6 ||
        openingDragGrip.leanVelocity.lengthSq() > 1e-4
      ) {
        animating = true;
      }
    }
    if (decisionDragGrip && activeDecisionDrag && !reducedMotion) {
      updateCardDragGrip(
        decisionDragGrip,
        activeDecisionDrag.stageX,
        activeDecisionDrag.stageY,
        dt,
        72,
        { reducedMotion },
      );
      const draggedDecisionActor = decisionActors.get(activeDecisionDrag.key);
      if (draggedDecisionActor && !draggedDecisionActor.inspected) {
        applyDragGripOrientation(
          draggedDecisionActor.targetQuaternion,
          cardTargetQuaternion("hand", draggedDecisionActor.faceDown, 0),
          decisionDragGrip,
        );
      }
      if (
        decisionDragGrip.lean.lengthSq() > 1e-6 ||
        decisionDragGrip.leanVelocity.lengthSq() > 1e-4
      ) {
        animating = true;
      }
    }

    // Keep the hand's scale, rotation and travel together during fast sweeps.
    const handAlpha = reducedMotion ? 1 : 1 - Math.exp(-(fastMode ? 36 : 24) * dt);
    const inspectEnterAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.inspectEnter.stiffnessFactor / (CARD_MOTION_PROFILES.inspectEnter.durationMs / 1000)) * (fastMode ? 1.5 : 0.72) * dt);
    const inspectReturnAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.inspectReturn.stiffnessFactor / (CARD_MOTION_PROFILES.inspectReturn.durationMs / 1000)) * (fastMode ? 1.5 : 0.65) * dt);
    const pileExpandAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.pileExpand.stiffnessFactor / (CARD_MOTION_PROFILES.pileExpand.durationMs / 1000)) * (fastMode ? 1.5 : 0.72) * dt);
    const pileCollapseAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.pileCollapse.stiffnessFactor / (CARD_MOTION_PROFILES.pileCollapse.durationMs / 1000)) * (fastMode ? 1.5 : 0.78) * dt);
    const castingEnterAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.releaseToCasting.stiffnessFactor / (CARD_MOTION_PROFILES.releaseToCasting.durationMs / 1000)) * (fastMode ? 1.5 : 0.74) * dt);
    const stackCommitAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.castingToStack.stiffnessFactor / (CARD_MOTION_PROFILES.castingToStack.durationMs / 1000)) * (fastMode ? 1.5 : 0.74) * dt);
    const tapQuatAlpha = reducedMotion
      ? 1
      : 1 - Math.exp(-(CARD_MOTION_PROFILES.tapUntap.stiffnessFactor / (CARD_MOTION_PROFILES.tapUntap.durationMs / 1000)) * (fastMode ? 1.5 : 0.7) * dt);
    const bfHoverAlpha = reducedMotion ? 1 : 1 - Math.exp(-(fastMode ? 34 : 21) * dt);
    for (const actor of actors.values()) {
      const isActivelyDragged = draggedKeyNow === actor.key;
      const isInspecting = actor.inspected && activeInspection?.key === actor.key;
      if (
        actor.emergeDelaySec &&
        actor.emergeDelaySec > 0 &&
        !reducedMotion &&
        !isInspecting &&
        !isActivelyDragged
      ) {
        actor.emergeDelaySec = Math.max(0, actor.emergeDelaySec - dt);
        if (actor.emergeDelaySec === 0 && actor.travelLifecycle) {
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: actor.visualId ?? actor.key,
            actorInstanceId: actor.actorInstanceId,
            reason: actor.travelLifecycle.reason,
            fromSpace: actor.travelLifecycle.fromSpace,
            toSpace: actor.travelLifecycle.toSpace,
            progress: 0,
            batchId: actor.travelLifecycle.batchId,
            category: actor.travelLifecycle.category,
            meta: actor.travelLifecycle.meta,
          });
        }
        animating = true;
        continue;
      }
      const inHand = actor.group.parent === handGroup && !isActivelyDragged && !isInspecting;
      const isHandActor = actor.group.parent === handGroup;
      if (isInspecting) hasForegroundActivity = true;

      if (isInspecting && activeInspection && latestState) {
        const card = lastCardsByKey.get(actor.key);
        if (card) {
          const desiredFlip = actor.flipTarget ? 1 : 0;
          if (Math.abs(actor.flipProgress - desiredFlip) > 1e-4) {
            if (reducedMotion) {
              actor.flipProgress = desiredFlip;
            } else {
              const step = dt / (fastMode ? 0.14 : 0.24);
              actor.flipProgress =
                desiredFlip > actor.flipProgress
                  ? Math.min(1, actor.flipProgress + step)
                  : Math.max(0, actor.flipProgress - step);
              animating = true;
            }
          }
          const liveInspectEffect = !reducedMotion && actorHasLiveInspectEffect(actor);
          applyForegroundInspectPose(
            actor,
            card,
            activeInspection,
            latestState,
            liveInspectEffect ? now * 0.001 : 0,
          );
          if (liveInspectEffect) {
            animating = true;
          }
        }
      }

      let actorMoved = false;
      let poseAlpha = isInspecting
        ? inspectEnterAlpha
        : actor.inspectReturning
          ? inspectReturnAlpha
          : inHand
            ? handAlpha
            : actor.zone === "battlefield" && actor.raised
              ? bfHoverAlpha
              : alpha;
      let quatAlpha = actor.tapping ? tapQuatAlpha : poseAlpha;
      if (inHand && !actor.inspectReturning && !reducedMotion && actor.hoverAge < HAND_LIFT_SECONDS) {
        const step = Math.min(dt, actor.hoverAge === 0 ? 1 / 60 : 1 / 30);
        poseAlpha = handLiftAlpha(actor.hoverAge, step, actor.raised, fastMode);
        quatAlpha = poseAlpha;
        actor.hoverAge += step;
      } else if (isActivelyDragged && !reducedMotion) {
        poseAlpha = 1 - Math.exp(-48 * dt);
        quatAlpha = poseAlpha;
      }
      const strike = actor.strike;
      const recoil = actor.recoil;
      if (strike && actor.zone === "battlefield" && !reducedMotion && actor.group.visible) {
        // The real lit card mesh flies the whole strike: no stand-in quad.
        // Clamp per-frame progression so a single slow/software-rendered frame
        // never teleports the entire combat strike invisibly past contact.
        const seconds = advanceStrikeSeconds(strike, now);
        const pose = strikePose(seconds, strike.profile, {
          distance: strike.distance / strike.unit,
          halfAlong: strike.halfAlong,
        });
        actor.posVel.set(0, 0, 0);
        if (pose.done) {
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.strike = undefined;
          lifecycleBus.emitQuick({
            phase: "settle",
            visualId: actor.visualId ?? actor.key,
            actorInstanceId: actor.actorInstanceId,
            reason: "combat-strike",
            fromSpace: "world",
            toSpace: "world",
            progress: 1,
            category: "combat",
          });
        } else {
          placeStrikeActor(actor, strike, pose.along, pose.lift, pose.pitch);
          animating = true;
        }
        actorMoved = true;
      } else if (recoil && actor.zone === "battlefield" && !reducedMotion && actor.group.visible) {
        const seconds = advanceRecoilSeconds(recoil, now);
        const pose = recoilPose(seconds, recoil.profile, recoil.halfAlong);
        actor.posVel.set(0, 0, 0);
        if (pose.done) {
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.recoil = undefined;
        } else {
          placeStrikeActor(actor, recoil, pose.push, pose.lift, pose.pitch);
          animating = true;
        }
        actorMoved = true;
      } else {
        // Unified critically-damped spring integration preserving `actor.posVel`
        // across space reparenting, mid-lift reversals, hover sweeps, and drag releases.
        const posOmega = isActivelyDragged
          ? dragFollowOmega
          : isInspecting
            ? inspectEnterOmega
            : actor.inspectReturning
              ? inspectReturnOmega
              : inHand
                ? actor.raised
                  ? handLiftOmega
                  : handReturnOmega
                : actor.zone === "battlefield" && actor.raised
                  ? handLiftOmega
                  : actor.motionMode === "zoneTravel" ||
                      actor.motionMode === "stackToDestination"
                    ? zoneTravelOmega
                    : boardSpringOmega;
        const stepResult = stepCriticallyDampedSpringVec3(
          actor.group.position,
          actor.targetPosition,
          actor.posVel,
          posOmega,
          dt,
          { snap: reducedMotion },
        );
        if (stepResult.moved) actorMoved = true;
        if (!stepResult.settled) animating = true;
      }

      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, quatAlpha);
        animating = true;
        actorMoved = true;
      } else {
        if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
          actor.group.quaternion.copy(actor.targetQuaternion);
          actorMoved = true;
        }
        if (actor.tapping) {
          actor.tapping = false;
          if (actor.tappingReason) {
            const tapReason = actor.tappingReason;
            actor.tappingReason = undefined;
            lifecycleBus.emitQuick({
              phase: "settle",
              visualId: actor.visualId ?? actor.key,
              actorInstanceId: actor.actorInstanceId,
              reason: tapReason,
              fromSpace: "world",
              toSpace: "world",
              progress: 1,
              category: "battlefield-state",
              meta: {
                key: actor.key,
                worldPos: { x: actor.targetPosition.x, z: actor.targetPosition.z },
              },
            });
          }
        }
      }

      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(
          actor.currentScale,
          actor.targetScale,
          poseAlpha,
        );
        applyCardScale(actor);
        animating = true;
        actorMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        actorMoved = true;
      }

      if (
        actor.inspectReturning &&
        actor.group.position.distanceToSquared(actor.targetPosition) <= 1e-5 &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.001 &&
        Math.abs(actor.targetScale - actor.currentScale) <= 0.0005
      ) {
        actor.inspectReturning = false;
        const pileCard = pileCardsByKey.get(actor.key);
        if (pileCard && syncPileActorInspectFaces(actor, pileCard)) {
          materialsChanged = true;
          rebuildLayers();
        }
      }

      if (actor.travelLifecycle) {
        const tl = actor.travelLifecycle;
        const remainingDist = actor.group.position.distanceTo(actor.targetPosition);
        const progress = Math.max(
          0,
          Math.min(1, 1 - remainingDist / Math.max(0.01, tl.totalDistance)),
        );
        const travelQuarter = Math.floor(progress * 4);
        const buildStepMeta = (): MovementLifecycleMetadata | undefined => {
          const livePos =
            tl.toSpace === "world"
              ? { x: actor.targetPosition.x, z: actor.targetPosition.z }
              : tl.meta?.worldPos;
          return tl.meta || livePos ? { ...tl.meta, worldPos: livePos } : undefined;
        };
        if (travelQuarter > (tl.lastTravelQuarter ?? 0) && progress < 0.88) {
          tl.lastTravelQuarter = travelQuarter;
          lifecycleBus.emitQuick({
            phase: "travel",
            visualId: actor.visualId ?? actor.key,
            actorInstanceId: actor.actorInstanceId,
            reason: tl.reason,
            fromSpace: tl.fromSpace,
            toSpace: tl.toSpace,
            progress,
            batchId: tl.batchId,
            category: tl.category,
            meta: buildStepMeta(),
          });
        }
        if (!tl.impactEmitted && progress >= 0.88) {
          tl.impactEmitted = true;
          lifecycleBus.emitQuick({
            phase: "impact",
            visualId: actor.visualId ?? actor.key,
            actorInstanceId: actor.actorInstanceId,
            reason: tl.reason,
            fromSpace: tl.fromSpace,
            toSpace: tl.toSpace,
            progress,
            batchId: tl.batchId,
            category: tl.category,
            meta: buildStepMeta(),
          });
        }
        const travelSettled =
          remainingDist <= 2e-3 &&
          actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.004 &&
          Math.abs(actor.targetScale - actor.currentScale) <= 0.002;
        if (travelSettled) {
          const wasFlipFaceUp = Boolean(tl.flipFaceUp);
          actor.travelLifecycle = undefined;
          actor.motionMode = "normal";
          if (
            wasFlipFaceUp &&
            !actor.faceDown &&
            !actor.inspected &&
            actor.backLayer?.visible
          ) {
            actor.backLayer.visible = false;
            if (actor.backingLayer) actor.backingLayer.visible = false;
            materialsChanged = true;
            rebuildLayers();
          }
          lifecycleBus.emitQuick({
            phase: "settle",
            visualId: actor.visualId ?? actor.key,
            actorInstanceId: actor.actorInstanceId,
            reason: tl.reason,
            fromSpace: tl.fromSpace,
            toSpace: tl.toSpace,
            progress: 1,
            batchId: tl.batchId,
            category: tl.category,
            meta: buildStepMeta(),
          });
        }
      }

      if (actorMoved) {
        if (isInspecting) hasForegroundActivity = true;
        else if (isHandActor) handMoved = true;
        else boardMoved = true;
      }
    }

    // Step active physical 3D pile fan actors (graveyard, exile, library).
    for (const actor of pileActors.values()) {
      const isInspecting = actor.inspected && activeInspection?.key === actor.key;
      if (actor.emergeDelaySec && actor.emergeDelaySec > 0 && !reducedMotion && !isInspecting) {
        actor.emergeDelaySec = Math.max(0, actor.emergeDelaySec - dt);
        animating = true;
        hasForegroundActivity = true;
        continue;
      }
      if (isInspecting && activeInspection && latestState) {
        const pileCard = pileCardsByKey.get(actor.key);
        if (pileCard) {
          const desiredFlip = actor.flipTarget ? 1 : 0;
          if (Math.abs(actor.flipProgress - desiredFlip) > 1e-4) {
            if (reducedMotion) {
              actor.flipProgress = desiredFlip;
            } else {
              const stepFlip = dt / (fastMode ? 0.14 : 0.24);
              actor.flipProgress =
                desiredFlip > actor.flipProgress
                  ? Math.min(1, actor.flipProgress + stepFlip)
                  : Math.max(0, actor.flipProgress - stepFlip);
              animating = true;
            }
          }
          const livePileEffect = !reducedMotion && actorHasLiveInspectEffect(actor);
          applyPileInspectPose(
            actor,
            pileCard,
            activeInspection,
            latestState,
            livePileEffect ? now * 0.001 : 0,
          );
          if (livePileEffect) animating = true;
        }
      }
      const pAlpha = isInspecting
        ? inspectEnterAlpha
        : actor.inspectReturning
          ? inspectReturnAlpha
          : pileExpandAlpha;
      const pOmega = isInspecting
        ? inspectEnterOmega
        : actor.inspectReturning
          ? inspectReturnOmega
          : pileExpandOmega;
      let pileActorMoved = false;
      const pileSpring = stepCriticallyDampedSpringVec3(
        actor.group.position,
        actor.targetPosition,
        actor.posVel,
        pOmega,
        dt,
        { snap: reducedMotion },
      );
      if (pileSpring.moved) pileActorMoved = true;
      if (!pileSpring.settled) animating = true;
      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, pAlpha);
        animating = true;
        pileActorMoved = true;
      } else if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
        actor.group.quaternion.copy(actor.targetQuaternion);
        pileActorMoved = true;
      }
      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(
          actor.currentScale,
          actor.targetScale,
          pAlpha,
        );
        applyCardScale(actor);
        animating = true;
        pileActorMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        pileActorMoved = true;
      }
      if (
        actor.inspectReturning &&
        actor.group.position.distanceToSquared(actor.targetPosition) <= 1e-5 &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.001 &&
        Math.abs(actor.targetScale - actor.currentScale) <= 0.0005
      ) {
        actor.inspectReturning = false;
        const pileCard = pileCardsByKey.get(actor.key);
        if (pileCard && syncPileActorInspectFaces(actor, pileCard)) {
          materialsChanged = true;
          rebuildLayers();
        }
      }
      if (pileActorMoved) hasForegroundActivity = true;
    }

    // Step active physical 3D Casting actor (continuous release/inspect -> Casting glide).
    if (castingActor) {
      let castMoved = false;
      const castSpring = stepCriticallyDampedSpringVec3(
        castingActor.group.position,
        castingActor.targetPosition,
        castingActor.posVel,
        castingEnterOmega,
        dt,
        { snap: reducedMotion },
      );
      if (castSpring.moved) castMoved = true;
      if (!castSpring.settled) animating = true;
      if (castingActor.group.quaternion.angleTo(castingActor.targetQuaternion) > 0.001) {
        castingActor.group.quaternion.slerp(castingActor.targetQuaternion, castingEnterAlpha);
        animating = true;
        castMoved = true;
      } else if (!castingActor.group.quaternion.equals(castingActor.targetQuaternion)) {
        castingActor.group.quaternion.copy(castingActor.targetQuaternion);
        castMoved = true;
      }
      if (Math.abs(castingActor.targetScale - castingActor.currentScale) > 0.0005) {
        castingActor.currentScale = THREE.MathUtils.lerp(
          castingActor.currentScale,
          castingActor.targetScale,
          castingEnterAlpha,
        );
        applyCardScale(castingActor);
        animating = true;
        castMoved = true;
      } else if (castingActor.currentScale !== castingActor.targetScale) {
        castingActor.currentScale = castingActor.targetScale;
        applyCardScale(castingActor);
        castMoved = true;
      }
      if (castMoved) hasForegroundActivity = true;
    }

    // Step active physical 3D Stack actors (Casting -> Stack glide, hover lift,
    // stack slot repositioning, and Foreground inspection with live tilt & DFC flip).
    for (const actor of stackActors.values()) {
      const isInspecting = actor.inspected && activeInspection?.key === actor.key;
      if (isInspecting && activeInspection && latestState) {
        const stackItem = stackItemsByHandle.get(actor.key);
        if (stackItem) {
          const desiredFlip = actor.flipTarget ? 1 : 0;
          if (Math.abs(actor.flipProgress - desiredFlip) > 1e-4) {
            if (reducedMotion) {
              actor.flipProgress = desiredFlip;
            } else {
              const stepFlip = dt / (fastMode ? 0.14 : 0.24);
              actor.flipProgress =
                desiredFlip > actor.flipProgress
                  ? Math.min(1, actor.flipProgress + stepFlip)
                  : Math.max(0, actor.flipProgress - stepFlip);
              animating = true;
            }
          }
          const liveStackEffect = !reducedMotion && actorHasLiveInspectEffect(actor);
          applyStackInspectPose(
            actor,
            stackItem,
            activeInspection,
            latestState,
            liveStackEffect ? now * 0.001 : 0,
          );
          if (liveStackEffect) animating = true;
        }
      }
      const sAlpha = isInspecting
        ? inspectEnterAlpha
        : actor.inspectReturning
          ? inspectReturnAlpha
          : stackCommitAlpha;
      const sOmega = isInspecting
        ? inspectEnterOmega
        : actor.inspectReturning
          ? inspectReturnOmega
          : stackCommitOmega;
      let stackActorMoved = false;
      const stackSpring = stepCriticallyDampedSpringVec3(
        actor.group.position,
        actor.targetPosition,
        actor.posVel,
        sOmega,
        dt,
        { snap: reducedMotion },
      );
      if (stackSpring.moved) stackActorMoved = true;
      if (!stackSpring.settled) animating = true;
      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, sAlpha);
        animating = true;
        stackActorMoved = true;
      } else if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
        actor.group.quaternion.copy(actor.targetQuaternion);
        stackActorMoved = true;
      }
      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(
          actor.currentScale,
          actor.targetScale,
          sAlpha,
        );
        applyCardScale(actor);
        animating = true;
        stackActorMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        stackActorMoved = true;
      }
      if (
        actor.inspectReturning &&
        actor.group.position.distanceToSquared(actor.targetPosition) <= 1e-5 &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.001 &&
        Math.abs(actor.targetScale - actor.currentScale) <= 0.0005
      ) {
        actor.inspectReturning = false;
        const stackItem = stackItemsByHandle.get(actor.key);
        if (stackItem && syncStackActorInspectFaces(actor, stackItem)) {
          materialsChanged = true;
          rebuildLayers();
        }
      }
      if (stackActorMoved || isInspecting) hasForegroundActivity = true;
    }

    // Step collapsing pile actors back into their actual tabletop board pile,
    // deterministically disposing them once converged (zero leaked actors/materials).
    if (collapsingPileActors.size > 0) {
      let collapseFinishedAny = false;
      for (const [key, entry] of collapsingPileActors) {
        const { actor, startedAtMs } = entry;
        const elapsedMs = now - startedAtMs;
        if (reducedMotion || elapsedMs >= 320) {
          collapsingPileActors.delete(key);
          disposeActor(actor);
          collapseFinishedAny = true;
          continue;
        }
        const collapseSpring = stepCriticallyDampedSpringVec3(
          actor.group.position,
          actor.targetPosition,
          actor.posVel,
          pileCollapseOmega,
          dt,
          { snap: reducedMotion },
        );
        actor.group.quaternion.slerp(actor.targetQuaternion, pileCollapseAlpha);
        actor.currentScale = THREE.MathUtils.lerp(
          actor.currentScale,
          actor.targetScale,
          pileCollapseAlpha,
        );
        applyCardScale(actor);
        hasForegroundActivity = true;
        const settled =
          collapseSpring.settled &&
          actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.03 &&
          Math.abs(actor.targetScale - actor.currentScale) <= 0.005;
        if (settled) {
          collapsingPileActors.delete(key);
          disposeActor(actor);
          collapseFinishedAny = true;
        } else {
          animating = true;
        }
      }
      if (collapseFinishedAny) {
        syncOriginBoardPileVisibility();
        materialsChanged = true;
        rebuildLayers();
        boardShadowCheckNeeded = true;
        forceProject = true;
      }
    }

    // Step physical 3D Opening Hand actors (Foreground deal/keep/mulligan/inspect).
    for (const actor of openingActors.values()) {
      const isInspecting = actor.inspected && activeInspection?.key === actor.key;
      if (actor.emergeDelaySec && actor.emergeDelaySec > 0 && !reducedMotion && !isInspecting) {
        actor.emergeDelaySec = Math.max(0, actor.emergeDelaySec - dt);
        animating = true;
        hasForegroundActivity = true;
        continue;
      }
      if (isInspecting && activeInspection && latestState) {
        const oCard = openingCardsByKey.get(actor.key);
        if (oCard) {
          const desiredFlip = actor.flipTarget ? 1 : 0;
          if (Math.abs(actor.flipProgress - desiredFlip) > 1e-4) {
            if (reducedMotion) {
              actor.flipProgress = desiredFlip;
            } else {
              const stepFlip = dt / (fastMode ? 0.14 : 0.24);
              actor.flipProgress =
                desiredFlip > actor.flipProgress
                  ? Math.min(1, actor.flipProgress + stepFlip)
                  : Math.max(0, actor.flipProgress - stepFlip);
              animating = true;
            }
          }
          const liveOpenEffect = !reducedMotion && actorHasLiveInspectEffect(actor);
          applyOpeningInspectPose(
            actor,
            oCard,
            activeInspection,
            latestState,
            liveOpenEffect ? now * 0.001 : 0,
          );
          if (liveOpenEffect) animating = true;
        }
      }
      const oAlpha = isInspecting
        ? inspectEnterAlpha
        : actor.inspectReturning
          ? inspectReturnAlpha
          : activeOpeningDrag?.key === actor.key
            ? (reducedMotion ? 1 : 1 - Math.exp(-48 * dt))
            : pileExpandAlpha;
      const oOmega = isInspecting
        ? inspectEnterOmega
        : actor.inspectReturning
          ? inspectReturnOmega
          : activeOpeningDrag?.key === actor.key
            ? dragFollowOmega
            : pileExpandOmega;
      let oMoved = false;
      const openSpring = stepCriticallyDampedSpringVec3(
        actor.group.position,
        actor.targetPosition,
        actor.posVel,
        oOmega,
        dt,
        { snap: reducedMotion },
      );
      if (openSpring.moved) oMoved = true;
      if (!openSpring.settled) animating = true;
      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, oAlpha);
        animating = true;
        oMoved = true;
      } else if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
        actor.group.quaternion.copy(actor.targetQuaternion);
        oMoved = true;
      }
      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(actor.currentScale, actor.targetScale, oAlpha);
        applyCardScale(actor);
        animating = true;
        oMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        oMoved = true;
      }
      if (
        actor.inspectReturning &&
        actor.group.position.distanceToSquared(actor.targetPosition) <= 1e-5 &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.001 &&
        Math.abs(actor.targetScale - actor.currentScale) <= 0.0005
      ) {
        actor.inspectReturning = false;
        const oCard = openingCardsByKey.get(actor.key);
        if (oCard && syncStackActorInspectFaces(actor, oCard)) {
          materialsChanged = true;
          rebuildLayers();
        }
      }
      if (
        !isInspecting &&
        !actor.inspectReturning &&
        actor.backLayer?.visible &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.01
      ) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        materialsChanged = true;
        rebuildLayers();
      }
      if (oMoved || isInspecting) hasForegroundActivity = true;
    }

    // Step physical 3D Decision Tray actors (Scry, Surveil, Ordering, Search, Partition).
    for (const actor of decisionActors.values()) {
      const isInspecting = actor.inspected && activeInspection?.key === actor.key;
      if (actor.emergeDelaySec && actor.emergeDelaySec > 0 && !reducedMotion && !isInspecting) {
        actor.emergeDelaySec = Math.max(0, actor.emergeDelaySec - dt);
        animating = true;
        hasForegroundActivity = true;
        continue;
      }
      if (isInspecting && activeInspection && latestState) {
        const dCard = decisionCardsByKey.get(actor.key);
        if (dCard && !dCard.faceDown) {
          const desiredFlip = actor.flipTarget ? 1 : 0;
          if (Math.abs(actor.flipProgress - desiredFlip) > 1e-4) {
            if (reducedMotion) {
              actor.flipProgress = desiredFlip;
            } else {
              const stepFlip = dt / (fastMode ? 0.14 : 0.24);
              actor.flipProgress =
                desiredFlip > actor.flipProgress
                  ? Math.min(1, actor.flipProgress + stepFlip)
                  : Math.max(0, actor.flipProgress - stepFlip);
              animating = true;
            }
          }
          const liveDecisionEffect = !reducedMotion && actorHasLiveInspectEffect(actor);
          applyDecisionInspectPose(
            actor,
            dCard,
            activeInspection,
            latestState,
            liveDecisionEffect ? now * 0.001 : 0,
          );
          if (liveDecisionEffect) animating = true;
        }
      }
      const dAlpha = isInspecting
        ? inspectEnterAlpha
        : actor.inspectReturning
          ? inspectReturnAlpha
          : activeDecisionDrag?.key === actor.key
            ? (reducedMotion ? 1 : 1 - Math.exp(-48 * dt))
            : pileExpandAlpha;
      const dOmega = isInspecting
        ? inspectEnterOmega
        : actor.inspectReturning
          ? inspectReturnOmega
          : activeDecisionDrag?.key === actor.key
            ? dragFollowOmega
            : pileExpandOmega;
      let dMoved = false;
      const decisionSpring = stepCriticallyDampedSpringVec3(
        actor.group.position,
        actor.targetPosition,
        actor.posVel,
        dOmega,
        dt,
        { snap: reducedMotion },
      );
      if (decisionSpring.moved) dMoved = true;
      if (!decisionSpring.settled) animating = true;
      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, dAlpha);
        animating = true;
        dMoved = true;
      } else if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
        actor.group.quaternion.copy(actor.targetQuaternion);
        dMoved = true;
      }
      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(actor.currentScale, actor.targetScale, dAlpha);
        applyCardScale(actor);
        animating = true;
        dMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        applyCardScale(actor);
        dMoved = true;
      }
      if (
        actor.inspectReturning &&
        actor.group.position.distanceToSquared(actor.targetPosition) <= 1e-5 &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.001 &&
        Math.abs(actor.targetScale - actor.currentScale) <= 0.0005
      ) {
        actor.inspectReturning = false;
        const dCard = decisionCardsByKey.get(actor.key);
        if (dCard && !dCard.faceDown && syncStackActorInspectFaces(actor, dCard)) {
          materialsChanged = true;
          rebuildLayers();
        }
      }
      if (
        !isInspecting &&
        !actor.inspectReturning &&
        !actor.faceDown &&
        actor.backLayer?.visible &&
        actor.group.quaternion.angleTo(actor.targetQuaternion) <= 0.01
      ) {
        actor.backLayer.visible = false;
        if (actor.backingLayer) actor.backingLayer.visible = false;
        materialsChanged = true;
        rebuildLayers();
      }
      if (dMoved || isInspecting) hasForegroundActivity = true;
    }

    // Step transient authoritative zone-travel actors (instant/sorcery resolve to
    // graveyard, countered/exiled spells, discard, mill, tuck to library, copy-cease,
    // Mutate/Meld merge-consume, mulligan return to library) and dispose cleanly on settle.
    if (transientTravelActors.size > 0) {
      let travelDisposedAny = false;
      let travelLayersDirty = false;
      for (const [id, entry] of transientTravelActors) {
        if (entry.waitForTravelId && transientTravelActors.has(entry.waitForTravelId)) {
          animating = true;
          continue;
        }
        if (entry.delayRemainingSec > 0) {
          entry.delayRemainingSec = Math.max(0, entry.delayRemainingSec - dt);
          animating = true;
          continue;
        }
        if (!entry.pickupEmitted) {
          entry.pickupEmitted = true;
          if (!entry.actor.group.visible) {
            entry.actor.group.visible = true;
            travelLayersDirty = true;
          }
          lifecycleBus.emitQuick({
            phase: "pickup",
            visualId: entry.visualId,
            actorInstanceId: entry.actor.actorInstanceId,
            reason: entry.reason,
            fromSpace: entry.fromSpace,
            toSpace: entry.toSpace,
            progress: 0,
            batchId: entry.batchId,
            category: entry.category,
            meta: {
              ...entry.meta,
              worldPos: { x: entry.fromPos.x, z: entry.fromPos.z },
            },
          });
        }
        if (!entry.leftEmitted) {
          entry.leftEmitted = true;
          lifecycleBus.emitQuick({
            phase: "leave",
            visualId: entry.visualId,
            actorInstanceId: entry.actor.actorInstanceId,
            reason: entry.reason,
            fromSpace: entry.fromSpace,
            toSpace: entry.toSpace,
            progress: 0,
            batchId: entry.batchId,
            category: entry.category,
            meta: {
              ...entry.meta,
              worldPos: { x: entry.fromPos.x, z: entry.fromPos.z },
            },
          });
        }
        entry.elapsedSec += dt;
        const u = Math.min(1, entry.elapsedSec / entry.durationSec);
        const eased = u < 0.5 ? 2 * u * u : 1 - ((-2 * u + 2) ** 2) / 2;
        entry.actor.group.position.lerpVectors(entry.fromPos, entry.toPos, eased);
        if (entry.arcHeight > 0) {
          entry.actor.group.position.y += entry.arcHeight * Math.sin(Math.PI * u);
        }
        entry.actor.group.quaternion.slerpQuaternions(entry.fromQuat, entry.toQuat, eased);
        if (entry.flipFaceDown || entry.flipFaceUp) {
          const flipAngle = Math.PI * eased;
          if (entry.flipFaceDown && u > 0.5) {
            entry.actor.faceDown = true;
            if (entry.actor.faceMesh.visible) {
              entry.actor.faceMesh.visible = false;
              if (entry.actor.frontFilmLayer) entry.actor.frontFilmLayer.visible = false;
              if (entry.actor.backLayer) entry.actor.backLayer.visible = true;
              if (entry.actor.backingLayer) entry.actor.backingLayer.visible = true;
              travelLayersDirty = true;
            }
          }
          if (entry.flipFaceUp && u > 0.5) {
            entry.actor.faceDown = false;
            if (!entry.actor.faceMesh.visible) {
              entry.actor.faceMesh.visible = true;
              if (entry.actor.frontFilmLayer) entry.actor.frontFilmLayer.visible = true;
              travelLayersDirty = true;
            }
          }
          _bfTiltQuat.setFromAxisAngle(AXIS_Y, flipAngle * 0.25 * (1 - eased));
          entry.actor.group.quaternion.multiply(_bfTiltQuat);
        }
        entry.actor.currentScale = THREE.MathUtils.lerp(entry.fromScale, entry.toScale, eased);
        applyCardScale(entry.actor);
        if (entry.actor.currentSpace === "foreground") {
          hasForegroundActivity = true;
        } else {
          boardMoved = true;
        }

        const quarter = Math.floor(u * 4);
        const destWorldPos = { x: entry.toPos.x, z: entry.toPos.z };
        if (quarter > entry.lastTravelQuarter && u < 0.88) {
          entry.lastTravelQuarter = quarter;
          lifecycleBus.emitQuick({
            phase: "travel",
            visualId: entry.visualId,
            actorInstanceId: entry.actor.actorInstanceId,
            reason: entry.reason,
            fromSpace: entry.fromSpace,
            toSpace: entry.toSpace,
            progress: u,
            batchId: entry.batchId,
            category: entry.category,
            meta: {
              ...entry.meta,
              worldPos: { x: entry.actor.group.position.x, z: entry.actor.group.position.z },
            },
          });
        }

        if (!entry.impactEmitted && u >= 0.88) {
          entry.impactEmitted = true;
          lifecycleBus.emitQuick({
            phase: "impact",
            visualId: entry.visualId,
            actorInstanceId: entry.actor.actorInstanceId,
            reason: entry.reason,
            fromSpace: entry.fromSpace,
            toSpace: entry.toSpace,
            progress: u,
            batchId: entry.batchId,
            category: entry.category,
            meta: {
              ...entry.meta,
              worldPos: destWorldPos,
            },
          });
        }

        if (u >= 1) {
          transientTravelActors.delete(id);
          lifecycleBus.emitQuick({
            phase: "settle",
            visualId: entry.visualId,
            actorInstanceId: entry.actor.actorInstanceId,
            reason: entry.reason,
            fromSpace: entry.fromSpace,
            toSpace: entry.toSpace,
            progress: 1,
            batchId: entry.batchId,
            category: entry.category,
            meta: {
              ...entry.meta,
              worldPos: destWorldPos,
            },
          });
          disposeActor(entry.actor);
          travelDisposedAny = true;
        } else {
          animating = true;
        }
      }
      if (travelDisposedAny || travelLayersDirty) {
        materialsChanged = true;
        rebuildLayers();
        if (travelDisposedAny) boardShadowCheckNeeded = true;
      }
    }

    if (pendingCastingHandoff) {
      if (now >= pendingCastingHandoff.expiresAtMs) {
        if (flushPendingCastingHandoff()) {
          materialsChanged = true;
          rebuildLayers();
        }
      } else {
        animating = true;
      }
    }
    if (pendingHandHandoffs.size > 0) {
      let flushedAnyHand = false;
      for (const [hKey, entry] of pendingHandHandoffs) {
        if (now >= entry.expiresAtMs) {
          pendingHandHandoffs.delete(hKey);
          disposeActor(entry.actor);
          flushedAnyHand = true;
        } else {
          animating = true;
        }
      }
      if (flushedAnyHand) {
        materialsChanged = true;
        rebuildLayers();
      }
    }

    // Step physical 3D library shuffle pulses (riffle sway on shuffle / mulligan).
    if (libraryShufflePulses.size > 0) {
      for (const [libKey, pulse] of libraryShufflePulses) {
        const libActor = actors.get(libKey);
        const elapsed = now - pulse.startedAtMs;
        if (!libActor || reducedMotion || elapsed >= pulse.durationMs) {
          libraryShufflePulses.delete(libKey);
          if (libActor) {
            libActor.group.position.copy(libActor.targetPosition);
            libActor.group.quaternion.copy(libActor.targetQuaternion);
            lifecycleBus.emitQuick({
              phase: "settle",
              visualId: libKey,
              actorInstanceId: libActor.actorInstanceId,
              reason: "shuffle",
              fromSpace: "world",
              toSpace: "world",
              progress: 1,
              category: "hidden",
            });
          }
          continue;
        }
        animating = true;
        if (elapsed < 0) continue;
        const u = elapsed / pulse.durationMs;
        // Two-beat physical deck riffle: brief packet lift + lateral cut sway + crisp settle.
        const envelope = Math.sin(Math.PI * u);
        const beat = Math.sin(Math.PI * Math.min(1, u * 2)) * (u < 0.5 ? 1 : 0.72);
        const riffle = Math.sin(u * Math.PI * 6) * envelope;
        libActor.group.position.set(
          libActor.targetPosition.x + riffle * 0.14,
          libActor.targetPosition.y + Math.abs(beat) * 0.22 + Math.abs(riffle) * 0.08,
          libActor.targetPosition.z + Math.cos(u * Math.PI * 4) * envelope * 0.05,
        );
        _bfTiltQuat.setFromAxisAngle(AXIS_Z, riffle * 0.095);
        libActor.group.quaternion.copy(libActor.targetQuaternion).multiply(_bfTiltQuat);
        boardMoved = true;
      }
    }

    if (vfx.hasActive) {
      vfx.step(dt);
      if (vfx.hasActive) animating = true;
    }

    if (heldDepartures.length > 0) {
      for (let i = heldDepartures.length - 1; i >= 0; i--) {
        stepHeldCombat(heldDepartures[i]!.actor, now);
      }
      // Flush any impacts triggered on this exact contact frame before checking
      // departure gates so death never begins before impact fires.
      if (flushPendingImpacts(now)) {
        animating = true;
      }
      for (let i = heldDepartures.length - 1; i >= 0; i--) {
        const held = heldDepartures[i]!;
        if (now >= held.at && !combatBlocksDeparture(held.actor)) {
          heldDepartures.splice(i, 1);
          beginDeparture(held, now);
        }
      }
      animating = true;
      boardMoved = true;
    } else if (pendingImpacts.length > 0) {
      if (flushPendingImpacts(now)) {
        animating = true;
      }
    }
    if (departures.hasActive) {
      departures.step(now, dt);
      animating = true;
      boardMoved = true;
    }

    collectorLight.uTime.value = reducedMotion ? 0 : now * 0.001;
    companions.update(now * 0.001, reducedMotion);
    const animateRoom = !reducedMotion && activeProfile.vfxEnabled;
    for (const [key, marker] of exileMarkers) {
      marker.material.uniforms.hover!.value = key === latestState?.hoveredKey ? 1 : 0;
    }
    loadedRoom?.effects?.beginFrame(animateRoom ? Math.max(0, now - roomStartedAt) * 0.001 : 0);
    if (reveal) {
      const progress = glide && !freeLookEnabled ? (now - glide.start) / glide.duration : 1;
      if (progress >= 0.68 && reveal.onDeal) {
        reveal.onDeal();
        reveal.onDeal = undefined;
      }
      for (const { actor, pile, slot } of reveal.backs ?? []) {
        const start = 0.43 + Math.min(slot, 6) * 0.046;
        const u = THREE.MathUtils.smoothstep(progress, start, start + 0.29);
        actor.group.position.lerpVectors(pile.targetPosition, actor.targetPosition, u);
        actor.group.position.y += (1 - u) * (0.12 + slot * 0.012) + 1.7 * Math.sin(Math.PI * u);
        actor.group.quaternion.slerpQuaternions(pile.targetQuaternion, actor.targetQuaternion, u);
        actor.posVel.set(0, 0, 0);
      }
      if (reveal.roll) {
        for (const mat of matPoses) {
          const entry = seatPlaymats.get(mat.seatId);
          if (entry) entry.group.position.z = reveal.roll.matZ(mat.cz, mat.mh, progress);
        }
        diceSets.arrive(progress);
      }
      handGroup.position.y = THREE.MathUtils.smoothstep(progress, 0.5, 1) - 1;
      boardMoved = true;
    }
    if (planar?.step(now / 1000, dt)) boardMoved = animating = true;
    if (diceSets.update(now, reducedMotion)) {
      boardMoved = animating = true;
    }
    if (tabletopProps.hasActive) {
      tabletopProps.step(dt);
      boardMoved = true;
      if (tabletopProps.hasActive) animating = true;
    }

    if (boardMoved) boardShadowCheckNeeded = true;
    handOnlySync =
      handMoved &&
      !boardMoved &&
      !boardShadowCheckNeeded &&
      !hasForegroundActivity &&
      !forceProject;

    if (currentStage.width > 0 && currentStage.height > 0) {
      renderer.render(scene, camera);
      openingRoll?.afterDraw();
      if (reveal && (!glide || freeLookEnabled)) {
        const finished = reveal;
        reveal = null;
        finished.roll?.dispose();
        finished.onRevealed();
      }
      if (forceProject || cameraMoved || handMoved || boardMoved || hasForegroundActivity) {
        forceProject = false;
        projectActors();
      }
    }

    if (options.onMetrics) {
      const cpuMs = performance.now() - frameCpuStart;
      metricsFrameCount++;
      metricsCpuSum += cpuMs;
      const elapsed = now - metricsWindowStart;
      if (elapsed >= 350 || !animating) {
        const fps =
          elapsed > 0 ? Math.round((metricsFrameCount * 1000) / elapsed) : 60;
        options.onMetrics({
          fps: Math.min(240, Math.max(1, fps)),
          cpuMs: Number((metricsCpuSum / Math.max(1, metricsFrameCount)).toFixed(2)),
          drawCalls: renderer.info.render.calls,
          triangles: renderer.info.render.triangles,
          roomId: loadedRoom?.roomId ?? null,
          roomLoaded: loadedRoom !== null,
          glbSizeMB: loadedRoom?.manifest.glbSizeMB ?? null,
          quality: activeQuality,
        });
        metricsFrameCount = 0;
        metricsCpuSum = 0;
        metricsWindowStart = now;
      }
    }

    dirty = false;
    if (animating || dirty) {
      rafId = requestAnimationFrame(renderFrame);
    } else if (animateRims || (animateRoom && loadedRoom?.effects?.drawn)) {
      // A still table need not run at the display refresh rate for ambient effects.
      rimTimer = window.setTimeout(scheduleRender, 46);
    }
  }

  async function setRoom(
    request: RoomMountRequest,
  ): Promise<SceneResult<{ roomId: string }>> {
    if (lifetime.disposed) {
      return { status: "fail", reason: "Scene disposed" };
    }

    roomLoadAbort?.abort();
    roomLoadAbort = new AbortController();
    const signal = roomLoadAbort.signal;

    if (!request.manifestUrl?.trim()) {
      return { status: "fail", reason: "Room manifest URL required" };
    }
    if (!waitingForRoom && loadedRoom?.roomId === request.roomId) {
      return { status: "success", data: { roomId: request.roomId } };
    }

    const result = await loadBakedRoom({
      roomId: request.roomId,
      manifestUrl: request.manifestUrl,
      loadCandleFlow: () => loadWick(activePlaymatAssetBaseUrl ?? "/"),
      dracoPath:
        request.dracoPath ??
        joinAssetUrl(dirnameUrl(request.manifestUrl), "draco/"),
      texturesBaseUrl: request.texturesBaseUrl,
      renderer,
      maxAnisotropy,
      signal,
      onProgress: (fraction) => {
        if (!signal.aborted && !lifetime.disposed) options.onLoadProgress?.(fraction);
      },
    });

    if (lifetime.disposed || signal.aborted) {
      if (result.status === "success") result.data.dispose();
      return { status: "fail", reason: "Room load superseded" };
    }

    if (result.status === "fail") return result;

    loadedRoom?.dispose();
    loadedRoom = result.data;
    roomStartedAt = performance.now();
    lastChairTargetKey = "";
    boardShadowCheckNeeded = true;
    forceProject = true;
    roomContainer.add(loadedRoom.root);
    syncEnvironmentAndLighting();
    if (latestState) {
      const current = latestState;
      latestState = null;
      applyState(current);
    }
    options.onLoadProgress?.(0.92);
    if (waitingForRoom) {
      const gl = renderer.getContext();
      // Start linking during uploads. The room, hand and playmats can all
      // change shader variants while the previous links are still running.
      const { detailMaps } = loadedRoom;
      renderer.compile(scene, camera);
      await prepareSurfaces(renderer, scene, detailMaps, signal);
      if ("fenceSync" in gl) await drainUploads(gl, signal);
      await preparePrograms(renderer, signal, gl, () => {
        materialsChanged = false;
        renderer.compile(scene, camera);
      });
    } else {
      // A swap can retire materials during linking. Reflect only live
      // programs, including culled room meshes that may never get a draw.
      renderer.compile(scene, camera);
      await preparePrograms(renderer, signal, renderer.getContext());
    }
    if (lifetime.disposed || signal.aborted) {
      return { status: "fail", reason: "Room load superseded" };
    }
    const firstDraw = waitingForRoom;
    waitingForRoom = false;
    if (firstDraw) {
      // Draw in the same task as the final material check. Letting another
      // frame slip in here can attach an unlinked shader before the first draw.
      cancelAnimationFrame(rafId);
      renderFrame(performance.now());
    } else {
      scheduleRender();
    }
    options.onLoadProgress?.(1.0);

    return { status: "success", data: { roomId: request.roomId } };
  }

  function captureScreenshot(
    opts: SceneScreenshotOptions = {},
  ): SceneResult<SceneScreenshotResult> {
    if (lifetime.disposed || currentStage.width <= 0 || currentStage.height <= 0) {
      return { status: "fail", reason: "Scene is not ready for screenshot" };
    }

    const savedPos = camera.position.clone();
    const savedQuat = camera.quaternion.clone();
    const savedHandVisible = handGroup.visible;

    try {
      if (opts.tiltedOverride !== undefined && latestState) {
        const pose = frameTable(
          matPoses, { ...latestState, tilted: opts.tiltedOverride }, activeFovDeg,
          loadedRoom?.roomId, latestState.roomReversed,
        );
        applyCamera(pose);
        alignRearFaces(pose);
        handGroup.visible = opts.tiltedOverride;
      }

      // Synchronous render directly into WebGL backbuffer right before capture:
      // zero steady-state GPU penalty (no preserveDrawingBuffer: true needed!).
      renderer.render(scene, camera);

      const mimeType = opts.format ?? "image/png";
      const quality = opts.quality ?? 0.92;
      const srcW = canvas.width;
      const srcH = canvas.height;
      let outW = srcW;
      let outH = srcH;
      let dataUrl: string;

      if (opts.maxWidth && srcW > opts.maxWidth) {
        const scale = opts.maxWidth / srcW;
        outW = Math.max(1, Math.round(srcW * scale));
        outH = Math.max(1, Math.round(srcH * scale));
        const offscreen = document.createElement("canvas");
        offscreen.width = outW;
        offscreen.height = outH;
        const ctx = offscreen.getContext("2d");
        if (!ctx) {
          return { status: "fail", reason: "2D canvas unavailable for resize" };
        }
        ctx.drawImage(canvas, 0, 0, outW, outH);
        dataUrl = offscreen.toDataURL(mimeType, quality);
      } else {
        dataUrl = canvas.toDataURL(mimeType, quality);
      }

      return {
        status: "success",
        data: {
          dataUrl,
          mimeType,
          width: outW,
          height: outH,
          capturedAt: new Date().toISOString(),
        },
      };
    } catch (error: unknown) {
      const reason =
        error instanceof Error ? error.message : "Screenshot capture failed";
      return { status: "fail", reason };
    } finally {
      if (opts.tiltedOverride !== undefined) {
        camera.position.copy(savedPos);
        camera.quaternion.copy(savedQuat);
        camera.updateMatrixWorld(true);
        handGroup.visible = savedHandVisible;
        alignRearFaces(freeLookEnabled ? null : cameraPose);
        renderer.render(scene, camera);
      }
    }
  }

  /**
   * Resolve a battlefield combatant whether it is still live, still in
   * `leaving`, or was already moved into `heldDepartures` earlier in the same
   * React commit before `useMatchFeedback` invokes `playAttacks`.
   */
  function findCombatActor(key: string): CardActor | undefined {
    const live = actors.get(key) ?? leaving.get(key)?.actor;
    if (live) return live;
    for (const held of heldDepartures) {
      if (held.item.key === key) return held.actor;
    }
    return undefined;
  }

  /**
   * Smack each attacker's real card into its defender (or the defending seat).
   * Timing comes from `strikeSchedule`, the same table the audio reads, so
   * the light, sparks, camera thump and slap all land on the contact frame.
   */
  function playAttacks(
    strikes: readonly {
      attacker: string;
      target: { seat: string } | { card: string };
      power?: number | undefined;
    }[],
  ): void {
    if (lifetime.disposed || !strikes.length) return;
    if (reducedMotion) {
      // Under reducedMotion, suppress 3D lunge, impact light, and camera thump
      // while still emitting lifecycle `impact` hooks so contact audio plays.
      for (const [i, { attacker, target, power: rawPower }] of strikes.entries()) {
        const actor = findCombatActor(attacker);
        lifecycleBus.emitQuick({
          phase: "impact",
          visualId: actor?.visualId ?? attacker,
          actorInstanceId: actor?.actorInstanceId ?? 0,
          reason: "combat-strike",
          fromSpace: "world",
          toSpace: "world",
          progress: 1,
          category: "combat",
          meta: {
            key: attacker,
            power: Math.max(1, rawPower ?? 2),
            batchIndex: i,
            batchSize: strikes.length,
            targetIsSeat: !("card" in target),
          },
        });
      }
      return;
    }
    const now = performance.now();
    const speed = fastMode ? 0.55 : 1;
    const schedule = strikeSchedule(strikes.map(({ power }) => power ?? 2), speed);
    const touchedCombatActors = new Set<CardActor>();
    const activeStrikeByActor = new Map<
      CardActor,
      { strike: NonNullable<CardActor["strike"]>; returnSec: number }
    >();
    for (const [i, { attacker, target, power: rawPower }] of strikes.entries()) {
      const entry = schedule[i]!;
      const { profile } = entry;
      const power = Math.max(1, rawPower ?? 2);
      const targetIsSeat = !("card" in target);
      // A card that dies in this same update still lands its blow (or takes
      // it) before its departure begins. Never overwrite an existing strike in
      // the same wave (e.g. a shared blocker assigned to two attackers).
      const actor = findCombatActor(attacker);
      if (!actor?.group.visible || actor.zone !== "battlefield") continue;
      if (activeStrikeByActor.has(actor)) continue;
      const defender = "card" in target ? findCombatActor(target.card) : undefined;
      const point =
        "card" in target ? getCardWorldPosition(target.card) : getSeatWorldPosition(target.seat);
      if (!point) continue;
      const home = actor.targetPosition;
      const gap = Math.hypot(point.x - home.x, point.z - home.z);
      if (gap < 1e-3) continue;
      const dirX = (point.x - home.x) / gap;
      const dirZ = (point.z - home.z) / gap;
      const unit = actor.cardWidth * actor.targetScale;
      const half = cardHalfExtent(actor, dirX, dirZ);
      const reach = half * Math.cos(profile.strikePitch);
      const tangentHalf = cardHalfExtent(actor, -dirZ, dirX);
      const struck =
        defender?.group.visible && defender.zone === "battlefield" ? defender : undefined;
      // If a counter-strike targets an attacker that is already lunging in this
      // wave, sequence the counter-strike after that attacker settles back home
      // so the counter-strike hits the actual card rather than empty mat space.
      const targetStrike = struck ? activeStrikeByActor.get(struck) : undefined;
      const launchSec = targetStrike
        ? Math.max(entry.launch, targetStrike.returnSec)
        : entry.launch;
      const contactSec = launchSec + speed * strikeContactSeconds(profile);
      const releaseSec = contactSec + speed * profile.hitstop;
      // The leading edge stops a hair over the defender's near edge; a seat
      // strike pulls up just short of the player's seal.
      const stop = struck
        ? cardHalfExtent(struck, dirX, dirZ) + reach - 0.08 * unit
        : reach + 0.45 * unit;
      const distance = Math.max(0, gap - stop);
      const strikeState: NonNullable<CardActor["strike"]> = {
        start: now + launchSec * 1000,
        contactAt: now + contactSec * 1000,
        waitForStrike: targetStrike?.strike,
        hasImpact: true,
        speed,
        profile,
        dirX,
        dirZ,
        distance,
        unit,
        halfAlong: half / unit,
      };
      if (actor.strike) actor.strike.abandoned = true;
      actor.strike = strikeState;
      activeStrikeByActor.set(actor, {
        strike: strikeState,
        returnSec: launchSec + speed * strikeTotalSeconds(profile),
      });
      touchedCombatActors.add(actor);
      lifecycleBus.emitQuick({
        phase: "leave",
        visualId: actor.visualId ?? attacker,
        actorInstanceId: actor.actorInstanceId,
        reason: "combat-strike",
        fromSpace: "world",
        toSpace: "world",
        progress: 0,
        category: "combat",
        meta: {
          key: attacker,
          power,
          batchIndex: i,
          batchSize: strikes.length,
          targetIsSeat,
          accentDelaySec: Math.max(0, contactSec - 0.141),
          originPos: { x: home.x, z: home.z },
          worldPos: { x: point.x, z: point.z },
        },
      });
      const span = 2 * Math.min(tangentHalf, struck ? cardHalfExtent(struck, -dirZ, dirX) : tangentHalf) * 0.9;
      pendingImpacts.push({
        at: now + contactSec * 1000,
        strikeRef: strikeState,
        seam: {
          at: {
            x: home.x + dirX * (distance + reach),
            y: home.y + 0.03 * unit,
            z: home.z + dirZ * (distance + reach),
          },
          dir: { x: dirX, z: dirZ },
          span,
          flash: Math.min(1, profile.flash * (struck ? 1 : 1.1)),
          sparks: profile.sparks,
        },
        thump: profile.camera * (struck ? 1 : 1.25),
        visualId: actor.visualId ?? attacker,
        actorInstanceId: actor.actorInstanceId,
        power,
        batchIndex: i,
        batchSize: strikes.length,
        targetIsSeat,
      });
      if (struck) {
        const defenderUnit = struck.cardWidth * struck.targetScale;
        const nextRecoilStart = now + releaseSec * 1000;
        // Keep the latest scheduled recoil deadline if multiple hits land on the same defender.
        if (!struck.recoil || nextRecoilStart >= struck.recoil.start) {
          struck.recoil = {
            start: nextRecoilStart,
            afterStrike: strikeState,
            speed,
            profile,
            dirX,
            dirZ,
            unit: defenderUnit,
            halfAlong: cardHalfExtent(struck, dirX, dirZ) / defenderUnit,
          };
        }
        touchedCombatActors.add(struck);
      }
    }
    if (touchedCombatActors.size > 0 && heldDepartures.length > 0) {
      for (const held of heldDepartures) {
        if (!touchedCombatActors.has(held.actor)) continue;
        const waitMs = combatWait(held.actor, now) * 1000;
        if (waitMs > 0) {
          held.at = Math.max(held.at, now + waitMs);
        }
      }
    }
    scheduleRender();
  }

  function rebuildLayers(): void {
    const all: CardActor[] = [...actors.values()];
    for (const actor of pileActors.values()) all.push(actor);
    if (castingActor) all.push(castingActor);
    if (pendingCastingHandoff) all.push(pendingCastingHandoff.actor);
    for (const entry of pendingHandHandoffs.values()) all.push(entry.actor);
    for (const actor of stackActors.values()) all.push(actor);
    for (const actor of openingActors.values()) all.push(actor);
    for (const actor of decisionActors.values()) all.push(actor);
    for (const entry of transientTravelActors.values()) all.push(entry.actor);
    for (const entry of collapsingPileActors.values()) all.push(entry.actor);
    for (const actor of departing) all.push(actor);
    cardLayers.rebuild(all);
  }

  /** Unclaimed leavers launch authoritative fallback zone travel when planned, else dispose. */
  function flushLeaving(): void {
    if (leaving.size === 0) {
      plannedBattlefieldDepartures.clear();
      return;
    }
    const entries = Array.from(leaving.entries());
    leaving.clear();
    let launchedAny = false;
    for (const [key, { actor }] of entries) {
      const planned = plannedBattlefieldDepartures.get(key);
      if (planned && !reducedMotion && !forceImmediateReconcile) {
        let dstPose: {
          position: THREE.Vector3;
          quaternion: THREE.Quaternion;
          scale: number;
        } | null = null;
        if (planned.destination.zone === "hand") {
          const exit = handExit(planned.destination.ownerSeatId, actor.group.position);
          dstPose = {
            position: exit.position,
            quaternion: cardTargetQuaternion("battlefield", planned.flipFaceDown, 0),
            scale: actor.currentScale,
          };
        } else {
          dstPose = resolveBoardPileWorldPose(
            planned.destination.ownerSeatId,
            planned.destination.zone,
            latestState?.cards,
            currentStage,
          );
        }
        if (dstPose) {
          launchTransientTravel({
            actor,
            toPos: dstPose.position,
            toQuat: dstPose.quaternion,
            toScale: dstPose.scale,
            fromSpace: actor.currentSpace,
            toSpace: "world",
            delaySec: planned.delaySec,
            durationSec: 0.3,
            arcHeight: 0.9,
            flipFaceDown: planned.flipFaceDown,
            flipFaceUp: false,
            breaksContinuity: planned.breaksContinuity,
            reason: planned.reason,
            batchId: planned.batchId,
            category: planned.category,
            visualId: actor.visualId ?? key,
          });
          launchedAny = true;
          continue;
        }
      }
      disposeActor(actor);
    }
    plannedBattlefieldDepartures.clear();
    if (launchedAny) {
      materialsChanged = true;
      rebuildLayers();
      boardShadowCheckNeeded = true;
      scheduleRender();
    }
  }

  function cancelDepartures(): void {
    flushLeaving();
    for (const held of heldDepartures.splice(0)) {
      departing.delete(held.actor);
      disposeActor(held.actor);
    }
    departures.clear();
    rebuildLayers();
  }

  /** Keep a held card's in-flight strike or recoil moving until it departs. */
  function stepHeldCombat(actor: CardActor, now: number): void {
    const strike = actor.strike;
    const recoil = actor.recoil;
    if (strike && !reducedMotion) {
      const pose = strikePose(advanceStrikeSeconds(strike, now), strike.profile, {
        distance: strike.distance / strike.unit,
        halfAlong: strike.halfAlong,
      });
      if (pose.done) {
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.strike = undefined;
        lifecycleBus.emitQuick({
          phase: "settle",
          visualId: actor.visualId ?? actor.key,
          actorInstanceId: actor.actorInstanceId,
          reason: "combat-strike",
          fromSpace: "world",
          toSpace: "world",
          progress: 1,
          category: "combat",
        });
      } else {
        placeStrikeActor(actor, strike, pose.along, pose.lift, pose.pitch);
      }
    } else if (recoil && !reducedMotion) {
      const pose = recoilPose(advanceRecoilSeconds(recoil, now), recoil.profile, recoil.halfAlong);
      if (pose.done) {
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.recoil = undefined;
      } else {
        placeStrikeActor(actor, recoil, pose.push, pose.lift, pose.pitch);
      }
    }
  }

  /**
   * True while a held combatant's visual hitch-capped strike or recoil has not
   * yet reached contact / reaction completion, preventing slow frames from
   * starting death before visible collision.
   */
  function combatBlocksDeparture(actor: CardActor): boolean {
    if (reducedMotion) return false;
    if (actor.strike && !actor.strike.abandoned) {
      if (actor.strike.hasImpact && !actor.strike.impactFired) return true;
      const strikeReady = strikeContactSeconds(actor.strike.profile) + 0.1;
      if ((actor.strike.elapsed ?? 0) < strikeReady) return true;
    }
    if (actor.recoil && !actor.recoil.abandoned) {
      if ((actor.recoil.elapsed ?? 0) < 0.16) return true;
    }
    return false;
  }

  /** Seconds until a dying card's blow lands (or it takes one). */
  function combatWait(actor: CardActor, now: number): number {
    let wait = 0;
    if (actor.recoil) {
      wait = Math.max(
        wait,
        Math.max(0, actor.recoil.start - now) / 1000 + 0.16 * actor.recoil.speed,
      );
    }
    if (actor.strike?.contactAt !== undefined) {
      wait = Math.max(
        wait,
        Math.max(0, actor.strike.contactAt - now) / 1000 + 0.1 * actor.strike.speed,
      );
    }
    return wait;
  }

  function materialColor(material: THREE.Material | THREE.Material[] | undefined): THREE.Color | null {
    const m = Array.isArray(material) ? material[0] : material;
    return m && "color" in m && m.color instanceof THREE.Color ? m.color : null;
  }

  function materialMap(material: THREE.Material | THREE.Material[] | undefined): THREE.Texture | null {
    const m = Array.isArray(material) ? material[0] : material;
    return m && "map" in m && m.map instanceof THREE.Texture ? m.map : null;
  }

  /** The card exactly as it lies: pose, tap, scale, face art and sleeve. */
  function sheetFor(actor: CardActor, card: LiveSceneCard | undefined): DepartureSheet {
    const { bare } = surfaceFor(card?.deck).surface;
    const width = bare ? CARD_WIDTH : SLEEVE_WIDTH;
    const height = bare ? CARD_HEIGHT : SLEEVE_HEIGHT;
    const backMaterial = actor.backLayer?.material;
    const backMap = materialMap(backMaterial);
    const backTint = materialColor(backMaterial)?.clone() ?? new THREE.Color(0xffffff);
    const border = materialColor(actor.layers[0]?.material)?.clone() ?? new THREE.Color(0xd8d0be);
    const faceDown = actor.faceDown;
    return {
      position: actor.group.position.clone(),
      quaternion: actor.group.quaternion.clone(),
      scale: actor.currentScale,
      width,
      height,
      faceWidth: faceDown ? width : CARD_WIDTH,
      faceHeight: faceDown ? height : CARD_HEIGHT,
      corner: bare ? 0.12 : 0.14,
      faceMap: faceDown ? backMap : actor.faceMaterial.map,
      faceTint: faceDown ? backTint.clone() : actor.faceMaterial.color.clone(),
      backMap,
      backTint,
      border,
    };
  }

  const exitNdc = new THREE.Vector3();
  const exitRay = new THREE.Vector3();
  /** Point just past the screen edge toward a seat's hand, raised off the table. */
  function handExit(seatId: string | undefined, from: THREE.Vector3): { position: THREE.Vector3; viewer: boolean; dirX: number; dirZ: number } {
    const mat = seatId ? matPoses.find((m) => m.seatId === seatId) : undefined;
    const viewerSeat = latestState?.playmats?.find((p) => p.isViewer)?.seatId;
    const viewer = !seatId || seatId === viewerSeat || !mat;
    camera.updateMatrixWorld();
    exitNdc.set(mat ? mat.cx : from.x, BOARD_Y, mat ? mat.cz : from.z).project(camera);
    let dx = exitNdc.x;
    let dy = exitNdc.y;
    if (viewer || Math.hypot(dx, dy) < 0.05) {
      dx = THREE.MathUtils.clamp(dx * 0.3, -0.3, 0.3);
      dy = -1;
    }
    const k = 1.32 / Math.max(Math.abs(dx), Math.abs(dy));
    exitRay.set(dx * k, dy * k, 0.5).unproject(camera).sub(camera.position).normalize();
    const plane = from.y + (viewer ? 4.6 : 2.4);
    let t = exitRay.y !== 0 ? (plane - camera.position.y) / exitRay.y : -1;
    if (!(t > 0)) t = camera.position.distanceTo(from) * 0.6;
    const position = camera.position.clone().addScaledVector(exitRay, t);
    const hx = position.x - from.x;
    const hz = position.z - from.z;
    const len = Math.hypot(hx, hz) || 1;
    return { position, viewer, dirX: hx / len, dirZ: hz / len };
  }

  function libraryActor(seatId: string | undefined): CardActor | undefined {
    if (!seatId) return undefined;
    for (const [key, card] of lastCardsByKey) {
      if (card.kind === "library" && card.pileSeatId === seatId && (card.count ?? 0) > 0) {
        const actor = actors.get(key);
        if (actor?.group.visible) return actor;
      }
    }
    return undefined;
  }

  function glideFor(held: HeldDeparture): DepartureGlide {
    const { actor, card, item } = held;
    const from = {
      position: actor.group.position.clone(),
      quaternion: actor.group.quaternion.clone(),
      scale: actor.currentScale,
    };
    const rotation = card?.rotateDeg ?? 0;
    const tapped = Math.abs(rotation % 180) > 45;
    const untapped = cardTargetQuaternion("battlefield", actor.faceDown, tapped ? rotation - 90 : rotation);
    const release = () => {
      if (!departing.delete(actor)) return;
      lifecycleBus.emitQuick({
        phase: "settle",
        visualId: actor.visualId ?? item.key,
        actorInstanceId: actor.actorInstanceId,
        reason: held.reason ?? (item.kind === "hand" ? "return-to-hand" : "put-bottom"),
        fromSpace: "world",
        toSpace: item.kind === "hand" ? "camera" : "world",
        progress: 1,
        batchId: held.batchId,
        category: "zone",
      });
      disposeActor(actor);
      rebuildLayers();
      boardShadowCheckNeeded = true;
      scheduleRender();
    };
    const library = item.kind === "library" ? libraryActor(item.seatId) : undefined;
    if (library) {
      // The real back must be there to turn upward as the card flips.
      if (actor.backLayer) actor.backLayer.visible = true;
      if (actor.backingLayer) actor.backingLayer.visible = true;
      const to = {
        position: library.group.position.clone().add(new THREE.Vector3(0, 0.004, 0)),
        quaternion: library.group.quaternion.clone(),
        scale: library.currentScale,
      };
      const distance = Math.hypot(to.position.x - from.position.x, to.position.z - from.position.z);
      return {
        group: actor.group,
        thickness: actor.thickness,
        from,
        to,
        untapped,
        flip: !actor.faceDown,
        arc: (0.8 + 0.05 * distance) * from.scale,
        release,
      };
    }
    const exit = handExit(item.seatId, from.position);
    let quaternion: THREE.Quaternion;
    if (exit.viewer) {
      // Turn the face up toward the player as it slides into the hand.
      quaternion = untapped.clone().slerp(camera.quaternion, 0.62);
    } else {
      const axis = new THREE.Vector3(exit.dirZ, 0, -exit.dirX);
      quaternion = new THREE.Quaternion().setFromAxisAngle(axis, -0.55).multiply(untapped);
    }
    return {
      group: actor.group,
      thickness: actor.thickness,
      from,
      to: { position: exit.position, quaternion, scale: from.scale },
      untapped,
      flip: false,
      arc: 1.1 * from.scale,
      release,
    };
  }

  function beginDeparture(held: HeldDeparture, releaseAt: number): void {
    const { actor, card, item } = held;
    abandonCombatMotion(actor);
    actor.rimMesh.visible = false;
    actor.sourceGlow.visible = false;
    const startAt = Math.max(held.at, releaseAt);
    const departureReason =
      held.reason ??
      (item.kind === "rip"
        ? "destroy"
        : item.kind === "burn"
          ? "exile"
          : item.kind === "hand"
            ? "return-to-hand"
            : "put-bottom");
    const departureMeta: MovementLifecycleMetadata = {
      key: item.key,
      departureKind: item.kind,
      batchIndex: held.batchIndex ?? 0,
      batchSize: held.batchSize ?? 1,
      accentDelaySec: held.accentDelaySec ?? DEPARTURE_ACCENT[item.kind] * departures.speed,
      speedScale: departures.speed,
      colorHex: card?.colorHex,
      impactTier: card?.impactTier,
      worldPos: { x: actor.group.position.x, z: actor.group.position.z },
    };
    lifecycleBus.emitQuick({
      phase: "leave",
      visualId: actor.visualId ?? item.key,
      actorInstanceId: actor.actorInstanceId,
      reason: departureReason,
      fromSpace: "world",
      toSpace: item.kind === "hand" ? "camera" : "world",
      progress: 0,
      batchId: held.batchId,
      category: "zone",
      meta: departureMeta,
    });
    if (item.kind === "rip" || item.kind === "burn") {
      departures.start({ kind: item.kind, sheet: sheetFor(actor, card), delay: 0, seed: held.seed }, startAt, held.density);
      departing.delete(actor);
      lifecycleBus.emitQuick({
        phase: "impact",
        visualId: actor.visualId ?? item.key,
        actorInstanceId: actor.actorInstanceId,
        reason: departureReason,
        fromSpace: "world",
        toSpace: "world",
        progress: 1,
        batchId: held.batchId,
        category: "zone",
        meta: departureMeta,
      });
      lifecycleBus.emitQuick({
        phase: "settle",
        visualId: actor.visualId ?? item.key,
        actorInstanceId: actor.actorInstanceId,
        reason: departureReason,
        fromSpace: "world",
        toSpace: "world",
        progress: 1,
        batchId: held.batchId,
        category: "zone",
        meta: departureMeta,
      });
      disposeActor(actor);
      rebuildLayers();
    } else {
      departures.start({ kind: item.kind, glide: glideFor(held), delay: 0, seed: held.seed }, startAt, held.density);
      rebuildLayers();
    }
    boardShadowCheckNeeded = true;
  }

  let departureNonce = 0;
  function departureSeed(key: string): number {
    let h = (0x811c9dc5 ^ Math.imul(++departureNonce, 0x9e3779b9) ^ Math.floor(Math.random() * 0x100000000)) >>> 0;
    for (let i = 0; i < key.length; i++) h = Math.imul(h ^ key.charCodeAt(i), 0x01000193);
    return h >>> 0;
  }

  function playDepartures(items: readonly LiveDepartureItem[]): DepartureTiming[] {
    if (lifetime.disposed || items.length === 0) return [];
    const claimed: { actor: CardActor; card: LiveSceneCard | undefined; item: LiveDepartureItem }[] = [];
    for (const item of items) {
      const held = leaving.get(item.key);
      if (!held) continue;
      leaving.delete(item.key);
      if (reducedMotion) {
        disposeActor(held.actor);
        continue;
      }
      claimed.push({ ...held, item });
    }
    if (claimed.length === 0) return [];
    // Sweep left to right across the table, near row first within a column.
    claimed.sort(
      (a, b) =>
        a.actor.group.position.x - b.actor.group.position.x ||
        b.actor.group.position.z - a.actor.group.position.z,
    );
    const now = performance.now();
    const speed = departures.speed;
    const schedule = departureSchedule(claimed.map(({ item }) => item.kind), speed);
    const density = (activeProfile.vfxEnabled ? 1 : 0.35) / Math.sqrt(claimed.length);
    const fallbackBatchId = `dep:${Math.round(now)}:${claimed.length}`;
    const timings = claimed.map(({ actor, card, item }, i) => {
      const base = schedule[i]!;
      const start = Math.max(base.start, combatWait(actor, now));
      const shift = start - base.start;
      const planned = plannedBattlefieldDepartures.get(item.key);
      if (isCardDiagnosticsEnabled()) {
        diagTransientTravelLaunched += 1;
        diagRecentTravelEvents.push({
          actorInstanceId: actor.actorInstanceId,
          materialInstanceId: actor.materialInstanceId,
          visualId: actor.visualId ?? null,
          reason: planned?.reason ?? item.kind,
          batchId: planned?.batchId ?? fallbackBatchId,
          fromSpace: actor.currentSpace,
          toSpace: "world",
        });
        if (diagRecentTravelEvents.length > 32) {
          diagRecentTravelEvents.shift();
        }
      }
      heldDepartures.push({
        actor,
        card,
        item,
        at: now + start * 1000,
        density,
        seed: departureSeed(item.key),
        batchId: planned?.batchId ?? fallbackBatchId,
        batchIndex: i,
        batchSize: claimed.length,
        reason: planned?.reason,
        accentDelaySec: DEPARTURE_ACCENT[item.kind] * speed,
      });
      departing.add(actor);
      return { kind: base.kind, start, accent: base.accent + shift, end: base.end + shift };
    });
    rebuildLayers();
    scheduleRender();
    return timings;
  }

  function getCardWorldPosition(key: string): { x: number; z: number } | null {
    const actor = findCombatActor(key);
    if (actor && actor.zone !== "hand") {
      return { x: actor.targetPosition.x, z: actor.targetPosition.z };
    }
    return recentCardPositions.get(key) ?? null;
  }

  function getLibraryWorldPosition(seatId: string): { x: number; y: number; z: number } | null {
    for (const [key, card] of lastCardsByKey) {
      if (card.kind === "library" && card.pileSeatId === seatId) {
        const actor = actors.get(key);
        if (actor) {
          return {
            x: actor.targetPosition.x,
            y: actor.targetPosition.y + 0.12,
            z: actor.targetPosition.z,
          };
        }
      }
    }
    return null;
  }

  function getSeatWorldPosition(seatId: string): { x: number; z: number } | null {
    const anchor = seatSealsRig?.getAnchor(seatId);
    if (anchor) return { x: anchor.x, z: anchor.z };
    const mat = matPoses.find((m) => m.seatId === seatId);
    if (!mat) return null;
    const { sealX: x, z } = seatLanes(mat);
    return { x, z };
  }

  function getTableCenter(): { x: number; z: number } {
    if (matPoses.length === 0) return { x: 0, z: 0 };
    let sx = 0;
    let sz = 0;
    for (const mat of matPoses) {
      sx += mat.cx;
      sz += mat.cz;
    }
    return { x: sx / matPoses.length, z: sz / matPoses.length };
  }

  const onContextLost = (event: Event): void => {
    event.preventDefault();
    if (rafId !== 0) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  };
  const onContextRestored = (): void => {
    keyLight.shadow.needsUpdate = true;
    boardShadowCheckNeeded = true;
    forceProject = true;
    if (latestState) {
      const current = latestState;
      latestState = null;
      applyState(current);
    }
  };
  canvas.addEventListener("webglcontextlost", onContextLost, {
    signal: lifetime.signal,
  });
  canvas.addEventListener("webglcontextrestored", onContextRestored, {
    signal: lifetime.signal,
  });

  const unregisterDiagnostics = registerLiveSceneDiagnostics({
    getSnapshot(): LiveSceneDiagnosticsSnapshot {
      const actorSnapshots: CardActorDiagnosticSnapshot[] = [];
      const actorsByKey: Record<string, CardActorDiagnosticSnapshot> = {};
      const recordActor = (key: string, actor: CardActor, visualIdentity: string | null) => {
        const snap: CardActorDiagnosticSnapshot = {
          key,
          actorInstanceId: actor.actorInstanceId,
          materialInstanceId: actor.materialInstanceId,
          zone: actor.zone,
          visible: actor.group.visible,
          raised: actor.raised,
          faceDown: actor.faceDown,
          visualId: actor.visualId ?? null,
          visualIdentity,
          faceSourceKey: actor.faceSourceKey,
          surfaceId: actor.surfaceId,
          hasFoilLease: Boolean(actor.releaseFoil),
          hasFaceDownOverlayMaterial: Boolean(actor.faceDownOverlayMaterial),
          position: {
            x: Number(actor.group.position.x.toFixed(4)),
            y: Number(actor.group.position.y.toFixed(4)),
            z: Number(actor.group.position.z.toFixed(4)),
          },
          rotation: {
            x: Number(actor.group.rotation.x.toFixed(4)),
            y: Number(actor.group.rotation.y.toFixed(4)),
            z: Number(actor.group.rotation.z.toFixed(4)),
          },
          velocity: {
            x: Number(actor.posVel.x.toFixed(4)),
            y: Number(actor.posVel.y.toFixed(4)),
            z: Number(actor.posVel.z.toFixed(4)),
          },
          rotateDeg: actor.lastRotateDeg,
          inspected: actor.inspected,
          inspectReturning: actor.inspectReturning,
          currentSpace: actor.currentSpace,
          motionMode: actor.motionMode ?? "normal",
          scale: Number(actor.currentScale.toFixed(4)),
        };
        actorSnapshots.push(snap);
        actorsByKey[key] = snap;
      };
      for (const [key, actor] of actors) {
        recordActor(key, actor, actor.visualId ?? null);
      }
      for (const [key, actor] of pileActors) {
        recordActor(key, actor, null);
      }
      if (castingActor) {
        recordActor(castingActor.key, castingActor, castingActor.visualId ?? null);
      }
      for (const [stackHandle, actor] of stackActors) {
        recordActor(stackHandle, actor, actor.visualId ?? null);
        if (
          actor.stackSourceHandle &&
          !(actor.stackSourceHandle in actorsByKey)
        ) {
          actorsByKey[actor.stackSourceHandle] = actorsByKey[stackHandle]!;
        }
      }
      for (const [key, actor] of openingActors) {
        recordActor(key, actor, actor.visualId ?? null);
      }
      for (const [key, actor] of decisionActors) {
        recordActor(key, actor, actor.visualId ?? null);
      }
      for (const [id, entry] of transientTravelActors) {
        recordActor(id, entry.actor, entry.visualId);
      }
      const poolMetrics = actorPool.getMetrics();
      const activePileOriginPose = activePile
        ? (() => {
            const origin = resolvePileOriginForegroundPose(
              activePile.originKey,
              activePile.kind,
              activePile.seatId,
            ).position;
            return {
              x: Number(origin.x.toFixed(4)),
              y: Number(origin.y.toFixed(4)),
              z: Number(origin.z.toFixed(4)),
            };
          })()
        : null;
      return {
        actorsCreated: poolMetrics.actorsCreated,
        actorsDisposed: poolMetrics.actorsDisposed,
        actorsPooled: poolMetrics.pooledCount,
        poolReuses: poolMetrics.poolReuses,
        activePileOriginPose,
        activeActorCount:
          actors.size +
          pileActors.size +
          (castingActor ? 1 : 0) +
          stackActors.size +
          openingActors.size +
          decisionActors.size +
          transientTravelActors.size +
          collapsingPileActors.size,
        leavingActorCount: leaving.size,
        fullSceneRebuilds: diagFullSceneRebuilds,
        hoverFastPathUpdates: diagHoverFastPathUpdates,
        lastMovementContinuityMode: diagLastMovementContinuityMode,
        lastMovementSequence: diagLastMovementSequence,
        lastMovementEventCount: diagLastMovementEventCount,
        forwardMovementFramesProcessed: diagForwardMovementFrames,
        resetMovementFramesProcessed: diagResetMovementFrames,
        transientTravelLaunched: diagTransientTravelLaunched,
        activeTransientTravelCount: transientTravelActors.size,
        lifecycleEventsEmitted: diagLifecycleEventsEmitted,
        recentTravelEvents: diagRecentTravelEvents.slice(),
        memory: {
          geometries: renderer.info.memory.geometries,
          textures: renderer.info.memory.textures,
          materials: ownedMaterials.size,
          programs: renderer.info.programs?.length ?? 0,
        },
        ownedResources: {
          geometries: ownedGeometries.size,
          materials: ownedMaterials.size,
          textures: ownedTextures.size,
        },
        actors: actorSnapshots,
        actorsByKey,
      };
    },
    resetCounters(): void {
      actorPool.resetCounters();
      diagFullSceneRebuilds = 0;
      diagHoverFastPathUpdates = 0;
      diagForwardMovementFrames = 0;
      diagResetMovementFrames = 0;
      diagTransientTravelLaunched = 0;
      diagLifecycleEventsEmitted = 0;
      diagRecentTravelEvents.length = 0;
    },
  });

  lifetime.add(() => {
    unregisterDiagnostics();
    roomLoadAbort?.abort();
    loadedRoom?.dispose();
    loadedRoom = null;
    lifecycleFx.dispose();
    vfx.dispose();
    companions.dispose();
    for (const marker of exileMarkers.values()) marker.material.dispose();
    exileMarkers.clear();
    markerGeometry.dispose();
    planar?.dispose();
    tabletopProps.dispose();
    diceSets.dispose();
    openingRoll?.dispose();
    reveal?.roll?.dispose();
    seatSealsRig?.dispose();
    orbitControls.dispose();
    for (const surface of deckSurfaces.values()) surface.cancel?.();
    deckSurfaces.clear();
    for (const entry of seatPlaymats.values()) {
      entry.cancel();
    }
    seatPlaymats.clear();
    playmatRawImgCache.clear();
    playmatPbrTexCache.clear();
    playmatCompositeCache.clear();
    urlTextures.clear();
    urlPending.clear();
    fallbackTextures.clear();
    window.clearTimeout(rimTimer);
    if (rafId !== 0) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
    for (const actor of actors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
      if (actor.stackMesh) actor.stackMesh.dispose();
    }
    for (const actor of pileActors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    pileActors.clear();
    pileCardsByKey.clear();
    for (const { actor } of collapsingPileActors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    collapsingPileActors.clear();
    if (castingActor) {
      castingActor.releaseFoil?.();
      castingActor.releaseBackFoil?.();
      castingActor.group.removeFromParent();
      castingActor = null;
    }
    activeCasting = null;
    castingOriginPileKey = null;
    castingSubmittedFromKey = null;
    castingVisualId = null;
    for (const actor of stackActors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    stackActors.clear();
    stackItemsByHandle.clear();
    activeStack = null;
    activeStackHoverHandle = null;
    activeStackScrollOffset = 0;
    for (const actor of openingActors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    openingActors.clear();
    openingCardsByKey.clear();
    activeOpeningHand = null;
    activeOpeningHoverKey = null;
    activeOpeningDrag = null;
    for (const actor of decisionActors.values()) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    decisionActors.clear();
    decisionCardsByKey.clear();
    activeDecisionTray = null;
    activeDecisionHoverKey = null;
    activeDecisionDrag = null;
    if (pendingCastingHandoff) {
      pendingCastingHandoff.actor.releaseFoil?.();
      pendingCastingHandoff.actor.releaseBackFoil?.();
      pendingCastingHandoff.actor.group.removeFromParent();
      pendingCastingHandoff = null;
    }
    for (const entry of pendingHandHandoffs.values()) {
      entry.actor.releaseFoil?.();
      entry.actor.releaseBackFoil?.();
      entry.actor.group.removeFromParent();
    }
    pendingHandHandoffs.clear();
    for (const entry of transientTravelActors.values()) {
      entry.actor.releaseFoil?.();
      entry.actor.releaseBackFoil?.();
      entry.actor.group.removeFromParent();
    }
    transientTravelActors.clear();
    libraryShufflePulses.clear();
    pendingArrivalsByKey.clear();
    pendingArrivalsByVisual.clear();
    pendingAnonymousHandArrivals.clear();
    deferredAnonymousHandDepartures.length = 0;
    plannedBattlefieldDepartures.clear();
    lifecycleBus.clear();
    activePile = null;
    hiddenOriginPileKey = null;
    departures.dispose();
    for (const actor of [...departing, ...[...leaving.values()].map((held) => held.actor)]) {
      actor.releaseFoil?.();
      actor.releaseBackFoil?.();
      actor.group.removeFromParent();
    }
    departing.clear();
    leaving.clear();
    heldDepartures.length = 0;
    cardLayers.dispose();
    actorPool.dispose();
    handDragGrip = null;
    openingDragGrip = null;
    decisionDragGrip = null;
    spaceRig.dispose();
    inspectScrimMesh.removeFromParent();
    actors.clear();
    lastProjectedRects.clear();
    recentCardPositions.clear();
    pendingImpulses.length = 0;
    thumps.length = 0;
    pendingImpacts.length = 0;
    for (const geo of ownedGeometries) geo.dispose();
    for (const mat of ownedMaterials) mat.dispose();
    for (const tex of ownedTextures) tex.dispose();
    studioEnvTarget?.dispose();
    keyLight.shadow.dispose();
    scene.clear();
    renderer.dispose();
  });

  function setCosmetics(next: LiveMatchCosmeticsUpdate): void {
    if (lifetime.disposed) return;

    let sleeveDirty = false;
    if (next.backSpec !== undefined && next.backSpec?.id !== activeBackSpec?.id) {
      activeBackSpec = next.backSpec;
      sleeveDirty = true;
    }
    if (
      next.sleeveFinish !== undefined &&
      next.sleeveFinish !== activeSleeveFinish
    ) {
      activeSleeveFinish = next.sleeveFinish;
      sleeveDirty = true;
    }
    if (
      next.sleeveSpec !== undefined &&
      next.sleeveSpec?.id !== activeSleeveSpec?.id
    ) {
      activeSleeveSpec = next.sleeveSpec;
      sleeveDirty = true;
    }

    let playmatDirty = false;
    if (next.playmatAssetBaseUrl !== undefined) {
      if (next.playmatAssetBaseUrl !== activePlaymatAssetBaseUrl) {
        activePlaymatAssetBaseUrl = next.playmatAssetBaseUrl;
        playmatDirty = true;
      }
    }
    if (next.playmatId !== undefined) {
      const nextResolved = resolvePlaymat(next.playmatId);
      if (nextResolved?.slug !== equippedPlaymat?.slug) {
        equippedPlaymat = nextResolved;
        playmatDirty = true;
      }
    }
    if (next.playmatEffect !== undefined) {
      if (
        next.playmatEffect.id !== activePlaymatEffect?.id ||
        next.playmatEffect.seed !== activePlaymatEffect?.seed
      ) {
        activePlaymatEffect = next.playmatEffect;
        playmatDirty = true;
      }
    }
    if (playmatDirty) playmatCosmeticVersion += 1;
    if (sleeveDirty) actorPool.clear();
    if ((playmatDirty || sleeveDirty) && latestState) {
      const current = latestState;
      latestState = null;
      applyState(current);
    }

    if (next.deckBoxColors !== undefined) {
      tabletopProps.setDeckBoxColors(next.deckBoxColors);
    }
    if (next.diceStyle !== undefined) {
      tabletopProps.setDiceStyle(next.diceStyle);
    }

    scheduleRender();
  }

  function triggerCameraImpulse(strength: number, duration: number, delay = 0): void {
    if (reducedMotion || freeLookEnabled) return;
    if (delay > 0) {
      const scaledDelay = fastMode ? delay * 0.5 : delay;
      if (pendingImpulses.length < 24) {
        pendingImpulses.push({ delay: scaledDelay, strength, duration });
      }
      return;
    }
    const scale = fastMode ? 0.45 : 1;
    shakeStrength = Math.max(shakeStrength, strength * scale);
    shakeDuration = Math.max(shakeDuration, duration * scale);
    shakeAge = 0;
  }

  return {
    update(state: LiveMatchSceneState): void {
      if (lifetime.disposed) return;
      applyState(state);
    },
    setCosmetics,
    setRoom,
    openingGesture(gesture) {
      if (!openingRoll?.input(gesture)) return false;
      scheduleRender();
      return true;
    },
    setOpeningRoll(dice, onSettled, onReady, onDeal, onToss) {
      if (lifetime.disposed) return;
      if (!dice?.length || !openingRoll?.matches(dice)) {
        if (!openingRoll && !dice?.length && !onSettled) return;
        const next = dice?.length ? new OpeningRoll(dice) : null;
        reveal?.roll?.dispose();
        reveal = !next && onSettled
          ? { roll: openingRoll, phase: "prepare", onRevealed: onSettled, onDeal }
          : null;
        if (!reveal) openingRoll?.dispose();
        openingRoll = next;
        if (next) {
          atmosphere.attachGroup(next.group);
          scene.add(next.group);
        }
        if (reveal?.roll) syncDice(reveal.roll);
        // Three compiles hidden groups, so incoming gameplay can link
        // while the dice remain on an uncluttered stretch of walnut.
        boardGroup.visible = !next;
        handGroup.position.y = 0;
        handGroup.visible = !freeLookEnabled && !next;
        boardShadowCheckNeeded = forceProject = materialsChanged = true;
        if (latestState && currentStage.height > 0) {
          syncCamera(latestState, false);
          if (next) {
            next.update(performance.now(), reducedMotion, fastMode);
            if (destination) cameraPose = next.camera(destination, activeFovDeg);
          }
        }
      }
      if (onSettled) openingRoll?.play(onSettled, onReady, onToss);
      scheduleRender();
    },
    triggerEffect(event: SceneEffectEvent): boolean {
      const triggered = vfx.trigger(event);
      const impulseDelay = event.delay ?? 0;
      if (event.kind === "damage-hit") {
        const mag =
          event.amount >= 8 ? 0.34 : event.amount >= 4 ? 0.2 : 0.1;
        triggerCameraImpulse(mag, event.amount >= 8 ? 0.34 : 0.22, impulseDelay);
      } else if (event.kind === "combat-strike") {
        const weight = Math.min(1, Math.max(0, ((event.amount ?? 3) - 1) / 6));
        const dx = event.to.x - event.from.x;
        const dz = event.to.z - event.from.z;
        const len = Math.hypot(dx, dz) || 1;
        if (!reducedMotion && !freeLookEnabled) {
          thumps.push({
            start: performance.now() + 1000 * impulseDelay * (fastMode ? 0.5 : 1),
            strength: 0.012 + 0.29 * weight ** 1.6,
            dirX: dx / len,
            dirZ: dz / len,
          });
        }
      } else if (event.kind === "counterspell") {
        triggerCameraImpulse(0.14, 0.22, impulseDelay);
      } else if (event.kind === "board-wipe") {
        const mag = event.variant === "bounce" ? 0.26 : 0.4;
        triggerCameraImpulse(mag, 0.42, impulseDelay);
      } else if (
        event.kind === "card-destroy" &&
        (event.impactTier === "heavy" || event.impactTier === "epic")
      ) {
        triggerCameraImpulse(
          event.impactTier === "epic" ? 0.24 : 0.14,
          0.22,
          impulseDelay,
        );
      } else if (
        event.kind === "card-play" &&
        (event.impactTier === "heavy" || event.impactTier === "epic")
      ) {
        triggerCameraImpulse(
          event.impactTier === "epic" ? 0.28 : 0.16,
          0.26,
          impulseDelay,
        );
      }
      if (triggered || shakeDuration > 0 || pendingImpulses.length > 0 || thumps.length > 0) scheduleRender();
      return triggered;
    },
    rollDice(seedValue?: number): number {
      const value = tabletopProps.rollD20(seedValue);
      lifecycleFx.tabletopToss("dice-roll", fastMode ? 0.38 : 0.84);
      const pos = tabletopProps.getDiceWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xe7cf9f, impactTier: "subtle" });
      scheduleRender();
      return value;
    },
    rollDie(sides: 4 | 6 | 8 | 10 | 12 | 20, seedValue?: number): number {
      const value = tabletopProps.rollDie(sides, seedValue);
      lifecycleFx.tabletopToss("dice-roll", fastMode ? 0.38 : 0.84);
      const pos = tabletopProps.getDiceWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xe7cf9f, impactTier: "subtle" });
      scheduleRender();
      return value;
    },
    flipCoin(forced?: "heads" | "tails"): "heads" | "tails" {
      const side = tabletopProps.flipCoin(forced);
      lifecycleFx.tabletopToss("coin-flip", fastMode ? 0.42 : 0.9);
      const pos = tabletopProps.getCoinWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xf4cf72, impactTier: "subtle" });
      scheduleRender();
      return side;
    },
    seatAt,
    setInspectionPointer(nx: number, ny: number): void {
      if (lifetime.disposed) return;
      const clampedX = Math.max(-1, Math.min(1, nx));
      const clampedY = Math.max(-1, Math.min(1, ny));
      if (
        Math.abs(inspectPointer.x - clampedX) < 1e-4 &&
        Math.abs(inspectPointer.y - clampedY) < 1e-4
      ) {
        return;
      }
      inspectPointer.x = clampedX;
      inspectPointer.y = clampedY;
      if (activeInspection) scheduleRender();
    },
    setPileScroll(scrollPosition: number): void {
      if (lifetime.disposed || !activePile || !latestState) return;
      const clamped = clampPhysicalPileScroll(scrollPosition, activePile.cards.length);
      if (Math.abs(activePileScroll - clamped) < 1e-4) return;
      activePileScroll = clamped;
      if (syncPhysicalPile(activePile, activeInspection, latestState, true)) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setPileHover(index: number | null): void {
      if (lifetime.disposed || !activePile || !latestState) return;
      if (activePileHoverIndex === index) return;
      activePileHoverIndex = index;
      if (syncPhysicalPile(activePile, activeInspection, latestState, true)) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setStackHover(stackHandle: string | null): void {
      if (lifetime.disposed || !activeStack || !latestState) return;
      if (activeStackHoverHandle === stackHandle) return;
      activeStackHoverHandle = stackHandle;
      if (
        syncPhysicalCastingAndStack(
          activeCasting,
          activeStack,
          activeInspection,
          latestState,
          new Set(lastCardsByKey.keys()),
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setStackScroll(scrollOffset: number): void {
      if (lifetime.disposed || !activeStack || !latestState) return;
      const clamped = clampPhysicalStackScroll(
        scrollOffset,
        activeStack.items.length,
        activeStack.visibleTitles,
      );
      if (activeStackScrollOffset === clamped) return;
      activeStackScrollOffset = clamped;
      if (
        syncPhysicalCastingAndStack(
          activeCasting,
          activeStack,
          activeInspection,
          latestState,
          new Set(lastCardsByKey.keys()),
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    onMovementLifecycle(listener: MovementLifecycleListener): () => void {
      return lifecycleBus.onLifecycle(listener);
    },
    onMovementPhase(
      phase: MovementLifecyclePhase,
      listener: MovementLifecycleListener,
    ): () => void {
      return lifecycleBus.onPhase(phase, listener);
    },
    onLifecycleAudio(listener: LifecycleAudioListener): () => void {
      return lifecycleFx.onAudioCue(listener);
    },
    playCardInteraction(action): void {
      if (hasHydratedInitialScene && !forceImmediateReconcile) lifecycleFx.playCardInteraction(action);
    },
    setOpeningHandHover(key: string | null): void {
      if (lifetime.disposed || !activeOpeningHand || !latestState) return;
      if (activeOpeningHoverKey === key) return;
      activeOpeningHoverKey = key;
      if (
        syncPhysicalOpeningHand(
          activeOpeningHand,
          activeInspection,
          latestState,
          new Set(lastCardsByKey.keys()),
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setOpeningHandDrag(drag: LivePhysicalOpeningHandDrag | null): void {
      if (lifetime.disposed || !activeOpeningHand || !latestState) return;
      activeOpeningDrag = drag;
      openingDragGrip = drag
        ? syncDragGripState(openingDragGrip, drag.key, drag.stageX, drag.stageY)
        : null;
      if (
        syncPhysicalOpeningHand(
          activeOpeningHand,
          activeInspection,
          latestState,
          new Set(lastCardsByKey.keys()),
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setDecisionHover(key: string | null): void {
      if (lifetime.disposed || !activeDecisionTray || !latestState) return;
      if (activeDecisionHoverKey === key) return;
      activeDecisionHoverKey = key;
      if (
        syncPhysicalDecisionTray(
          activeDecisionTray,
          activeInspection,
          latestState,
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setDecisionFocus(key: string | null): void {
      if (lifetime.disposed || !activeDecisionTray || !latestState) return;
      if (activeDecisionFocusKey === key) return;
      activeDecisionFocusKey = key;
      if (
        syncPhysicalDecisionTray(
          activeDecisionTray,
          activeInspection,
          latestState,
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    setDecisionDrag(drag: LivePhysicalDecisionDrag | null): void {
      if (lifetime.disposed || !activeDecisionTray || !latestState) return;
      activeDecisionDrag = drag;
      decisionDragGrip = drag
        ? syncDragGripState(decisionDragGrip, drag.key, drag.stageX, drag.stageY)
        : null;
      if (
        syncPhysicalDecisionTray(
          activeDecisionTray,
          activeInspection,
          latestState,
          true,
        )
      ) {
        materialsChanged = true;
        rebuildLayers();
      }
      forceProject = true;
      scheduleRender();
    },
    hasCardActor(key: string, visualId?: string | null): boolean {
      if (lifetime.disposed) return false;
      if (
        actors.has(key) ||
        pileActors.has(key) ||
        stackActors.has(key) ||
        openingActors.has(key) ||
        decisionActors.has(key) ||
        castingActor?.key === key ||
        pendingCastingHandoff?.key === key ||
        pendingHandHandoffs.has(key)
      ) {
        return true;
      }
      if (!visualId) return false;
      for (const actor of actors.values()) {
        if (actor.visualId === visualId) return true;
      }
      for (const actor of stackActors.values()) {
        if (actor.visualId === visualId) return true;
      }
      for (const actor of openingActors.values()) {
        if (actor.visualId === visualId) return true;
      }
      for (const actor of decisionActors.values()) {
        if (actor.visualId === visualId) return true;
      }
      if (castingActor?.visualId === visualId) return true;
      if (
        pendingCastingHandoff &&
        (pendingCastingHandoff.visualId === visualId ||
          pendingCastingHandoff.actor.visualId === visualId)
      ) {
        return true;
      }
      for (const entry of pendingHandHandoffs.values()) {
        if (entry.visualId === visualId || entry.actor.visualId === visualId) {
          return true;
        }
      }
      return false;
    },
    getProjectedCardRect(key: string): ProjectedCardRect | null {
      return lastProjectedRects.get(key) ?? null;
    },
    setSeatSealHover(
      seatId: string,
      tilt: { readonly x: number; readonly y: number } | null,
    ): void {
      if (lifetime.disposed || !seatSealsRig) return;
      if (seatSealsRig.setHoverTilt(seatId, tilt)) {
        scheduleRender();
      }
    },
    getCameraState(): LiveCameraSnapshot {
      return {
        pitchDeg: Number(THREE.MathUtils.radToDeg(cameraPose.pitch).toFixed(1)),
        distScale: Number((cameraPose.distance / tableCameraDistance(activeFovDeg)).toFixed(3)),
        fovDeg: Number(activeFovDeg.toFixed(1)),
        lookX: Number(cameraPose.x.toFixed(2)),
        lookZ: Number(cameraPose.z.toFixed(2)),
        cue: activeCameraCue,
        angleMode: activeCameraAngle,
        freeLook: freeLookEnabled,
      };
    },
    captureScreenshot,
    playAttacks(strikes) { return playAttacks(strikes); },
    playDepartures,
    getCardWorldPosition,
    getLibraryWorldPosition,
    getSeatWorldPosition,
    getTableCenter,
    prepareFace(url) {
      if (!lifetime.disposed && !urlTextures.has(url)) void loadFaceTexture(url);
    },
    dispose(): void {
      clearDecisionZonePanels();
      lifetime.dispose();
    },
    get disposed(): boolean {
      return lifetime.disposed;
    },
  };
}
