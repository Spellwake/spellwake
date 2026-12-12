import { CardLayers } from "./card-layers";
import { tableShadowUpdates } from "./table-shadows";
import { seatPets } from "./seat-pets";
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
import {
  CARD_HEIGHT,
  CARD_THICKNESS_SCALE,
  CARD_WIDTH,
  createCardSilhouette,
  createDeckStackBandGeometry,
  createMappedFaceGeometry,
  createRimGeometry,
  createSoftSleeveGeometries,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "spellwake-renderer-benchmark/card-geometry";
import { createSceneLifecycle } from "spellwake-renderer-benchmark/scene-lifecycle";
import {
  createPlaymatThreeTexture,
  resolvePlaymat,
  resolvePlaymatPbrProfile,
  type PlaymatPbrEdgeFamily,
  type PlaymatPbrProfile,
  type PlaymatPbrSurfaceFamily,
} from "spellwake-renderer-benchmark/playmats";
import type { PlaymatEffectSelection } from "spellwake-renderer-benchmark/playmat-effects";
import {
  cardWearTierSpec,
  createCardWearProfile,
  createCardWearTextures,
  createNestedSleeveStackPlate,
  createSleeveWearProfile,
  createSleeveWearTextures,
  createWornSleeveGeometries,
  normalizeWearSeed,
  patchCardFaceMaterial,
  patchSleeveBackMaterial,
  patchSleeveFrontMaterial,
  sleeveWearTierSpec,
  type CardWearUniforms,
  type SleeveWearUniforms,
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
import { createTabletopMicroDetailSet } from "./micro-detail-maps";
import { SceneVfxManager, type SceneEffectEvent } from "./vfx";
import {
  PATREON_SLEEVE_CONFIGS,
  PREMIUM_SLEEVE_CONFIGS,
  applyCollectorPbr,
  createSeamlessRigidToploaderGroup,
  isPatreonTierSlug,
  paintCosmeticSleeve2D,
  type CosmeticSleeve3DSpec,
} from "./cosmetic-sleeve-3d";
import { specialtyFinish, specialtyMaterial } from "./specialty-sleeve";
import {
  TabletopPropsRig,
  type TabletopDeckBoxColor,
  type TabletopDiceStyle,
} from "./tabletop-props";
import {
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
  /** Stable identity across views so cards glide smoothly instead of respawning. */
  key: string;
  kind: "card" | "back" | "library" | "graveyard";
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
  /** The server-selected sleeve or uncovered card back for this seat. */
  backSpec?: CosmeticSleeve3DSpec | null | undefined;
  clearHolder?: boolean | undefined;
  /** Dynamic card face image URL from catalogue/Scryfall, loaded on demand. */
  faceUrl?: string | undefined;
  /** Text fallback when faceUrl is absent or unavailable. */
  fallback?: LiveCardFallback | undefined;
  /** Active interaction highlight rim rendered directly in 3D. */
  rim?: LiveCardRim | null | undefined;
  /** Treatment of the actual visible printing, independent of card type. */
  print?: TablePrint | undefined;
};

export type LiveScenePlaymat = {
  seatId: string;
  /** Omitted by legacy views. Null explicitly selects the standard seat mat. */
  playmatId?: string | null | undefined;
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
  /** Smoothed horizontal drag velocity in px/frame for tactile card tilt. */
  velocityX: number;
  /** True once dragged past the play/cast threshold over the battlefield. */
  overPlayZone: boolean;
};

export type LiveTargetingFocus = {
  /** True while dragging a spell over the table, targeting, or declaring combat. */
  active: boolean;
  /** Pointer X in stage CSS pixels (camera gently glances toward where you aim). */
  pointerX: number;
  /** Pointer Y in stage CSS pixels. */
  pointerY: number;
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
  /** Currently grabbed hand card tracking the pointer in real time. */
  draggedCard?: LiveDraggedCard | null | undefined;
  /** Dynamic targeting/combat camera pull-back & glance that springs back when released. */
  targetingFocus?: LiveTargetingFocus | null | undefined;
  /** Active gameplay event cue for camera choreography. */
  cameraCue?: CameraEventCue | undefined;
  /** Optional DEV-mode live camera framing overrides. */
  cameraTuning?: LiveCameraTuning | null | undefined;
  hoveredKey: string | null;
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
  /** Base URL prefix where raster playmat artwork (`playmats/<slug>.jpg`) and 3D props live. */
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

export type LiveMatchSceneHandle = {
  update(state: LiveMatchSceneState): void;
  /** Hot-swap equipped cosmetics (sleeves, playmats, effects, deck box, dice) without tearing down WebGL. */
  setCosmetics(next: LiveMatchCosmeticsUpdate): void;
  setRoom(request: RoomMountRequest): Promise<SceneResult<{ roomId: string }>>;
  triggerEffect(event: SceneEffectEvent): boolean;
  /** Roll the real 3D polyhedral d20 seated beside the viewer's playmat. */
  rollDice(seedValue?: number): number;
  /** Roll any die from the player's equipped 3D polyhedral set (d4, d6, d8, d10, d12, d20). */
  rollDie(sides: 4 | 6 | 8 | 10 | 12 | 20, seedValue?: number): number;
  /** Flip the real 3D milled d2 coin seated beside the viewer's playmat. */
  flipCoin(forced?: "heads" | "tails"): "heads" | "tails";
  /** Inspect current camera framing state (used by DEV camera inspector). */
  getCameraState(): LiveCameraSnapshot;
  captureScreenshot(
    options?: SceneScreenshotOptions,
  ): SceneResult<SceneScreenshotResult>;
  getCardWorldPosition(key: string): { x: number; z: number } | null;
  dispose(): void;
  readonly disposed: boolean;
};

const FOV_DEG = 36;
const WORLD_TABLE_HEIGHT = 32;
const HAND_DEPTH = 3.2;
const PITCH_OVERVIEW = 0.08;
// Refined Option 3 high-angle Arena pitch (~74 deg down from horizontal) so far-side cards stay large and clear.
const PITCH_SEAT_CLASSIC = 0.28;
const PITCH_SEAT_ROOM = 0.44;
const MAX_STACK_PLATES = 56;
// Visually pack a Near Mint library/graveyard into overlapping hollow edge bands
// (exact physical stackHeight stays governed by MAX_STACK_PLATES).
const MAX_VISUAL_STACK_BANDS = 10;
const MAX_WORN_STACK_PLATES = 16;
const STACK_LAYER_STEP = 0.022 * CARD_THICKNESS_SCALE;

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
  playable: 0x7fe9e0,
  offered: 0x7fe9e0,
  teal: 0x7fe9e0,
  eligible: 0xf4ead2,
  command: 0xdcb47e,
  // Unified luminous Spellwake teal-blue across both spell targeting and combat.
  copper: 0x5ec7c4,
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
    scale: (cardWidthPx / safeH) * (WORLD_TABLE_HEIGHT / CARD_WIDTH),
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
    scale: (cardWidthPx / safeH) * (handH / CARD_WIDTH),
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
    zone === "hand" ? -0.08 : -Math.PI / 2,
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
  if (ctx) {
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

type CardActor = {
  key: string;
  zone: LiveSceneCard["zone"];
  group: THREE.Group;
  backMesh: THREE.Mesh;
  frontFilmLayer: THREE.Mesh;
  holder: THREE.Group | null;
  layers: THREE.Mesh[];
  faceMesh: THREE.Mesh;
  faceMaterial: THREE.MeshPhysicalMaterial;
  rimMesh: THREE.Mesh;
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
  faceDown: boolean;
  baseRotateDeg: number;
  baseBoardY: number;
  cardWidth: number;
  cardHeight: number;
  initialized: boolean;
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
  renderer.setPixelRatio(activeProfile.effectivePixelRatio);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping =
    THREE.AgXToneMapping ?? THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 0.96;
  renderer.shadowMap.enabled = activeProfile.shadowsEnabled;
  renderer.shadowMap.type = THREE.PCFShadowMap;

  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x0c0a08);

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

  // Keep near plane at 1.5 (safely closer than HAND_DEPTH = 3.2) and far at 260
  // for 3x higher 24-bit depth buffer precision across high-altitude Overview framing.
  const camera = new THREE.PerspectiveCamera(FOV_DEG, 1, 1.5, 260);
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

  const boardGroup = new THREE.Group();
  scene.add(boardGroup);

  const roomContainer = new THREE.Group();
  roomContainer.name = "spellwake-room-container";
  scene.add(roomContainer);

  const vfx = new SceneVfxManager();
  scene.add(vfx.group);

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
  const cardLayers = new CardLayers(new Set([handGroup]));
  const updateShadow = tableShadowUpdates(scene, new Set([camera]));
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

  // Procedural micro-detail PBR normal/roughness set (< 3 ms, zero network assets) for
  // tactile Near Mint matte sleeves, stacked deck ridges and beveled neoprene bases.
  const microDetail = createTabletopMicroDetailSet();
  ownTex(microDetail.matteSleeveNormal);
  ownTex(microDetail.matteSleeveRoughness);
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

  // Resolve equipped Card Effect and Sleeve Effect (Near Mint bypasses wear cleanly).
  const cardSpec = cardWearTierSpec(options.cardEffect?.tier ?? "nm");
  const sleeveSpec = sleeveWearTierSpec(options.sleeveEffect?.tier ?? "nm");
  const hasCardWear = cardSpec.wear > 0.001 || cardSpec.bend > 0.001;
  const hasSleeveWear =
    sleeveSpec.cornerBend > 0.001 ||
    sleeveSpec.grimeHaze > 0.001 ||
    sleeveSpec.lipWave > 0.001;
  const cardWearSeed = normalizeWearSeed(
    options.cardEffect?.seed,
    cardSpec.defaultSeed || 456,
  );
  const sleeveWearSeed = normalizeWearSeed(
    options.sleeveEffect?.seed,
    sleeveSpec.defaultSeed || 523,
  );
  const effectiveStackLayerStep =
    STACK_LAYER_STEP * (1 + (hasSleeveWear ? sleeveSpec.lipWave * 0.22 : 0));

  const cardShape = createCardSilhouette();
  const faceGeo = ownGeo(
    createMappedFaceGeometry(cardShape, CARD_WIDTH, CARD_HEIGHT, 6),
  );
  const sleeveGeos = createSoftSleeveGeometries("table");
  // Bake static card-local offsets into sleeve back and front film so both
  // share the actor's exact transform and batch into CardLayers InstancedMeshes.
  sleeveGeos.backFace.rotateY(Math.PI);
  sleeveGeos.backFace.translate(0, 0, -0.0265 * CARD_THICKNESS_SCALE);
  sleeveGeos.frontFilm.translate(0, 0, 0.024 * CARD_THICKNESS_SCALE);
  ownGeo(sleeveGeos.backFace);
  ownGeo(sleeveGeos.stock);
  ownGeo(sleeveGeos.seam);
  ownGeo(sleeveGeos.frontFilm);
  const rimGeo = ownGeo(createRimGeometry(0.085, 6));
  const commandRimGeo = ownGeo(createRimGeometry(0.045, 6));
  const sharedRimMaterials = Object.fromEntries(
    (Object.entries(RIM_COLORS) as Array<[LiveCardRim, number]>).map(
      ([rim, hex]) => [
        rim,
        ownMat(
          new THREE.MeshBasicMaterial({
            color: hex,
            transparent: true,
            opacity: rim === "command" ? 0.7 : 0.92,
            side: THREE.DoubleSide,
            toneMapped: false,
          }),
        ),
      ],
    ),
  ) as Record<LiveCardRim, THREE.MeshBasicMaterial>;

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
  const deckLayerGeo = ownGeo(
    sleeveWearProfile
      ? createNestedSleeveStackPlate(
          sleeveWearProfile,
          sleeveSpec.cornerBend,
          sleeveSpec.lipWave,
        )
      : createDeckStackBandGeometry(5),
  );

  const cardWearPack = hasCardWear
    ? createCardWearTextures(createCardWearProfile(cardWearSeed), false)
    : null;
  if (cardWearPack) {
    ownTex(cardWearPack.maskTex);
    ownTex(cardWearPack.normalTex);
  }
  const cardWearUniforms: CardWearUniforms | null = cardWearPack
    ? {
        wearAmount: { value: cardSpec.wear },
        bendAmount: { value: Math.min(cardSpec.bend, 0.14) },
        wearMask: { value: cardWearPack.maskTex },
      }
    : null;

  const sleeveWearFrontPack = sleeveWearProfile
    ? createSleeveWearTextures(sleeveWearProfile, false)
    : null;
  const sleeveWearBackPack = sleeveWearProfile
    ? createSleeveWearTextures(sleeveWearProfile, true)
    : null;
  if (sleeveWearFrontPack) {
    ownTex(sleeveWearFrontPack.maskTex);
    ownTex(sleeveWearFrontPack.normalTex);
  }
  if (sleeveWearBackPack) {
    ownTex(sleeveWearBackPack.maskTex);
    ownTex(sleeveWearBackPack.normalTex);
  }
  const sleeveWearUniforms: SleeveWearUniforms | null =
    sleeveWearFrontPack && sleeveWearBackPack
      ? {
          bend: { value: sleeveSpec.cornerBend },
          grime: { value: sleeveSpec.grimeHaze },
          maskFront: { value: sleeveWearFrontPack.maskTex },
          maskBack: { value: sleeveWearBackPack.maskTex },
        }
      : null;

  const useMatteSleeveGrain = (options.sleeveFinish ?? "matte") === "matte";
  const sleeveTintHex = resolveSleeveTintHex(options.sleeveSpec ?? null);
  const sleeveStockMat = ownMat(
    new THREE.MeshStandardMaterial({
      color: sleeveTintHex,
      roughness: useMatteSleeveGrain ? 0.68 : 0.42,
      normalMap: useMatteSleeveGrain ? microDetail.matteSleeveNormal : null,
      normalScale: new THREE.Vector2(0.14, 0.14),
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
      roughness: 0.52,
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
  if (sleeveWearUniforms && sleeveWearFrontPack) {
    patchSleeveFrontMaterial(
      sleeveFrontMat,
      sleeveWearUniforms,
      sleeveWearFrontPack.normalTex,
      sleeveSpec.cornerBend,
      sleeveSpec.grimeHaze,
    );
  }
  const deckLayerColor = new THREE.Color(0x202c3f);
  if (hasSleeveWear) {
    deckLayerColor.lerp(new THREE.Color(0x3a434f), sleeveSpec.grimeHaze * 0.45);
  }
  const deckLayerMat = ownMat(
    new THREE.MeshStandardMaterial({
      color: deckLayerColor,
      roughness: 0.72,
      normalMap: microDetail.deckStackEdgeNormal,
      normalScale: new THREE.Vector2(0.45, 0.45),
    }),
  );

  const textureLoader = new THREE.TextureLoader();
  textureLoader.setCrossOrigin("anonymous");
  const maxAnisotropy = Math.min(8, renderer.capabilities.getMaxAnisotropy());

  const applyMatteBackGrain = !sleeveWearUniforms && useMatteSleeveGrain;
  const sleeveBackMat = ownMat(
    new THREE.MeshPhysicalMaterial({
      color: 0x192538,
      roughness: sleeveWearUniforms ? 0.58 : useMatteSleeveGrain ? 0.64 : 0.34,
      normalMap: applyMatteBackGrain ? microDetail.matteSleeveNormal : null,
      normalScale: new THREE.Vector2(0.09, 0.09),
      roughnessMap: applyMatteBackGrain ? microDetail.matteSleeveRoughness : null,
      clearcoat: useMatteSleeveGrain ? 0.12 : 0.28,
      clearcoatRoughness: useMatteSleeveGrain ? 0.45 : 0.18,
      specularIntensity: 0.3,
      envMapIntensity: 0.28,
    }),
  );
  if (sleeveWearUniforms && sleeveWearBackPack) {
    patchSleeveBackMaterial(
      sleeveBackMat,
      sleeveWearUniforms,
      sleeveWearBackPack.normalTex,
      sleeveSpec.cornerBend,
      sleeveSpec.grimeHaze,
    );
  }

  let dirty = true;
  let rafId = 0;
  let lastTick = 0;
  let currentPitch = PITCH_SEAT_CLASSIC;
  let targetPitch = PITCH_SEAT_CLASSIC;
  let currentDistScale = 1.04;
  let targetDistScale = 1.04;
  let currentLookX = 0;
  let targetLookX = 0;
  let camLookXVel = 0;
  let currentLookZ = 0;
  let targetLookZ = 0;
  let camLookZVel = 0;
  let currentYaw = 0;
  let targetYaw = 0;
  // Always-on edge-resistance peek + Vaul-style discrete seat detent snapping during targeting.
  let detentSeatId: string | null = null;
  let lastExplicitFocusedSeatId: string | null = null;
  let edgeDwellDir: string | null = null;
  let edgeDwellSec = 0;
  let snapCooldownSec = 0;
  let edgePeekActive = false;
  let targetingActiveNow = false;
  let targetingSideDir = 1;
  let targetingPointerNorm = { x: 0, y: 0 };
  let detentMats: Array<{ seatId: string; cx: number; cz: number; mh: number }> = [];
  let currentStage = { width: 0, height: 0 };
  let reducedMotion = false;
  let fastMode = false;
  let activeCameraCue: CameraEventCue = "idle";
  let activeFovDeg = FOV_DEG;
  let currentFovDeg = FOV_DEG;
  let targetFovDeg = FOV_DEG;
  let cardinalFacingDeg = 0;
  let shakeAge = 0;
  let shakeDuration = 0;
  let shakeStrength = 0;
  let latestState: LiveMatchSceneState | null = null;
  let lastChairTargetKey = "";
  const lastCardsByKey = new Map<string, LiveSceneCard>();
  const lastHandIndexByKey = new Map<string, number>();
  let loadedRoom: LoadedRoomInstance | null = null;
  let roomLoadAbort: AbortController | null = null;
  let hasSnappedInitialCamera = false;
  let pendingPlaymatLoads = 0;
  let reportedPlaymatsReady = false;
  let seatPlaymatWorldPoses: SeatPlaymatWorldPose[] = [];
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
    onUpdate: () => scheduleRender(),
  });
  boardGroup.add(tabletopProps.group);
  const companions = seatPets(
    scene,
    canvas,
    camera,
    activePlaymatAssetBaseUrl ?? "/",
    scheduleRender,
  );

  // Real 3D portrait seals resting directly on the walnut tabletop (zero pedestals/auras).
  const seatSealsRig = options.sealGlbBaseUrl
    ? new SeatSeals3DRig({
        glbBaseUrl: options.sealGlbBaseUrl,
        buildGems: options.buildSealGems,
        onDirty: () => scheduleRender(),
      })
    : null;
  if (seatSealsRig) {
    scene.add(seatSealsRig.group);
  }

  // Lightweight smoothed telemetry counters
  let metricsFrameCount = 0;
  let metricsCpuSum = 0;
  let metricsWindowStart = performance.now();

  const urlTextures = new Map<string, THREE.Texture>();
  const urlPending = new Map<string, Promise<THREE.Texture | null>>();
  const fallbackTextures = new Map<string, THREE.Texture>();
  const actors = new Map<string, CardActor>();
  const seatPlaymatGroup = new THREE.Group();
  seatPlaymatGroup.name = "spellwake-seat-playmats";
  scene.add(seatPlaymatGroup);
  const PLAYMAT_UNIT_W = 24 / 14;
  const PLAYMAT_UNIT_H = 1;
  const PLAYMAT_CORNER_R = 0.036;
  const seatMatShape = new THREE.Shape();
  {
    const hx = PLAYMAT_UNIT_W / 2;
    const hy = PLAYMAT_UNIT_H / 2;
    const r = PLAYMAT_CORNER_R;
    seatMatShape.moveTo(-hx + r, -hy);
    seatMatShape.lineTo(hx - r, -hy);
    seatMatShape.quadraticCurveTo(hx, -hy, hx, -hy + r);
    seatMatShape.lineTo(hx, hy - r);
    seatMatShape.quadraticCurveTo(hx, hy, hx - r, hy);
    seatMatShape.lineTo(-hx + r, hy);
    seatMatShape.quadraticCurveTo(-hx, hy, -hx, hy - r);
    seatMatShape.lineTo(-hx, -hy + r);
    seatMatShape.quadraticCurveTo(-hx, -hy, -hx + r, -hy);
  }
  const seatMatTopGeo = ownGeo(
    createMappedFaceGeometry(seatMatShape, PLAYMAT_UNIT_W, PLAYMAT_UNIT_H),
  );
  const seatMatUv = seatMatTopGeo.getAttribute("uv");
  if (seatMatUv) {
    seatMatTopGeo.setAttribute(
      "uv2",
      new THREE.BufferAttribute(new Float32Array(seatMatUv.array), 2),
    );
  }
  const seatMatBaseGeo = ownGeo(
    new THREE.ExtrudeGeometry(seatMatShape, {
      depth: 0.06,
      bevelEnabled: true,
      bevelThickness: 0.012,
      bevelSize: 0.004,
      bevelSegments: 3,
      curveSegments: 12,
    }),
  );
  const seatMatBaseMat = ownMat(
    new THREE.MeshStandardMaterial({
      color: 0x0e1116,
      roughness: 0.92,
      metalness: 0.02,
      normalMap: microDetail.neopreneRubberNormal,
      normalScale: new THREE.Vector2(0.32, 0.32),
      polygonOffset: true,
      polygonOffsetFactor: 4,
      polygonOffsetUnits: 4,
    }),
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

  function syncEnvironmentAndLighting(): void {
    keyLight.shadow.needsUpdate = true;
    const hasRoom = loadedRoom !== null;
    const isBaked = activeLightingMode === "baked";

    shadowCatcher.visible = hasRoom && isBaked && activeProfile.shadowsEnabled;

    renderer.setPixelRatio(activeProfile.effectivePixelRatio);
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
      case "patreon-procedural":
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

  function applySleeveAppearance(): void {
    const spec = activeSleeveSpec;
    const isMatte = activeSleeveFinish === "matte";
    const tintHex = resolveSleeveTintHex(spec);
    const fk = spec?.finishKind;

    sleeveStockMat.color.setHex(tintHex);
    sleeveStockMat.roughness = isMatte ? 0.68 : 0.36;
    sleeveStockMat.normalMap = isMatte ? microDetail.matteSleeveNormal : null;
    sleeveStockMat.needsUpdate = true;

    const nextSeamColor = new THREE.Color(tintHex).multiplyScalar(1.1);
    if (hasSleeveWear) {
      nextSeamColor.lerp(
        new THREE.Color(0x4a525c),
        sleeveSpec.grimeHaze * 0.25,
      );
    }
    sleeveSeamMat.color.copy(nextSeamColor);
    sleeveSeamMat.roughness = isMatte ? 0.54 : 0.22;
    sleeveSeamMat.needsUpdate = true;

    const allowMatteBack = !sleeveWearUniforms && isMatte;
    const premiumCfg =
      fk === "premium-pbr" && spec?.premiumSlug
        ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug]
        : null;
    const patreonCfg =
      fk === "patreon-procedural" && spec?.patreonTier
        ? PATREON_SLEEVE_CONFIGS[spec.patreonTier]
        : fk === "bare-card" && isPatreonTierSlug(spec?.defaultBackStyle)
          ? PATREON_SLEEVE_CONFIGS[spec.defaultBackStyle]
          : null;
    const isHolo =
      spec?.premiumSlug === "prismatic_holo" ||
      spec?.premiumSlug === "opaline_nacre" ||
      spec?.premiumSlug === "cathedral_stained" ||
      Boolean(patreonCfg?.isHolo);
    const isMetallic =
      fk === "premium-pbr" ||
      fk === "patreon-procedural" ||
      spec?.defaultBackStyle === "spellwake-gilded-store" ||
      isPatreonTierSlug(spec?.defaultBackStyle);
    const isGloss =
      !isMatte ||
      (premiumCfg !== null && !premiumCfg.isMatte) ||
      (patreonCfg !== null && !patreonCfg.isMatte);
    const isToploader = fk === "clear-rigid-toploader";

    sleeveBackMat.roughness = sleeveWearUniforms
      ? 0.58
      : isMetallic
        ? 0.28
        : isGloss
          ? 0.16
          : 0.64;
    sleeveBackMat.metalness = isMetallic ? 0.45 : isHolo ? 0.35 : 0.02;
    sleeveBackMat.normalMap = sleeveWearBackPack?.normalTex ??
      (allowMatteBack ? microDetail.matteSleeveNormal : null);
    sleeveBackMat.roughnessMap = allowMatteBack
      ? microDetail.matteSleeveRoughness
      : null;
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
    sleeveFrontMat.opacity = isToploader ? 0.14 : hasSleeveWear ? 0.04 : 0.035;
    sleeveFrontMat.color.setHex(
      isToploader ? 0xeef6ff : hasSleeveWear ? 0xf4f8ff : 0xffffff,
    );
    sleeveFrontMat.needsUpdate = true;
  }

  applySleeveAppearance();

  // A missing seat selection never borrows the viewer's reverse. Undefined
  // denotes the local selection, which can change during a studio preview.
  let holderTemplate: THREE.Group | null = null;
  const collectorLight = { uTime: { value: 0 } };
  const panelLoader = new THREE.TextureLoader(new THREE.LoadingManager(
    () => scheduleRender(),
    undefined,
    (url) => console.error("Unable to load sleeve texture", url),
  ));
  const pendingBack = ownMat(new THREE.MeshBasicMaterial({ visible: false }));
  const backMaterials = new Map<string, {
    material: THREE.Material;
    cancel?: () => void;
  }>();
  function backMaterial(seatSpec: CosmeticSleeve3DSpec | null | undefined) {
    const local = seatSpec === undefined;
    const spec = local ? activeBackSpec : seatSpec;
    if (!spec) return pendingBack;
    const pressed = specialtyFinish(spec.premiumSlug);
    const collector = spec.defaultBackStyle === "spellwake-gilded-store"
      ? "spellwake_gilded_flagship"
      : spec.premiumSlug;
    const worn = local && sleeveWearUniforms;
    const key = collector && worn ? "worn:" + spec.id : spec.id;
    const cached = backMaterials.get(key);
    if (cached) {
      if (!collector && local && cached.material instanceof THREE.MeshPhysicalMaterial) {
        return localBack(cached.material.map);
      }
      return cached.material;
    }
    if (pressed) {
      const load = (url: string) => {
        const texture = ownTex(panelLoader.load(url));
        texture.anisotropy = maxAnisotropy;
        return texture;
      };
      const material = ownMat(specialtyMaterial(
        pressed.mode,
        load(pressed.path + ".svg"),
        load(pressed.path + ".png"),
        local ? sleeveWearUniforms : null,
      ));
      backMaterials.set(key, { material });
      return material;
    }
    if (collector) {
      const material = ownMat(new THREE.MeshPhysicalMaterial());
      applyCollectorPbr(material, collector, panelLoader, ownTex, collectorLight);
      if (worn) {
        const optics = material.onBeforeCompile;
        const opticsKey = material.customProgramCacheKey();
        material.onBeforeCompile = (shader, renderer) => {
          optics(shader, renderer);
          sleeveBackMat.onBeforeCompile(shader, renderer);
        };
        material.customProgramCacheKey = () => opticsKey + sleeveBackMat.customProgramCacheKey();
      }
      backMaterials.set(key, { material });
      return material;
    }
    const panel = document.createElement("canvas");
    panel.width = 600;
    panel.height = 840;
    const ctx = panel.getContext("2d");
    if (!ctx) return pendingBack;
    const texture = ownTex(new THREE.CanvasTexture(panel));
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.anisotropy = maxAnisotropy;
    const matte = spec.finishKind.endsWith("matte");
    const material = ownMat(new THREE.MeshPhysicalMaterial({
      map: texture,
      roughness: matte ? 0.64 : 0.34,
      normalMap: matte ? microDetail.matteSleeveNormal : null,
      normalScale: new THREE.Vector2(0.09, 0.09),
      clearcoat: matte ? 0.12 : 0.28,
      specularIntensity: 0.3,
      envMapIntensity: 0.28,
    }));
    const cancel = paintCosmeticSleeve2D(ctx, panel.width, panel.height, spec, {
      magicBackUrl: options.magicBackUrl,
      onReady: () => {
        if (lifetime.disposed) return;
        texture.needsUpdate = true;
        scheduleRender();
      },
    });
    backMaterials.set(key, { material, cancel });
    return local ? localBack(texture) : material;
  }

  function localBack(map: THREE.Texture | null) {
    if (sleeveBackMat.map !== map) {
      sleeveBackMat.color.setHex(0xffffff);
      sleeveBackMat.map = map;
      sleeveBackMat.needsUpdate = true;
    }
    return sleeveBackMat;
  }

  const MAX_URL_TEXTURES = 240;
  const MAX_FALLBACK_TEXTURES = 120;

  function evictOldestUnusedTexture(
    cache: Map<string, THREE.Texture>,
    maxEntries: number,
  ): void {
    if (cache.size < maxEntries) return;
    const inUse = new Set<THREE.Texture>();
    for (const actor of actors.values()) {
      if (actor.faceMaterial.map) inUse.add(actor.faceMaterial.map);
    }
    for (const [key, tex] of cache.entries()) {
      if (cache.size < maxEntries) break;
      if (inUse.has(tex)) continue;
      cache.delete(key);
      ownedTextures.delete(tex);
      tex.dispose();
    }
  }

  function fallbackTextureFor(fallback: LiveCardFallback): THREE.Texture {
    const cacheKey = `${fallback.name}|${fallback.typeLine ?? ""}|${fallback.stats ?? ""}`;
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
  ): void {
    const bind = (texture: THREE.Texture | null): void => {
      if (
        !texture || lifetime.disposed || actors.get(actor.key) !== actor ||
        actor.faceSourceKey !== sourceKey || actor.faceMaterial.map === texture
      ) return;
      actor.faceMaterial.map = texture;
      actor.faceMaterial.color.setHex(0xffffff);
      actor.faceMaterial.needsUpdate = true;
      if (print && print.finish !== "nonfoil") {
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
    let promise = urlPending.get(url);
    if (!promise) {
      promise = textureLoader
        .loadAsync(url)
        .then((rawTex) => {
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
        })
        .catch((error: unknown) => {
          if (!lifetime.disposed) console.error("Card face failed to load", error);
          return null;
        })
        .finally(() => urlPending.delete(url));
      urlPending.set(url, promise);
    }
    void promise.then(bind);
  }

  function createActor(card: LiveSceneCard): CardActor {
    const group = new THREE.Group();
    const layers: THREE.Mesh[] = [];

    const activeWornSleeve =
      card.kind === "library" ? wornDeckSleeveGeos : wornBoardSleeveGeos;
    let sleeveBackMesh: THREE.Mesh;
    if (activeWornSleeve) {
      const sleeveSeamMesh = new THREE.Mesh(
        activeWornSleeve.seam,
        sleeveSeamMat,
      );
      layers.push(sleeveSeamMesh);

      sleeveBackMesh = new THREE.Mesh(
        activeWornSleeve.backFace,
        sleeveBackMat,
      );
      sleeveBackMesh.castShadow = card.zone !== "hand";
      sleeveBackMesh.receiveShadow = card.zone !== "hand";
      layers.push(sleeveBackMesh);
    } else {
      const sleeveStockMesh = new THREE.Mesh(sleeveGeos.stock, sleeveStockMat);
      sleeveStockMesh.castShadow = card.zone !== "hand";
      sleeveStockMesh.receiveShadow = card.zone !== "hand";
      layers.push(sleeveStockMesh);

      const sleeveSeamMesh = new THREE.Mesh(sleeveGeos.seam, sleeveSeamMat);
      layers.push(sleeveSeamMesh);

      sleeveBackMesh = new THREE.Mesh(sleeveGeos.backFace, sleeveBackMat);
      layers.push(sleeveBackMesh);
    }

    const faceMaterial = ownMat(
      new THREE.MeshPhysicalMaterial({
        color: 0xd8d0be,
        roughness: hasCardWear ? 0.48 : 0.78,
        metalness: 0,
        specularIntensity: hasCardWear ? 0.24 : 0.1,
        clearcoat: hasCardWear ? 0.1 : 0.02,
        clearcoatRoughness: hasCardWear ? 0.34 : 0.6,
        envMapIntensity: hasCardWear ? 0.3 : 0.12,
        polygonOffset: true,
        polygonOffsetFactor: -2,
        polygonOffsetUnits: -2,
      }),
    );
    if (cardWearUniforms && cardWearPack) {
      patchCardFaceMaterial(
        faceMaterial,
        cardWearUniforms,
        cardWearPack.normalTex,
        cardSpec.wear,
        Math.min(cardSpec.bend, 0.14),
      );
    }
    const faceMesh = new THREE.Mesh(faceGeo, faceMaterial);
    faceMesh.position.z = 0.0096 * CARD_THICKNESS_SCALE;
    group.add(faceMesh);

    const frontFilmMesh = new THREE.Mesh(
      activeWornSleeve ? activeWornSleeve.frontFilm : sleeveGeos.frontFilm,
      sleeveFrontMat,
    );
    if (activeWornSleeve) {
      frontFilmMesh.renderOrder = 3;
    }
    layers.push(frontFilmMesh);

    const rimMesh = new THREE.Mesh(rimGeo, sharedRimMaterials.playable);
    rimMesh.position.z = -0.022 * CARD_THICKNESS_SCALE;
    rimMesh.visible = false;
    group.add(rimMesh);

    return {
      key: card.key,
      zone: card.zone,
      group,
      layers,
      backMesh: sleeveBackMesh,
      frontFilmLayer: frontFilmMesh,
      holder: null,
      faceMesh,
      faceMaterial,
      rimMesh,
      stackMesh: null,
      stackCount: 0,
      stackFaceDown: false,
      faceSourceKey: "",
      targetPosition: new THREE.Vector3(),
      posVel: new THREE.Vector3(),
      targetQuaternion: new THREE.Quaternion(),
      targetScale: 1,
      currentScale: 1,
      faceDown: card.kind === "back" || card.kind === "library",
      baseRotateDeg: card.rotateDeg,
      baseBoardY: 0.175,
      cardWidth: SLEEVE_WIDTH,
      cardHeight: SLEEVE_HEIGHT,
      initialized: false,
    };
  }

  function syncStack(actor: CardActor, card: LiveSceneCard): void {
    const desiredPlates =
      (card.kind === "library" || card.kind === "graveyard") &&
      (card.count ?? 1) > 1
        ? Math.min(Math.max(0, (card.count ?? 1) - 1), MAX_STACK_PLATES)
        : 0;
    const faceDown = card.kind === "back" || card.kind === "library";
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

    const usesHollowBands = !sleeveWearProfile;
    const maxInstances = usesHollowBands
      ? MAX_VISUAL_STACK_BANDS
      : MAX_WORN_STACK_PLATES;
    const visualCount = Math.min(desiredPlates, maxInstances);

    let inst = actor.stackMesh;
    if (!inst) {
      inst = new THREE.InstancedMesh(deckLayerGeo, deckLayerMat, maxInstances);
      inst.castShadow = true;
      inst.receiveShadow = true;
      actor.group.add(inst);
      actor.stackMesh = inst;
    }
    inst.visible = true;
    inst.count = visualCount;

    const stackDir = faceDown ? 1 : -1;
    const totalDepth = desiredPlates * effectiveStackLayerStep;
    const jitterScale = hasSleeveWear ? 1 + sleeveSpec.cornerBend * 1.15 : 1;
    const startZ = 0.024 + effectiveStackLayerStep * 0.5;
    if (usesHollowBands) {
      // Slightly overlap adjacent hollow bands along Z so jittered layers never show hairline gaps.
      const bandDepth = (totalDepth / visualCount) * 1.06;
      for (let i = 0; i < visualCount; i++) {
        const sampleIdx = Math.round(((i + 0.5) / visualCount) * desiredPlates);
        const j = stackJitter(sampleIdx);
        const centerDist = startZ + ((i + 0.5) / visualCount) * totalDepth;
        _stackDummy.position.set(
          j.dx * jitterScale,
          j.dz * jitterScale,
          stackDir * centerDist,
        );
        _stackDummy.rotation.set(0, 0, j.rot * jitterScale);
        _stackDummy.scale.set(1, 1, bandDepth);
        _stackDummy.updateMatrix();
        inst.setMatrixAt(i, _stackDummy.matrix);
      }
    } else {
      for (let i = 0; i < visualCount; i++) {
        const sampleIdx =
          visualCount === 1
            ? 0
            : Math.round((i / (visualCount - 1)) * (desiredPlates - 1));
        const j = stackJitter(sampleIdx);
        const centerDist =
          0.024 + ((sampleIdx + 1) * effectiveStackLayerStep);
        _stackDummy.position.set(
          j.dx * jitterScale,
          j.dz * jitterScale,
          stackDir * centerDist,
        );
        _stackDummy.rotation.set(0, 0, j.rot * jitterScale);
        _stackDummy.scale.set(1, 1, 1);
        _stackDummy.updateMatrix();
        inst.setMatrixAt(i, _stackDummy.matrix);
      }
    }
    _stackDummy.scale.set(1, 1, 1);
    inst.instanceMatrix.needsUpdate = true;
    inst.computeBoundingSphere();
  }

  function updateCameraTransform(
    pitch: number,
    distScale: number,
    lookX: number,
    lookZ: number,
    yaw = 0,
    shakeX = 0,
    shakeY = 0,
  ): void {
    const dist = tableCameraDistance(activeFovDeg) * distScale;
    const horiz = dist * Math.sin(pitch);
    camera.position.set(
      lookX + horiz * Math.sin(yaw) + shakeX,
      dist * Math.cos(pitch) + shakeY,
      lookZ + horiz * Math.cos(yaw),
    );
    camera.up.set(0, 1, 0);
    camera.lookAt(lookX + shakeX * 0.35, 0, lookZ);
    camera.updateMatrixWorld(true);
  }

  function applyState(state: LiveMatchSceneState): void {
    const prevState = latestState;
    latestState = state;
    reducedMotion = state.reducedMotion;
    fastMode = Boolean(state.fastMode);
    activeCameraCue = state.cameraCue ?? "idle";
    const { width, height } = state.stage;
    if (width <= 0 || height <= 0) return;

    // Fast path when only hoveredKey changes: update only the previously and newly
    // hovered cards instead of re-syncing playmats, chairs, seals, shingling, and batches.
    const isHoverOnlyUpdate =
      prevState !== null &&
      prevState.cards === state.cards &&
      prevState.playmats === state.playmats &&
      prevState.seatSeals === state.seatSeals &&
      prevState.seatPets === state.seatPets &&
      prevState.draggedCard === state.draggedCard &&
      !state.draggedCard &&
      prevState.targetingFocus === state.targetingFocus &&
      prevState.tilted === state.tilted &&
      prevState.roomReversed === state.roomReversed &&
      prevState.focusedSeatId === state.focusedSeatId &&
      prevState.cameraCue === state.cameraCue &&
      prevState.cameraTuning === state.cameraTuning &&
      prevState.reducedMotion === state.reducedMotion &&
      prevState.fastMode === state.fastMode &&
      prevState.seatCount === state.seatCount &&
      prevState.graphicsQuality === state.graphicsQuality &&
      prevState.lightingMode === state.lightingMode &&
      prevState.cameraAngle === state.cameraAngle &&
      prevState.freeLook === state.freeLook &&
      prevState.stage.width === width &&
      prevState.stage.height === height;

    if (isHoverOnlyUpdate) {
      if (prevState.hoveredKey === state.hoveredKey) return;
      const keysToUpdate = [prevState.hoveredKey, state.hoveredKey];
      for (const key of keysToUpdate) {
        if (!key) continue;
        const actor = actors.get(key);
        const card = lastCardsByKey.get(key);
        if (!actor || !card) continue;
        const isHovered = state.hoveredKey === key;
        if (card.zone === "hand") {
          const mapped = stageToHandLocal(
            card.x,
            card.y,
            card.width,
            state.stage,
            FOV_DEG,
            HAND_DEPTH,
          );
          const handIdx = lastHandIndexByKey.get(card.key) ?? 0;
          const liftY = isHovered ? CARD_HEIGHT * mapped.scale * 0.3 : 0;
          const liftZ = isHovered ? 0.18 : 0;
          const scaleMult = isHovered ? 1.14 : 1;
          const rotDeg = isHovered ? card.rotateDeg * 0.12 : card.rotateDeg;
          actor.targetPosition.set(
            mapped.x,
            mapped.y + liftY,
            -HAND_DEPTH + handIdx * 0.008 + liftZ,
          );
          actor.targetScale = mapped.scale * scaleMult;
          actor.targetQuaternion.copy(
            cardTargetQuaternion("hand", actor.faceDown, rotDeg),
          );
        } else {
          actor.targetPosition.y = actor.baseBoardY + (isHovered ? 0.16 : 0);
          boardShadowCheckNeeded = true;
        }
        if (reducedMotion) {
          actor.posVel.set(0, 0, 0);
          actor.group.position.copy(actor.targetPosition);
          actor.group.quaternion.copy(actor.targetQuaternion);
          actor.currentScale = actor.targetScale;
          actor.group.scale.setScalar(actor.currentScale);
        }
      }
      forceProject = true;
      scheduleRender();
      return;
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
    tabletopProps.configure({ reducedMotion, fastMode });

    if (nextFreeLook !== freeLookEnabled) {
      freeLookEnabled = nextFreeLook;
      orbitControls.enabled = freeLookEnabled;
      handGroup.visible = !freeLookEnabled;
      if (freeLookEnabled) {
        orbitControls.target.set(0, 0, 0);
        orbitControls.update();
      }
    }

    const fovChanged = Math.abs(nextFov - activeFovDeg) > 0.05;
    if (
      width !== currentStage.width ||
      height !== currentStage.height ||
      fovChanged
    ) {
      currentStage = { width, height };
      activeFovDeg = nextFov;
      renderer.setSize(width, height, false);
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
    }

    const seatPitch =
      activeCameraAngle === "room" && loadedRoom
        ? PITCH_SEAT_ROOM
        : PITCH_SEAT_CLASSIC;
    const focusedMat =
      (state.focusedSeatId
        ? state.playmats?.find((m) => m.seatId === state.focusedSeatId)
        : null) ??
      state.playmats?.[0] ??
      null;
    const safeWForCam = Math.max(1, width);
    const safeHForCam = Math.max(1, height);
    const worldWForCam = WORLD_TABLE_HEIGHT * (safeWForCam / safeHForCam);
    const focusedMatW = focusedMat
      ? (focusedMat.width / safeWForCam) * worldWForCam
      : 21;
    const focusedMatH = focusedMat
      ? (focusedMat.height / safeHForCam) * WORLD_TABLE_HEIGHT
      : 12.25;
    const focusedMatCx = focusedMat
      ? (focusedMat.x / safeWForCam - 0.5) * worldWForCam
      : 0;
    const focusedMatCz = focusedMat
      ? (focusedMat.y / safeHForCam - 0.5) * WORLD_TABLE_HEIGHT
      : 6.6;
    const baseCamDist = tableCameraDistance(activeFovDeg);
    const halfFovTan = Math.tan(THREE.MathUtils.degToRad(activeFovDeg) * 0.5);
    const duel = state.tilted && state.playmats?.length === 2;
    const distForMatH = (focusedMatH / 0.76) / (2 * halfFovTan);
    const distForMatW =
      (focusedMatW / 0.92) / (2 * halfFovTan * Math.max(0.5, camera.aspect));
    const singleSeatDistScale = THREE.MathUtils.clamp(
      Math.max(distForMatH, distForMatW) / baseCamDist,
      0.42,
      0.92,
    );

    // Compute exact 3D world bounding box across ALL playmats for full-proportion Overview & 1v1 Dual framing
    // and populate the discrete seat detent table for Vaul-style pull-to-snap targeting.
    let minMatX = Infinity;
    let maxMatX = -Infinity;
    let minMatZ = Infinity;
    let maxMatZ = -Infinity;
    detentMats = [];
    for (const matSpec of state.playmats ?? []) {
      const mcx = (matSpec.x / safeWForCam - 0.5) * worldWForCam;
      const mcz = (matSpec.y / safeHForCam - 0.5) * WORLD_TABLE_HEIGHT;
      const mmw = (matSpec.width / safeWForCam) * worldWForCam;
      const mmh = (matSpec.height / safeHForCam) * WORLD_TABLE_HEIGHT;
      detentMats.push({ seatId: matSpec.seatId, cx: mcx, cz: mcz, mh: mmh });
      minMatX = Math.min(minMatX, mcx - mmw / 2);
      maxMatX = Math.max(maxMatX, mcx + mmw / 2);
      minMatZ = Math.min(minMatZ, mcz - mmh / 2);
      maxMatZ = Math.max(maxMatZ, mcz + mmh / 2);
    }
    const hasOverviewBounds =
      Number.isFinite(minMatX) &&
      Number.isFinite(maxMatX) &&
      Number.isFinite(minMatZ) &&
      Number.isFinite(maxMatZ);
    const overviewBoundsW = hasOverviewBounds ? Math.max(12, maxMatX - minMatX) : 44;
    const overviewBoundsH = hasOverviewBounds ? Math.max(12, maxMatZ - minMatZ) : 24;
    const overviewCenterX = hasOverviewBounds ? (minMatX + maxMatX) / 2 : 0;
    const overviewCenterZ = hasOverviewBounds ? (minMatZ + maxMatZ) / 2 : 0;

    // Fit the four playable lanes between the header and the hand. Only
    // Overview needs to include the outer edges, chairs and portrait seals.
    const shortLandscape = width > height && height <= 500;
    const duelScale = Math.max(
      focusedMatH / (shortLandscape ? 0.48 : 0.63),
      focusedMatW / (camera.aspect * 0.815),
    ) / WORLD_TABLE_HEIGHT;
    const seatedMatDistScale = duel ? duelScale : singleSeatDistScale;
    const overviewPitchBase = THREE.MathUtils.clamp(
      PITCH_OVERVIEW + (state.cameraTuning?.pitchOffsetRad ?? 0),
      0.02,
      0.45,
    );
    const overviewTuneDist = state.cameraTuning?.distScaleMult ?? 1;
    // Natural crisp bird's-eye framing of the ENTIRE dining table + all playmats + chairs
    // (ceiling & chandeliers automatically cut away above head height in Overview).
    const overviewFovDeg = Math.max(activeFovDeg, 42);
    const overviewHalfTan = Math.tan(THREE.MathUtils.degToRad(overviewFovDeg) * 0.5);
    const overviewDistW =
      (overviewBoundsW / 0.84) /
      (2 * overviewHalfTan * Math.max(0.5, camera.aspect));
    const overviewDistH = (overviewBoundsH / 0.68) / (2 * overviewHalfTan);
    const overviewDistScale = THREE.MathUtils.clamp(
      (Math.max(overviewDistW, overviewDistH) * overviewTuneDist) / baseCamDist,
      0.88,
      2.1,
    );

    // Event-driven camera choreography offsets (subtle, grounded, readable, never disorienting)
    let cuePitchDelta = 0;
    let cueDistMult = 1;
    let cueLookX = 0;
    let cueLookZ = 0;
    if (!reducedMotion && state.tilted) {
      switch (activeCameraCue) {
        case "mulligan":
          cuePitchDelta = -0.05;
          cueDistMult = 0.94;
          cueLookZ = 1.05;
          break;
        case "stack":
          cuePitchDelta = -0.025;
          cueDistMult = 1.05;
          cueLookX = -1.35;
          break;
        case "combat-attackers":
        case "combat-blockers":
          cuePitchDelta = -0.065;
          cueDistMult = 1.07;
          cueLookZ = -2.25;
          break;
        case "damage":
          cuePitchDelta = -0.05;
          cueDistMult = 1.03;
          cueLookZ = -1.6;
          break;
        case "inspect":
          cueDistMult = 0.97;
          break;
        case "victory":
        case "defeat":
          cuePitchDelta = 0.08;
          cueDistMult = 1.18;
          cueLookZ = -1.4;
          break;
        default:
          break;
      }
    }

    const tune = state.cameraTuning;
    const tunePitch = tune?.pitchOffsetRad ?? 0;
    const tuneDist = tune?.distScaleMult ?? 1;
    const tuneLookX = tune?.lookXOffset ?? 0;
    const tuneLookZ = tune?.lookZOffset ?? 0;

    const targeting = state.targetingFocus;
    const hasEdgePointer = Boolean(state.tilted && targeting && !duel);
    const targetingActive = Boolean(state.tilted && targeting?.active && !duel);
    const desiredYaw = 0;
    const sideDir = 1;
    const restingLookX = duel ? overviewCenterX : focusedMatCx;
    const restingLookZ = duel
      ? overviewCenterZ + focusedMatH * (shortLandscape ? 0 : focusedMat?.isViewer ? 0.105 : -0.015)
      : focusedMatCz < -0.5
        ? focusedMatCz - focusedMatH * 0.1
        : focusedMatCz + focusedMatH * 0.03;
    const explicitSeatChanged =
      (state.focusedSeatId ?? null) !== lastExplicitFocusedSeatId;
    lastExplicitFocusedSeatId = state.focusedSeatId ?? null;
    if (hasEdgePointer && targeting) {
      if (explicitSeatChanged) {
        detentSeatId = state.focusedSeatId ?? focusedMat?.seatId ?? null;
        edgeDwellDir = null;
        edgeDwellSec = 0;
        snapCooldownSec = 0;
      } else if (targetingActive && !targetingActiveNow) {
        detentSeatId = detentSeatId ?? state.focusedSeatId ?? focusedMat?.seatId ?? null;
        edgeDwellDir = null;
        edgeDwellSec = 0;
        snapCooldownSec = 0;
      } else if (!targetingActive) {
        // When no cast, combat declaration, or stack spell is active, return calmly to your focused seat.
        detentSeatId = state.focusedSeatId ?? focusedMat?.seatId ?? null;
        edgeDwellDir = null;
        edgeDwellSec = 0;
        snapCooldownSec = 0;
      }
      edgePeekActive = true;
      targetingActiveNow = targetingActive;
      targetingSideDir = sideDir;
      targetingPointerNorm = {
        x: THREE.MathUtils.clamp(targeting.pointerX / safeWForCam - 0.5, -0.5, 0.5),
        y: THREE.MathUtils.clamp(targeting.pointerY / safeHForCam - 0.5, -0.5, 0.5),
      };
      targetPitch = THREE.MathUtils.clamp(
        seatPitch + (targetingActive ? 0 : cuePitchDelta) + tunePitch,
        0.02,
        1.05,
      );
      targetDistScale =
        seatedMatDistScale * (targetingActive ? 1 : cueDistMult) * tuneDist;
      targetFovDeg = activeFovDeg;
      targetYaw = desiredYaw;
      const activeDetent =
        detentMats.find((m) => m.seatId === detentSeatId) ??
        detentMats.find((m) => m.seatId === state.focusedSeatId) ??
        null;
      targetLookX =
        (activeDetent ? activeDetent.cx : restingLookX) +
        (targetingActive ? 0 : sideDir * cueLookX) +
        tuneLookX;
      targetLookZ =
        (activeDetent
          ? activeDetent.cz + sideDir * activeDetent.mh * 0.02
          : restingLookZ) +
        (targetingActive ? 0 : sideDir * cueLookZ) +
        tuneLookZ;
    } else if (state.tilted) {
      edgePeekActive = false;
      targetingActiveNow = false;
      detentSeatId = null;
      edgeDwellDir = null;
      edgeDwellSec = 0;
      snapCooldownSec = 0;
      // Resting seated view zoomed squarely onto the focused seat's physical playmat from their chair.
      targetPitch = THREE.MathUtils.clamp(
        seatPitch + cuePitchDelta + tunePitch,
        0.02,
        1.05,
      );
      targetDistScale = seatedMatDistScale * cueDistMult * tuneDist;
      targetFovDeg = activeFovDeg;
      targetYaw = desiredYaw;
      targetLookX = restingLookX + sideDir * cueLookX + tuneLookX;
      targetLookZ = restingLookZ + sideDir * cueLookZ + tuneLookZ;
    } else {
      edgePeekActive = false;
      targetingActiveNow = false;
      detentSeatId = null;
      edgeDwellDir = null;
      edgeDwellSec = 0;
      snapCooldownSec = 0;
      // Table Overview: camera stays strictly below the room ceiling & chandelier,
      // smoothly widening FOV so every full-size 24"x14" playmat fills the table cleanly.
      targetPitch = overviewPitchBase;
      targetDistScale = overviewDistScale;
      targetFovDeg = overviewFovDeg;
      targetYaw = 0;
      targetLookX = overviewCenterX + tuneLookX;
      targetLookZ = overviewCenterZ + 1.8 + tuneLookZ;
    }
    if (reducedMotion && !freeLookEnabled) {
      currentPitch = targetPitch;
      currentDistScale = targetDistScale;
      currentFovDeg = targetFovDeg;
      currentLookX = targetLookX;
      currentLookZ = targetLookZ;
      currentYaw = targetYaw;
    }
    if (!freeLookEnabled) {
      if (Math.abs(camera.fov - currentFovDeg) > 0.02) {
        camera.fov = currentFovDeg;
        camera.updateProjectionMatrix();
      }
      const handFovScale =
        Math.tan(THREE.MathUtils.degToRad(currentFovDeg) * 0.5) /
        Math.tan(THREE.MathUtils.degToRad(FOV_DEG) * 0.5);
      // Scale only X and Y (keeping Z fixed at -HAND_DEPTH) so hand cards stay 100%
      // identical in screen size and position across seated view and Overview!
      handGroup.scale.set(handFovScale, handFovScale, 1);
      updateCameraTransform(
        currentPitch,
        currentDistScale,
        currentLookX,
        currentLookZ,
        currentYaw,
      );
    }

    // Sync physical 3D playmats resting cleanly on the walnut tabletop for every visible seat.
    const activePlaymats = new Set<string>();
    const playmatChairTargets: Array<{ worldX: number; worldZ: number }> = [];
    seatPlaymatWorldPoses = [];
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
      let entry = seatPlaymats.get(matSpec.seatId);
      if (
        !entry ||
        entry.seatIndex !== matSpec.seatIndex ||
        entry.playmatId !== matSpec.playmatId ||
        entry.isViewer !== matSpec.isViewer ||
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
            scheduleRender();
          }
          // Wait for sibling seats to register even when the compositor is synchronous.
          if (pendingPlaymatLoads === 0) queueMicrotask(reportPlaymatsReady);
        };
        const {
          texture: rawTex,
          metallicTexture: rawMetallicTex,
          cancel: cancelArt,
        } = createPlaymatThreeTexture(resolvedSpec, {
          assetBaseUrl: activePlaymatAssetBaseUrl ?? "/",
          effect: matSpec.isViewer ? activePlaymatEffect : undefined,
          onReady: () => {
            group.visible = true;
            finishPlaymatLoad(true);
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

        const isHeroMarble = pbrProfile.heroSlug === "obsidian_and_gold_marble";
        const mat = ownMat(
          new THREE.MeshPhysicalMaterial({
            map: tex,
            normalScale: new THREE.Vector2(
              pbrProfile.normalScale,
              pbrProfile.normalScale,
            ),
            roughness: 1.0,
            metalness: isHeroMarble || metallicTex ? 1.0 : 0.0,
            ...(isHeroMarble
              ? {
                  normalMap: loadPlaymatDirectTex(
                    `${assetBase}materials/playmats/obsidian_and_gold_marble_normal.png`,
                    false,
                  ),
                  metalnessMap: loadPlaymatDirectTex(
                    `${assetBase}materials/playmats/obsidian_and_gold_marble_metallic.png`,
                    false,
                  ),
                  roughnessMap: loadPlaymatDirectTex(
                    `${assetBase}materials/playmats/obsidian_and_gold_marble_roughness.png`,
                    false,
                  ),
                  aoMap: loadPlaymatDirectTex(
                    `${assetBase}materials/playmats/obsidian_and_gold_marble_ao.png`,
                    false,
                  ),
                }
              : metallicTex
                ? { metalnessMap: metallicTex }
                : {}),
            aoMapIntensity: pbrProfile.aoMapIntensity,
            clearcoat: pbrProfile.clearcoat,
            clearcoatRoughness: pbrProfile.clearcoatRoughness,
            sheen: pbrProfile.sheen,
            sheenRoughness: 0.45,
            sheenColor: new THREE.Color(pbrProfile.sheenColor),
            polygonOffset: true,
            polygonOffsetFactor: 2,
            polygonOffsetUnits: 2,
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
        if (!isHeroMarble) {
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
            scheduleRender();
          });
        }
        // True physical 3D rounded-corner neoprene playmat: beveled rubber base + UV-mapped rounded top.
        const baseMesh = new THREE.Mesh(seatMatBaseGeo, seatMatBaseMat);
        baseMesh.rotation.x = -Math.PI / 2;
        baseMesh.position.y = 0.002;
        baseMesh.castShadow = true;
        baseMesh.receiveShadow = true;
        const topMesh = new THREE.Mesh(seatMatTopGeo, mat);
        topMesh.rotation.x = -Math.PI / 2;
        topMesh.position.y = 0.076;
        topMesh.receiveShadow = true;
        group.add(baseMesh, topMesh);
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
          cosmeticVersion: playmatCosmeticVersion,
        };
        seatPlaymats.set(matSpec.seatId, entry);
      }
      entry.group.position.set(cx, 0.002, cz);
      entry.group.scale.set(
        Math.max(0.5, mw) / PLAYMAT_UNIT_W,
        1,
        Math.max(0.5, mh) / PLAYMAT_UNIT_H,
      );
    }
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
    reportPlaymatsReady();

    const activeKeys = new Set<string>();
    lastCardsByKey.clear();
    lastHandIndexByKey.clear();
    let handCount = 0;
    for (const card of state.cards) {
      lastCardsByKey.set(card.key, card);
      if (card.zone === "hand") {
        lastHandIndexByKey.set(card.key, handCount++);
      }
    }
    const dragged = state.draggedCard ?? null;
    // Track placed battlefield card bounds so overlapping cards shingle cleanly above each other.
    const placedTableRects: Array<{
      minX: number;
      maxX: number;
      minZ: number;
      maxZ: number;
      topY: number;
    }> = [];
    let layersDirty = false;

    for (const card of state.cards) {
      activeKeys.add(card.key);
      let actor = actors.get(card.key);
      if (!actor) {
        actor = createActor(card);
        actors.set(card.key, actor);
        layersDirty = true;
      }

      const desiredParent = card.zone === "hand" ? handGroup : boardGroup;
      if (actor.group.parent !== desiredParent) {
        desiredParent.add(actor.group);
        actor.zone = card.zone;
        actor.initialized = false;
        layersDirty = true;
      }

      const faceDown = card.kind === "back" || card.kind === "library";
      actor.faceDown = faceDown;
      const nextBackMat = backMaterial(card.backSpec);
      if (actor.backMesh.material !== nextBackMat) {
        actor.backMesh.material = nextBackMat;
        layersDirty = true;
      }
      if (actor.backMesh.visible !== faceDown) {
        actor.backMesh.visible = faceDown;
        layersDirty = true;
      }
      if (actor.frontFilmLayer.visible !== !faceDown) {
        actor.frontFilmLayer.visible = !faceDown;
        layersDirty = true;
      }
      const clearHolder = card.backSpec === undefined
        ? activeSleeveSpec?.finishKind === "clear-rigid-toploader"
        : card.clearHolder;
      if (clearHolder && !actor.holder) {
        holderTemplate ??= createSeamlessRigidToploaderGroup(ownGeo, ownMat);
        actor.holder = holderTemplate.clone();
        actor.holder.scale.set(1.03, 1.03, CARD_THICKNESS_SCALE);
        actor.group.add(actor.holder);
      }
      if (actor.holder) actor.holder.visible = Boolean(clearHolder);
      actor.faceMesh.visible = !faceDown;

      // The same pile can reveal successive copies of one scan with different finishes.
      const nextSourceKey = faceDown ? "" : card.faceUrl
        ? [
            card.faceUrl,
            card.print?.finish,
            card.print?.neonColor,
            card.print?.patternKind,
            card.print?.borderColor,
          ].join("|")
        : `text:${card.fallback?.name ?? ""}:${card.fallback?.stats ?? ""}`;
      if (actor.faceSourceKey !== nextSourceKey) {
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.faceSourceKey = nextSourceKey;
        actor.faceMaterial.map = !faceDown && !card.faceUrl && card.fallback
          ? fallbackTextureFor(card.fallback)
          : null;
        actor.faceMaterial.color.setHex(actor.faceMaterial.map ? 0xffffff : 0xd8d0be);
        actor.faceMaterial.needsUpdate = true;
        if (!faceDown && card.faceUrl) {
          requestFaceTexture(card.faceUrl, actor, nextSourceKey, card.print);
        }
      }

      const isDragged = dragged !== null && dragged.key === card.key;
      const commandEdge = card.rim === "command" && !isDragged;
      actor.rimMesh.geometry = commandEdge ? commandRimGeo : rimGeo;
      if (isDragged && dragged.overPlayZone) {
        actor.rimMesh.material = sharedRimMaterials.teal;
        actor.rimMesh.visible = true;
      } else if (card.rim) {
        actor.rimMesh.material = sharedRimMaterials[card.rim];
        actor.rimMesh.visible = true;
      } else {
        actor.rimMesh.visible = false;
      }

      syncStack(actor, card);

      const isHovered = !isDragged && state.hoveredKey === card.key;
      if (card.zone === "hand") {
        if (isDragged) {
          const mapped = stageToHandLocal(
            dragged.x,
            dragged.y,
            card.width,
            state.stage,
            FOV_DEG,
            HAND_DEPTH,
          );
          const tiltZ = THREE.MathUtils.clamp(-dragged.velocityX * 0.45, -16, 16);
          const baseQuat = cardTargetQuaternion("hand", faceDown, tiltZ);
          if (dragged.overPlayZone) {
            const forwardPitch = new THREE.Quaternion().setFromAxisAngle(
              new THREE.Vector3(1, 0, 0),
              -0.34,
            );
            baseQuat.multiply(forwardPitch);
          }
          actor.targetPosition.set(mapped.x, mapped.y, -HAND_DEPTH + 0.36);
          actor.targetScale = mapped.scale * (dragged.overPlayZone ? 1.06 : 1.14);
          actor.targetQuaternion.copy(baseQuat);
        } else {
          const mapped = stageToHandLocal(
            card.x,
            card.y,
            card.width,
            state.stage,
            FOV_DEG,
            HAND_DEPTH,
          );
          const handIdx = lastHandIndexByKey.get(card.key) ?? 0;
          const liftY = isHovered ? CARD_HEIGHT * mapped.scale * 0.3 : 0;
          const liftZ = isHovered ? 0.18 : 0;
          const scaleMult = isHovered ? 1.14 : 1;
          const rotDeg = isHovered ? card.rotateDeg * 0.12 : card.rotateDeg;
          actor.targetPosition.set(
            mapped.x,
            mapped.y + liftY,
            -HAND_DEPTH + handIdx * 0.008 + liftZ,
          );
          actor.targetScale = mapped.scale * scaleMult;
          actor.targetQuaternion.copy(
            cardTargetQuaternion("hand", faceDown, rotDeg),
          );
        }
      } else {
        const mapped = stageToTableWorld(
          card.x,
          card.y,
          card.width,
          state.stage,
        );
        const stackHeight =
          actor.stackCount * effectiveStackLayerStep * mapped.scale;
        const hoverLift = isHovered ? 0.16 : 0;
        const tapped = Math.abs(card.rotateDeg % 180) > 45;
        const halfW = ((tapped ? SLEEVE_HEIGHT : SLEEVE_WIDTH) * mapped.scale) / 2;
        const halfH = ((tapped ? SLEEVE_WIDTH : SLEEVE_HEIGHT) * mapped.scale) / 2;
        const minX = mapped.x - halfW;
        const maxX = mapped.x + halfW;
        const minZ = mapped.z - halfH;
        const maxZ = mapped.z + halfH;
        let baseY = 0.175;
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
        const shingleStep = 0.068 * mapped.scale;
        actor.baseBoardY = baseY + stackHeight;
        const layerY = actor.baseBoardY + hoverLift;
        placedTableRects.push({
          minX,
          maxX,
          minZ,
          maxZ,
          topY: baseY + stackHeight + shingleStep,
        });
        actor.targetPosition.set(mapped.x, layerY, mapped.z);
        actor.targetScale = mapped.scale;
        actor.baseRotateDeg = card.rotateDeg;
        // Snap tabletop cards cleanly to the nearest N/E/W/S cardinal facing toward the camera.
        const viewRotateDeg = card.rotateDeg + cardinalFacingDeg;
        actor.targetQuaternion.copy(
          cardTargetQuaternion(card.zone, faceDown, viewRotateDeg),
        );
      }

      if (!actor.initialized || reducedMotion) {
        actor.group.position.copy(actor.targetPosition);
        actor.group.quaternion.copy(actor.targetQuaternion);
        actor.currentScale = actor.targetScale;
        actor.group.scale.setScalar(actor.currentScale);
        actor.initialized = true;
      }
    }

    for (const [key, actor] of actors) {
      if (activeKeys.has(key)) continue;
      actor.group.removeFromParent();
      if (actor.stackMesh) {
        actor.stackMesh.dispose();
        actor.stackMesh = null;
      }
      actor.releaseFoil?.();
      ownedMaterials.delete(actor.faceMaterial);
      actor.faceMaterial.dispose();
      actors.delete(key);
      layersDirty = true;
    }
    if (layersDirty) {
      cardLayers.rebuild(actors.values());
    }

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
    for (const [key, actor] of actors) {
      if (freeLookEnabled && actor.zone === "hand") continue;
      if (!actor.group.visible) {
        actor.group.updateWorldMatrix(true, false);
      }
      const hw = actor.cardWidth / 2;
      const hh = actor.cardHeight / 2;
      const z = (actor.faceDown ? -0.0265 : 0.015) * CARD_THICKNESS_SCALE;
      corners[0]!.set(-hw, -hh, z);
      corners[1]!.set(hw, -hh, z);
      corners[2]!.set(hw, hh, z);
      corners[3]!.set(-hw, hh, z);

      let minX = Infinity;
      let maxX = -Infinity;
      let minY = Infinity;
      let maxY = -Infinity;
      let allBehindCamera = true;
      for (const corner of corners) {
        corner.applyMatrix4(actor.group.matrixWorld).project(camera);
        if (corner.z <= 1.0) allBehindCamera = false;
        const sx = (corner.x * 0.5 + 0.5) * width;
        const sy = (0.5 - corner.y * 0.5) * height;
        if (sx < minX) minX = sx;
        if (sx > maxX) maxX = sx;
        if (sy < minY) minY = sy;
        if (sy > maxY) maxY = sy;
      }
      if (allBehindCamera || !Number.isFinite(minX) || !Number.isFinite(maxX)) {
        continue;
      }
      const rectW = Math.max(1, maxX - minX);
      const rectH = Math.max(1, maxY - minY);
      rects.set(key, {
        left: minX,
        top: minY,
        width: rectW,
        height: rectH,
        centerX: (minX + maxX) / 2,
        centerY: (minY + maxY) / 2,
      });
    }
    const labelPt = corners[0]!;
    const sealEdgePt = corners[1]!;
    for (const { seatId, cx, cz, mh } of seatPlaymatWorldPoses) {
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
          const diamPx = Math.max(36, Math.round(Math.abs(ex - sx) * 2));
          const rect = {
            left: sx - diamPx / 2,
            top: sy - diamPx / 2,
            width: diamPx,
            height: diamPx,
            centerX: sx,
            centerY: sy,
          };
          rects.set(`seat-label:${seatId}`, rect);
          rects.set(`seat-board:${seatId}`, rect);
        }
        continue;
      }

      // Fallback anchor when 3D seals are not mounted (pushed cleanly behind lands/playmat).
      const pushedZ = cz < 0 ? cz - mh * 0.66 : cz + mh * 0.66;
      labelPt.set(cx, 0.25, pushedZ).project(camera);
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
        rects.set(`seat-label:${seatId}`, rect);
        rects.set(`seat-board:${seatId}`, rect);
      }
    }
    onProject(rects);
  }

  function renderFrame(now: number): void {
    rafId = 0;
    if (lifetime.disposed || waitingForRoom) return;

    const frameCpuStart = performance.now();
    playmatGlintTime.value = now * 0.001;
    const dt = Math.min(0.05, Math.max(0.001, (now - lastTick) / 1000));
    lastTick = now;
    const dampSpeed = fastMode ? 21 : 10.5;
    const alpha = reducedMotion ? 1 : 1 - Math.exp(-dampSpeed * dt);

    let animating = false;
    let handMoved = false;
    let boardMoved = false;
    let cameraMoved = false;
    if (seatSealsRig?.update(now * 0.001, reducedMotion)) {
      animating = true;
      boardMoved = true;
    }

    let shakeX = 0;
    let shakeY = 0;
    if (shakeDuration > 0 && shakeAge < shakeDuration && !reducedMotion) {
      shakeAge += dt;
      const u = Math.min(1, shakeAge / shakeDuration);
      const decay = Math.pow(1 - u, 2);
      const freq = 42;
      shakeX = Math.sin(shakeAge * freq) * shakeStrength * decay;
      shakeY = Math.cos(shakeAge * freq * 1.37) * shakeStrength * 0.65 * decay;
      cameraMoved = true;
      if (u < 1) {
        animating = true;
      } else {
        shakeDuration = 0;
        shakeStrength = 0;
      }
    }

    if (freeLookEnabled) {
      orbitControls.update();
      cameraMoved = true;
    } else {
      const prevPitch = currentPitch;
      const prevDist = currentDistScale;
      const prevLookX = currentLookX;
      const prevLookZ = currentLookZ;
      const prevYaw = currentYaw;
      const prevFov = currentFovDeg;
      // Dedicated calm, steady camera damping across pitch, zoom, yaw, and FOV so
      // every camera transition feels grounded and unhurried instead of jumpy.
      const camLerpSpeed = fastMode ? 6.5 : 3.4;
      const camAlpha = reducedMotion ? 1 : 1 - Math.exp(-camLerpSpeed * dt);
      if (Math.abs(targetPitch - currentPitch) > 0.0005) {
        currentPitch = THREE.MathUtils.lerp(currentPitch, targetPitch, camAlpha);
        animating = true;
      } else {
        currentPitch = targetPitch;
      }
      if (Math.abs(targetDistScale - currentDistScale) > 0.0005) {
        currentDistScale = THREE.MathUtils.lerp(
          currentDistScale,
          targetDistScale,
          camAlpha,
        );
        animating = true;
      } else {
        currentDistScale = targetDistScale;
      }
      // Always-on edge-resistance peek + Vaul-style discrete seat detent snapping during targeting:
      // - In normal play (`edgePeekActive && !targetingActiveNow`): pushing near an edge
      //   leans smoothly with tactile resistance toward neighboring seats without swapping boards.
      // - During targeting (`targetingActiveNow`): the exact same weighted edge resistance builds
      //   before committing a deliberate, smooth glide-snap to the neighboring seat's board.
      if (edgePeekActive && detentMats.length > 0) {
        if (snapCooldownSec > 0) {
          snapCooldownSec = Math.max(0, snapCooldownSec - dt);
        }
        const cur =
          detentMats.find((m) => m.seatId === detentSeatId) ?? detentMats[0]!;
        const nx = targetingPointerNorm.x;
        const ny = targetingPointerNorm.y;
        // Ergonomic screen edge zones matching the DEV "Edge Pan Zones" overlay:
        // Left/Right: tighter outer 9% (|nx| > 0.41)
        // Top: top 22% (ny < -0.28), reaching 100% pull by y = 6% (ny = -0.44) cleanly inside the viewport
        // Bottom: bottom 16% (ny > 0.34)
        const dirX = nx < -0.41 ? -1 : nx > 0.41 ? 1 : 0;
        const dirY = ny < -0.28 ? -1 : ny > 0.34 ? 1 : 0;
        const pX =
          dirX !== 0 ? Math.min(1, (Math.abs(nx) - 0.41) / 0.08) : 0;
        const pY =
          dirY < 0
            ? Math.min(1, (-0.28 - ny) / 0.16)
            : dirY > 0
              ? Math.min(1, (ny - 0.34) / 0.14)
              : 0;
        const worldDx = targetingSideDir * dirX;
        const worldDz = targetingSideDir * dirY;

        let neighbor: (typeof detentMats)[number] | null = null;
        if (dirX !== 0 || dirY !== 0) {
          const others = detentMats.filter((m) => m.seatId !== cur.seatId);
          if (worldDx !== 0 && worldDz !== 0) {
            const diag = others.filter(
              (m) =>
                (m.cx - cur.cx) * worldDx > 3 && (m.cz - cur.cz) * worldDz > 3,
            );
            diag.sort(
              (a, b) =>
                Math.hypot(a.cx - cur.cx, a.cz - cur.cz) -
                Math.hypot(b.cx - cur.cx, b.cz - cur.cz),
            );
            neighbor = diag[0] ?? null;
          }
          if (!neighbor && worldDx !== 0) {
            const sameRow = others.filter(
              (m) =>
                (m.cx - cur.cx) * worldDx > 3 && Math.abs(m.cz - cur.cz) < 4,
            );
            const pool =
              sameRow.length > 0
                ? sameRow
                : others.filter((m) => (m.cx - cur.cx) * worldDx > 3);
            pool.sort(
              (a, b) =>
                Math.hypot(a.cx - cur.cx, a.cz - cur.cz) -
                Math.hypot(b.cx - cur.cx, b.cz - cur.cz),
            );
            neighbor = pool[0] ?? null;
          }
          if (!neighbor && worldDz !== 0) {
            const across = others.filter((m) => (m.cz - cur.cz) * worldDz > 3);
            across.sort(
              (a, b) =>
                Math.abs(a.cx - cur.cx) - Math.abs(b.cx - cur.cx) ||
                Math.abs(a.cz - cur.cz) - Math.abs(b.cz - cur.cz),
            );
            neighbor = across[0] ?? null;
          }
        }

        let peekX = 0;
        let peekZ = 0;
        if (neighbor) {
          const p = Math.max(pX, pY);
          // Quadratic-entry hyperbolic resistance curve: starts whisper-soft at the
          // edge threshold and builds tactile, unmistakable resistance toward the bezel.
          const q = p * p;
          const resist = q / (q + 0.42);
          peekX = THREE.MathUtils.clamp(
            (neighbor.cx - cur.cx) * 0.24 * resist,
            -4.8,
            4.8,
          );
          peekZ = THREE.MathUtils.clamp(
            (neighbor.cz - cur.cz) * 0.25 * resist,
            -3.8,
            3.8,
          );
          if (targetingActiveNow) {
            if (snapCooldownSec <= 0) {
              const dirKey = `${dirX},${dirY}`;
              if (edgeDwellDir === dirKey) {
                edgeDwellSec += dt * (0.45 + p * 0.95);
              } else {
                edgeDwellDir = dirKey;
                edgeDwellSec = dt * 0.5;
              }
              animating = true;
              // Require sustained intentional push against the resistance before snapping.
              if (edgeDwellSec >= 0.62 || (p > 0.92 && edgeDwellSec >= 0.42)) {
                detentSeatId = neighbor.seatId;
                edgeDwellDir = null;
                edgeDwellSec = 0;
                snapCooldownSec = 0.72;
                peekX = 0;
                peekZ = 0;
              }
            } else {
              animating = true;
            }
          }
        } else {
          edgeDwellDir = null;
          edgeDwellSec = 0;
          if (dirX === 0 && dirY === 0) {
            snapCooldownSec = Math.min(snapCooldownSec, 0.12);
          }
        }

        const activeDetent =
          detentMats.find((m) => m.seatId === detentSeatId) ?? cur;
        const tuneX = latestState?.cameraTuning?.lookXOffset ?? 0;
        const tuneZ = latestState?.cameraTuning?.lookZOffset ?? 0;
        targetLookX = activeDetent.cx + peekX + tuneX;
        targetLookZ =
          activeDetent.cz +
          targetingSideDir * activeDetent.mh * 0.02 +
          peekZ +
          tuneZ;
      }

      // Second-order critically damped momentum spring for camera pan: slow, steady,
      // and deeply grounded so every resistance lean and seat transition feels unhurried.
      if (reducedMotion) {
        currentLookX = targetLookX;
        currentLookZ = targetLookZ;
        camLookXVel = 0;
        camLookZVel = 0;
      } else {
        const camStiff = fastMode ? 38 : 18;
        const camDamp = fastMode ? 12.8 : 9.0;
        if (
          Math.abs(targetLookX - currentLookX) > 0.002 ||
          Math.abs(camLookXVel) > 0.01
        ) {
          const forceX = (targetLookX - currentLookX) * camStiff - camLookXVel * camDamp;
          camLookXVel += forceX * dt;
          currentLookX += camLookXVel * dt;
          animating = true;
        } else {
          currentLookX = targetLookX;
          camLookXVel = 0;
        }
        if (
          Math.abs(targetLookZ - currentLookZ) > 0.002 ||
          Math.abs(camLookZVel) > 0.01
        ) {
          const forceZ = (targetLookZ - currentLookZ) * camStiff - camLookZVel * camDamp;
          camLookZVel += forceZ * dt;
          currentLookZ += camLookZVel * dt;
          animating = true;
        } else {
          currentLookZ = targetLookZ;
          camLookZVel = 0;
        }
      }
      if (Math.abs(targetYaw - currentYaw) > 0.001) {
        currentYaw = THREE.MathUtils.lerp(currentYaw, targetYaw, camAlpha);
        animating = true;
      } else {
        currentYaw = targetYaw;
      }
      if (Math.abs(targetFovDeg - currentFovDeg) > 0.03) {
        currentFovDeg = THREE.MathUtils.lerp(currentFovDeg, targetFovDeg, camAlpha);
        animating = true;
      } else {
        currentFovDeg = targetFovDeg;
      }
      if (Math.abs(camera.fov - currentFovDeg) > 0.02) {
        camera.fov = currentFovDeg;
        camera.updateProjectionMatrix();
      }
      const handFovScale =
        Math.tan(THREE.MathUtils.degToRad(currentFovDeg) * 0.5) /
        Math.tan(THREE.MathUtils.degToRad(FOV_DEG) * 0.5);
      // Scale only X and Y (keeping Z fixed at -HAND_DEPTH) so hand cards stay 100%
      // identical in screen size and position across seated view and Overview!
      handGroup.scale.set(handFovScale, handFovScale, 1);
      // Instant N/E/W/S cardinal flip whenever the camera crosses a 45-degree quadrant
      // so tabletop cards snap upright toward the camera instead of visibly spinning.
      const nextCardinalDeg = Math.round(currentYaw / (Math.PI / 2)) * 90;
      if (nextCardinalDeg !== cardinalFacingDeg) {
        cardinalFacingDeg = nextCardinalDeg;
        for (const actor of actors.values()) {
          if (actor.zone === "hand") continue;
          const snapped = cardTargetQuaternion(
            actor.zone,
            actor.faceDown,
            actor.baseRotateDeg + cardinalFacingDeg,
          );
          actor.targetQuaternion.copy(snapped);
          actor.group.quaternion.copy(snapped);
        }
      }
      if (
        prevPitch !== currentPitch ||
        prevDist !== currentDistScale ||
        prevLookX !== currentLookX ||
        prevLookZ !== currentLookZ ||
        prevYaw !== currentYaw ||
        prevFov !== currentFovDeg
      ) {
        cameraMoved = true;
      }
      if (cameraMoved || forceProject) {
        updateCameraTransform(
          currentPitch,
          currentDistScale,
          currentLookX,
          currentLookZ,
          currentYaw,
          shakeX,
          shakeY,
        );
        loadedRoom?.setOverheadCutaway(
          camera.position.y > 26 || latestState?.tilted === false,
        );
      }
    }

    const draggedKeyNow = latestState?.draggedCard?.key ?? null;
    const cardStiff = fastMode ? 220 : 120;
    const cardDamp = fastMode ? 29.5 : 21.8;
    for (const actor of actors.values()) {
      const isActivelyDragged = draggedKeyNow === actor.key;
      const isHandActor = actor.group.parent === handGroup;
      let actorMoved = false;
      if (reducedMotion || isActivelyDragged) {
        actor.posVel.set(0, 0, 0);
        if (actor.group.position.distanceToSquared(actor.targetPosition) > 1e-5) {
          actor.group.position.lerp(
            actor.targetPosition,
            reducedMotion ? 1 : Math.min(1, alpha * 1.4),
          );
          animating = true;
          actorMoved = true;
        } else if (!actor.group.position.equals(actor.targetPosition)) {
          actor.group.position.copy(actor.targetPosition);
          actorMoved = true;
        }
      } else if (
        actor.group.position.distanceToSquared(actor.targetPosition) > 1e-5 ||
        actor.posVel.lengthSq() > 1e-4
      ) {
        // Second-order momentum spring so hand hovers and card travel build velocity
        // smoothly from rest and glide cleanly into place without feeling jumpy.
        const ax =
          (actor.targetPosition.x - actor.group.position.x) * cardStiff -
          actor.posVel.x * cardDamp;
        const ay =
          (actor.targetPosition.y - actor.group.position.y) * cardStiff -
          actor.posVel.y * cardDamp;
        const az =
          (actor.targetPosition.z - actor.group.position.z) * cardStiff -
          actor.posVel.z * cardDamp;
        actor.posVel.x += ax * dt;
        actor.posVel.y += ay * dt;
        actor.posVel.z += az * dt;
        actor.group.position.x += actor.posVel.x * dt;
        actor.group.position.y += actor.posVel.y * dt;
        actor.group.position.z += actor.posVel.z * dt;
        animating = true;
        actorMoved = true;
      } else if (
        !actor.group.position.equals(actor.targetPosition) ||
        actor.posVel.lengthSq() > 0
      ) {
        actor.group.position.copy(actor.targetPosition);
        actor.posVel.set(0, 0, 0);
        actorMoved = true;
      }

      if (actor.group.quaternion.angleTo(actor.targetQuaternion) > 0.001) {
        actor.group.quaternion.slerp(actor.targetQuaternion, alpha);
        animating = true;
        actorMoved = true;
      } else if (!actor.group.quaternion.equals(actor.targetQuaternion)) {
        actor.group.quaternion.copy(actor.targetQuaternion);
        actorMoved = true;
      }

      if (Math.abs(actor.targetScale - actor.currentScale) > 0.0005) {
        actor.currentScale = THREE.MathUtils.lerp(
          actor.currentScale,
          actor.targetScale,
          alpha,
        );
        actor.group.scale.setScalar(actor.currentScale);
        animating = true;
        actorMoved = true;
      } else if (actor.currentScale !== actor.targetScale) {
        actor.currentScale = actor.targetScale;
        actor.group.scale.setScalar(actor.currentScale);
        actorMoved = true;
      }

      if (actorMoved) {
        if (isHandActor) handMoved = true;
        else boardMoved = true;
      }
    }

    if (vfx.hasActive) {
      vfx.step(dt);
      if (vfx.hasActive) animating = true;
    }

    collectorLight.uTime.value = reducedMotion ? 0 : now * 0.001;
    companions.update(now * 0.001, reducedMotion);
    if (tabletopProps.hasActive) {
      tabletopProps.step(dt);
      boardMoved = true;
      if (tabletopProps.hasActive) animating = true;
    }

    if (boardMoved) boardShadowCheckNeeded = true;
    handOnlySync = handMoved && !boardMoved && !boardShadowCheckNeeded;

    if (currentStage.width > 0 && currentStage.height > 0) {
      renderer.render(scene, camera);
      if (forceProject || cameraMoved || handMoved || boardMoved) {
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
    lastChairTargetKey = "";
    boardShadowCheckNeeded = true;
    forceProject = true;
    roomContainer.add(loadedRoom.root);
    syncEnvironmentAndLighting();
    if (latestState) {
      const current = latestState;
      latestState = null;
      applyState(current);
      if (!hasSnappedInitialCamera && !freeLookEnabled) {
        hasSnappedInitialCamera = true;
        currentPitch = targetPitch;
        currentDistScale = targetDistScale;
        currentFovDeg = targetFovDeg;
        currentLookX = targetLookX;
        currentLookZ = targetLookZ;
        currentYaw = targetYaw;
        camera.fov = currentFovDeg;
        camera.updateProjectionMatrix();
        updateCameraTransform(
          currentPitch,
          currentDistScale,
          currentLookX,
          currentLookZ,
          currentYaw,
        );
      }
    }
    // Pre-compile all custom Cycles lightmap & PBR shaders off-thread via
    // KHR_parallel_shader_compile so the Spellwake morph loader never freezes
    // on a synchronous ~800ms shader-compile stall on the first render frame.
    options.onLoadProgress?.(0.92);
    if (typeof renderer.compileAsync === "function") {
      try {
        await renderer.compileAsync(scene, camera);
      } catch {
        // Fallback to standard first-frame compilation on drivers without parallel compile.
      }
    }
    if (lifetime.disposed || signal.aborted) {
      return { status: "fail", reason: "Room load superseded" };
    }
    // Avoid one large group of first-frame GPU uploads. Work only on
    // decoded static 2D textures owned by this room. Table cards may
    // change and dispose their textures between animation frames.
    if (waitingForRoom) {
      const pending = new Set<THREE.Texture>();
      roomContainer.traverseVisible((node) => {
        if (!(node instanceof THREE.Mesh)) return;
        for (const mat of Array.isArray(node.material) ? node.material : [node.material]) {
          for (const value of Object.values(mat)) {
            if (value instanceof THREE.Texture && value.image && !value.isRenderTargetTexture &&
                !Array.isArray(value.image) && value.version > 0) pending.add(value);
          }
        }
      });
      let slice = performance.now();
      for (const texture of pending) {
        if (signal.aborted || lifetime.disposed) return { status: "fail", reason: "Room load superseded" };
        renderer.initTexture(texture);
        if (performance.now() - slice > 6) {
          await new Promise<void>((resolve) => {
            const finish = () => {
              signal.removeEventListener("abort", finish);
              cancelAnimationFrame(frame);
              resolve();
            };
            const frame = requestAnimationFrame(finish);
            signal.addEventListener("abort", finish, { once: true });
          });
          slice = performance.now();
        }
      }
      if (signal.aborted || lifetime.disposed) return { status: "fail", reason: "Room load superseded" };
      waitingForRoom = false;
    }
    options.onLoadProgress?.(1.0);
    scheduleRender();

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
      if (opts.tiltedOverride !== undefined) {
        const pitch = opts.tiltedOverride
          ? activeCameraAngle === "room" && loadedRoom
            ? PITCH_SEAT_ROOM
            : PITCH_SEAT_CLASSIC
          : PITCH_OVERVIEW;
        updateCameraTransform(
          pitch,
          opts.tiltedOverride ? 0.98 : 1.08,
          currentLookX,
          currentLookZ,
        );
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
        renderer.render(scene, camera);
      }
    }
  }

  function getCardWorldPosition(key: string): { x: number; z: number } | null {
    const actor = actors.get(key);
    if (!actor || actor.zone === "hand") return null;
    return { x: actor.targetPosition.x, z: actor.targetPosition.z };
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

  lifetime.add(() => {
    roomLoadAbort?.abort();
    loadedRoom?.dispose();
    loadedRoom = null;
    vfx.dispose();
    companions.dispose();
    tabletopProps.dispose();
    seatSealsRig?.dispose();
    orbitControls.dispose();
    for (const back of backMaterials.values()) back.cancel?.();
    backMaterials.clear();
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
    if (rafId !== 0) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
    for (const actor of actors.values()) {
      actor.releaseFoil?.();
      actor.group.removeFromParent();
      if (actor.stackMesh) actor.stackMesh.dispose();
    }
    cardLayers.dispose();
    actors.clear();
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
    if (sleeveDirty) {
      applySleeveAppearance();
      if (latestState) {
        const current = latestState;
        latestState = null;
        applyState(current);
      }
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
    if (playmatDirty) {
      playmatCosmeticVersion += 1;
      if (latestState) {
        const current = latestState;
        latestState = null;
        applyState(current);
      }
    }

    if (next.deckBoxColors !== undefined) {
      tabletopProps.setDeckBoxColors(next.deckBoxColors);
    }
    if (next.diceStyle !== undefined) {
      tabletopProps.setDiceStyle(next.diceStyle);
    }

    scheduleRender();
  }

  function triggerCameraImpulse(strength: number, duration: number): void {
    if (reducedMotion || freeLookEnabled) return;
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
    triggerEffect(event: SceneEffectEvent): boolean {
      const triggered = vfx.trigger(event);
      if (event.kind === "damage-hit") {
        const mag =
          event.amount >= 8 ? 0.34 : event.amount >= 4 ? 0.2 : 0.1;
        triggerCameraImpulse(mag, event.amount >= 8 ? 0.34 : 0.22);
      } else if (event.kind === "combat-strike") {
        const mag = (event.amount ?? 3) >= 5 ? 0.22 : 0.11;
        triggerCameraImpulse(mag, 0.2);
      } else if (event.kind === "counterspell") {
        triggerCameraImpulse(0.14, 0.22);
      } else if (
        event.kind === "card-play" &&
        (event.impactTier === "heavy" || event.impactTier === "epic")
      ) {
        triggerCameraImpulse(
          event.impactTier === "epic" ? 0.28 : 0.16,
          0.26,
        );
      }
      if (triggered || shakeDuration > 0) scheduleRender();
      return triggered;
    },
    rollDice(seedValue?: number): number {
      const value = tabletopProps.rollD20(seedValue);
      const pos = tabletopProps.getDiceWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xe7cf9f, impactTier: "subtle" });
      scheduleRender();
      return value;
    },
    rollDie(sides: 4 | 6 | 8 | 10 | 12 | 20, seedValue?: number): number {
      const value = tabletopProps.rollDie(sides, seedValue);
      const pos = tabletopProps.getDiceWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xe7cf9f, impactTier: "subtle" });
      scheduleRender();
      return value;
    },
    flipCoin(forced?: "heads" | "tails"): "heads" | "tails" {
      const side = tabletopProps.flipCoin(forced);
      const pos = tabletopProps.getCoinWorldPosition();
      vfx.trigger({ kind: "card-play", at: pos, colorHex: 0xf4cf72, impactTier: "subtle" });
      scheduleRender();
      return side;
    },
    getCameraState(): LiveCameraSnapshot {
      return {
        pitchDeg: Number(THREE.MathUtils.radToDeg(currentPitch).toFixed(1)),
        distScale: Number(currentDistScale.toFixed(3)),
        fovDeg: Number(activeFovDeg.toFixed(1)),
        lookX: Number(currentLookX.toFixed(2)),
        lookZ: Number(currentLookZ.toFixed(2)),
        cue: activeCameraCue,
        angleMode: activeCameraAngle,
        freeLook: freeLookEnabled,
      };
    },
    captureScreenshot,
    getCardWorldPosition,
    dispose(): void {
      lifetime.dispose();
    },
    get disposed(): boolean {
      return lifetime.disposed;
    },
  };
}
