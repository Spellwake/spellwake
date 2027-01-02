import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useAllowsControlMotion } from "@spellwake/ui";
import type { CastOffer } from "../../match/cast-draft";
import { DefenseBadge, LoyaltyBadge } from "../../components/CardIcon";
import { CardCounters, Designations, Signed, StatBadge } from "./CardCounters";
import { battlefieldCounters, battlefieldDesignations, battlefieldStats } from "../../match/battlefield-stats";
import { projectedActivatableAbilities } from "../../match/action-wiring";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import {
  CardInteractionController,
  resolveCardCursor,
  type CameraAngleMode,
  type CameraEventCue,
  type GraphicsQuality,
  type LiveCameraTuning,
  type LiveCardRim,
  type LiveCombatState,
  type LiveDraggedCard,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type LiveMovementFrame,
  type LivePhysicalCastingCard,
  type LivePhysicalDecisionTrayState,
  type LivePhysicalInspectionState,
  type LivePhysicalOpeningHandState,
  type LivePhysicalPileState,
  type LivePhysicalStackState,
  type LiveSceneCard,
  type LiveSceneSeatSeal,
  type ProjectedCardRect,
  type RoomMountRequest,
  type SceneMetrics,
} from "@spellwake/game-scene";
import {
  DEFAULT_UNBADGED_SEAL_ID,
} from "@spellwake/rank-emblem";
import { defaultPortraitForSeed } from "../../account/default-portrait";
import { useTableRenderer, type TableRenderer } from "./use-table-renderer";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import type { ReconstructedCardDescriptor } from "../../match/reconstructed-card";
import { faceDownScryfallUrl } from "../../match/face-down-art";
import type { TabletopHelperCard } from "../../match/helper-cards";
import {
  CARD_RATIO,
  handHitSlots,
  layoutTable,
  moveHandOrder,
  publicFace,
  type HandOrder,
  type Placement,
  type TableView,
} from "../../match/table-model";
import { castOriginAtRelease, type CastOrigin } from "../../match/stack-layout";
import type { ReconciledMovementFrame } from "../../match/movement-reconciler";
import { cardInsertion } from "../../match/card-order";
import type { AppearanceSelection } from "@spellwake/application-contracts";
import { resolveDeckSleeve, resolveSleeve3DSpec } from "../../cosmetics/sleeve-catalog";
import type { KingdomFace } from "./kingdoms-card";
import { resolveSleeveFinish } from "../../cosmetics/card-backs";
import {
  useActiveDiceId,
  useActivePlaymat,
  useActivePlaymatEffect,
} from "../../cosmetics/use-active-playmat";
import { useAccountSummary } from "../../data/account";
import { wearTierOf } from "../../cosmetics/wear-effects";
import { playmatEffectIdOf, usePlaymatEffectSeeds } from "../../cosmetics/playmat-effects";
import { hasAnchorListeners, notifyAnchorsChanged } from "./anchors";
import { objectColorHex, permanentImpactTier, type MatchOutcomeSound } from "../../match/match-events";
import { useMatchFeedback } from "./use-match-feedback";
import { useTableGestures } from "./use-table-gestures";

import { landscapeStatAnchor } from "./battle-anchor";
import { overlayClipBehind } from "./raised-hand";
import { BoardSeatCrest } from "./BoardSeatCrest";
import type { SeatTurnClock } from "../../match/seat-turn-clock";
import type { CardMark } from "./combat";
import type { MatchSeatBadge } from "./MatchLoadingScreen";
import { grip } from "../cards/card-interaction.css";
import * as s from "./match-table.css";

export const cardName = (object: PlayerObject | null): string =>
  object?.identity.kind === "known"
    ? object.identity.characteristics.name
    : "Hidden card";

/** A face-down pile cannot lend its identity to art, inspection or a hit label. */
function visibleObject(placement: Placement): PlayerObject | null {
  const { object } = placement;
  return placement.zone === "pile" && object && !publicFace(object)
    ? null
    : object;
}

function resolveRim(
  placement: Placement,
  marks: ReadonlyMap<string, CardMark> | undefined,
  isOffered: ((object: PlayerObject) => boolean) | undefined,
  isPlayable: ((object: PlayerObject) => boolean) | undefined,
): LiveCardRim | null {
  const object = visibleObject(placement);
  if (!object) return null;
  const mark = marks?.get(object.handle);
  if (mark === "linked") return "playable";
  if (mark) return mark;
  if (isOffered?.(object)) return "offered";
  if (
    !placement.opponentFan &&
    (placement.zone === "hand" || placement.inHandFan ||
      placement.zone === "command" || placement.zone === "exile") &&
    isPlayable?.(object)
  )
    return "playable";
  if (placement.zone === "command") return "command";
  if (placement.zone === "exile") return "exile";
  return null;
}

type HandSlot = { left: number; top: number; right: number; bottom: number };

const offscreenHitNodes = new WeakSet<HTMLElement>();

const keepSubpixel = (value: number): number => value;
const snapHalfPx = (value: number): number => Math.round(value * 2) * 0.5;

/** Deterministic pattern seed in 1..9999 for per-seat wear/playmat effects. */
function seatCosmeticSeed(seatId: string, salt: string): number {
  let hash = 2166136261;
  const input = `${seatId}:${salt}`;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return ((hash >>> 0) % 9999) + 1;
}

// Only the slot stays interactive in the gap below a raised preview. The
// wider face must not capture clicks on lands beside the portrait.
function handHitClip(
  slot: HandSlot,
  rect: ProjectedCardRect,
  left: number,
  top: number,
  handTop: number,
): string {
  const split = Math.max(0, Math.min(handTop, rect.top + rect.height) - top) + "px";
  const start = slot.left - left + "px";
  const end = slot.right - left + "px";
  return `polygon(0 0,100% 0,100% ${split},${end} ${split},${end} 100%,${start} 100%,${start} ${split},0 ${split})`;
}

// Only the exposed edge of exile is clickable when the graveyard covers it.
// Keep the full visual rectangle for arrows and zoom animations.
function hitRect(rects: ReadonlyMap<string, ProjectedCardRect>, key: string) {
  const rect = rects.get(key);
  if (!rect || !key.endsWith(":exile")) return rect;
  const cover = rects.get(key.slice(0, -6) + ":graveyard");
  if (!cover || Math.abs(cover.centerY - rect.centerY) >= (rect.height + cover.height) / 2) return rect;
  // The exposed strip is below the graveyard on the far side of the table.
  const above = rect.centerY < cover.centerY;
  const top = above ? rect.top : cover.top + cover.height;
  const bottom = above ? cover.top : rect.top + rect.height;
  const height = Math.max(0, bottom - top);
  return { ...rect, top, height, centerY: top + height / 2 };
}

function positionHitAnchor(
  node: HTMLElement,
  rect: ProjectedCardRect | undefined,
  slot: HandSlot | undefined,
  hovered: boolean,
  handTop: number,
  stageWidth: number,
  stageHeight: number,
  fallback?: { x: number; y: number; width: number },
): void {
  const activeRect = slot && !hovered ? undefined : rect;
  const fallbackH = fallback ? fallback.width * CARD_RATIO : 0;
  // Preserve subpixel movement on the board. Hand slots still snap to
  // avoid needless hitbox churn when their spread is settling.
  const align = slot ? snapHalfPx : keepSubpixel;
  const left = align(
    slot
      ? Math.min(slot.left, activeRect?.left ?? Infinity)
      : (activeRect?.left ?? (fallback ? fallback.x - fallback.width / 2 : 0)),
  );
  const top = align(
    slot
      ? Math.min(slot.top, activeRect?.top ?? Infinity)
      : (activeRect?.top ?? (fallback ? fallback.y - fallbackH / 2 : 0)),
  );
  const width = align(
    slot
      ? Math.max(
          slot.right,
          activeRect ? activeRect.left + activeRect.width : -Infinity,
        ) - left
      : (activeRect?.width ?? fallback?.width ?? 0),
  );
  const height = align(
    slot
      ? Math.max(
          activeRect?.height ?? 0,
          Math.min(stageHeight, slot.bottom) - top,
        )
      : (activeRect?.height ?? fallbackH),
  );
  const offscreen =
    !slot &&
    stageWidth > 0 &&
    stageHeight > 0 &&
    (left + width < -24 ||
      left > stageWidth + 24 ||
      top + height < -24 ||
      top > stageHeight + 24);
  if (offscreen) {
    if (offscreenHitNodes.has(node)) return;
    offscreenHitNodes.add(node);
  } else {
    offscreenHitNodes.delete(node);
  }

  const leftStr = `${left}px`;
  const topStr = `${top}px`;
  const widthStr = `${width}px`;
  const heightStr = `${height}px`;
  const clipPath =
    activeRect && slot
      ? handHitClip(slot, activeRect, left, top, handTop)
      : "";

  if (node.style.left !== leftStr) node.style.left = leftStr;
  if (node.style.top !== topStr) node.style.top = topStr;
  if (node.style.width !== widthStr) node.style.width = widthStr;
  if (node.style.height !== heightStr) node.style.height = heightStr;
  if (node.style.clipPath !== clipPath) node.style.clipPath = clipPath;
  if (
    !slot &&
    activeRect &&
    activeRect.brX !== undefined &&
    activeRect.brY !== undefined &&
    activeRect.angleDeg !== undefined
  ) {
    const anchor = (node.dataset.landscapeFace ? landscapeStatAnchor(activeRect) : null) ??
      { x: activeRect.brX, y: activeRect.brY, angleDeg: activeRect.angleDeg };
    const ptX = `${keepSubpixel(anchor.x - left)}px`;
    const ptY = `${keepSubpixel(anchor.y - top)}px`;
    const ptRot = `${Math.round(anchor.angleDeg * 10) / 10}deg`;
    if (node.style.getPropertyValue("--pt-x") !== ptX) node.style.setProperty("--pt-x", ptX);
    if (node.style.getPropertyValue("--pt-y") !== ptY) node.style.setProperty("--pt-y", ptY);
    if (node.style.getPropertyValue("--pt-rot") !== ptRot) node.style.setProperty("--pt-rot", ptRot);
    if (node.dataset.ptProjected !== "true") node.dataset.ptProjected = "true";
  } else if (node.dataset.ptProjected) {
    delete node.dataset.ptProjected;
    node.style.removeProperty("--pt-x");
    node.style.removeProperty("--pt-y");
    node.style.removeProperty("--pt-rot");
  }
}

function isCrestVisible(
  proj: ProjectedCardRect,
  stage: { width: number; height: number },
): boolean {
  return (
    proj.centerX >= 28 &&
    proj.centerX <= stage.width - 28 &&
    proj.centerY >= 48 &&
    proj.centerY <= stage.height - 32
  );
}

function crestPresentationChanged(
  prev: ReadonlyMap<string, ProjectedCardRect>,
  next: ReadonlyMap<string, ProjectedCardRect>,
  stage: { width: number; height: number },
): boolean {
  if (prev.size !== next.size) return true;
  for (const [key, rect] of next) {
    if (!key.startsWith("seat-board:") && !key.startsWith("seat-label:")) {
      if (!prev.has(key)) return true;
      continue;
    }
    const old = prev.get(key);
    if (!old) return true;
    if (!key.startsWith("seat-board:")) continue;
    if (
      (old.width < 44) !== (rect.width < 44) ||
      isCrestVisible(old, stage) !== isCrestVisible(rect, stage)
    ) {
      return true;
    }
  }
  return false;
}

function positionCrest(node: HTMLElement, rect: ProjectedCardRect) {
  const diameter = Math.max(30, rect.width * 0.74);
  const x = rect.centerX - diameter / 2;
  const y = rect.centerY - diameter / 2;
  node.style.transform = `translate3d(${x}px,${y}px,0)`;
  node.style.width = node.style.height = `${diameter}px`;
}

// A held card passes in front of the table's DOM captions. Cut out its
// projected rectangle once for all stats, life and counters. A hovered card is
// still under the pointer, so cutting this layer would also cut its own hit
// area. Its permanents lose only their drawn badges (see overlayClipBehind).
function heldCardClip(card: ProjectedCardRect | undefined) {
  if (!card) return "";
  const { left: l, top: t } = card;
  const r = l + card.width, b = t + card.height;
  return `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${l}px ${t}px, ${r}px ${t}px, ${r}px ${b}px, ${l}px ${b}px, ${l}px ${t}px)`;
}

/** When a tossed piece first lands and when it stops, in seconds after release.
 * Without motion it turns over at once, so one short knock is enough. */
function tableTossTiming(piece: "die" | "coin", reduced: boolean) {
  if (reduced) return { contact: 0.03, settle: 0.07 };
  return piece === "coin" ? { contact: 0.49, settle: 0.64 } : { contact: 0.43, settle: 0.56 };
}

/** The scene lowers a hand card within this time of losing the pointer. */
const HAND_RETURN_MS = 500;

/** Read by `raisedMask`. Written outside React, on the projected frame. */
function setOverlayClip(node: HTMLElement, clip: string) {
  if (node.style.getPropertyValue("--raised-clip") === clip) return;
  if (clip) node.style.setProperty("--raised-clip", clip);
  else node.style.removeProperty("--raised-clip");
}

/**
 * The live Three.js 3D match tabletop and baked Cycles room renderer.
 *
 * Every card, pressed sleeve, instanced library/graveyard stack, playmat, 3D room,
 * shadow, hover lift, tap rotation, VFX cue, and status rim renders on WebGL2.
 * Visually transparent accessible buttons track each 3D card's projected screen
 * rectangle so keyboard/touch input, screen readers, combat lines, card stats,
 * and cast-target lines align pixel-accurately with the 3D meshes.
 */
export function MatchTable({
  prepared,
  snapshot,
  view,
  openingFrame = false,
  seatNames,
  seatBadges,
  seatPets,
  seatAppearances,
  seatTurnClocks,
  faceOf,
  prints,
  reconstructedDescriptors,
  isPlayable,
  castOffers,
  attackers,
  eligibleAttackers,
  canActivate = false,
  isOffered,
  marks,
  handTucked: tuckHand = false,
  presentingHand = false,
  targetingActive = false,
  individualCards,
  cameraDisabled = false,
  quickCamera = false,
  onChangeView,
  onLanding,
  onGroup,
  physicalInspection = null,
  physicalPile = null,
  physicalCasting = null,
  physicalStack = null,
  physicalOpeningHand = null,
  physicalDecisionTray = null,
  combatState = null,
  movementFrame,
  hiddenHandHandle = null,
  pendingLand = null,
  targetableSeats,
  targetedSeats,
  onTargetSeat,
  clearBottom = 0,
  handRightInset = 0,
  handBottomInset = 0,
  spectating = false,
  graphicsQuality = "high",
  cameraAngle = "classic",
  cameraCue = "idle",
  cameraTuning = null,
  feedbackSnapshot,
  feedbackActive = true,
  audible = true,
  effectsVolume = 0,
  outcome = null,
  cosmeticsOverride = null,
  roomRequest,
  onRoomFailure,
  freeLook = false,
  onMetrics,
  onSceneHandle,
  onReadyChange,
  onLoadProgress,
  onSelectSeat,
  onCard,
  onActivatePermanent,
  onCardPlay,
  kingdomFace,
  helperFaceUrls,
  activatableEmblemIndices,
  onInspectHelper,
  onActivateEmblem,
  onRollPlanarDie,
  onHoldingChange,
  onCardInspect,
  onInspectRole,
  onCancelTargeting,
  onPile,
}: {
  prepared?: TableRenderer | undefined;
  snapshot: PlayerSnapshot;
  view: TableView;
  openingFrame?: boolean;
  seatNames: ReadonlyMap<string, string>;
  /** Optional 27-seal portrait badges shown on each seat plate in whole-table Overview. */
  seatPets?: ReadonlyMap<string, string> | undefined;
  seatAppearances?: ReadonlyMap<string, AppearanceSelection> | undefined;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  seatTurnClocks?: ReadonlyMap<string, SeatTurnClock> | undefined;
  faceOf: (object: PlayerObject) => string | undefined;
  prints: MatchPrints;
  reconstructedDescriptors?: ReadonlyMap<string, ReconstructedCardDescriptor>;
  /** A card in hand the viewer may play now. */
  isPlayable?: (object: PlayerObject) => boolean;
  castOffers?: readonly CastOffer[] | undefined;
  canActivate?: boolean;
  attackers?: ReadonlySet<string>;
  eligibleAttackers?: ReadonlySet<string> | undefined;
  /** Rims for a declaration in progress, by card handle. */
  marks?: ReadonlyMap<string, CardMark> | undefined;
  /** While a spell waits for its target, the hand sinks to show the board. */
  handTucked?: boolean;
  presentingHand?: boolean;
  /** Let target selection take priority over navigation on player and card controls. */
  targetingActive?: boolean;
  individualCards?: ReadonlySet<string> | undefined;
  cameraDisabled?: boolean;
  quickCamera?: boolean;
  onChangeView?: ((view: TableView) => void) | undefined;
  onLanding?: ((seatId: string | null) => void) | undefined;
  onGroup?:
    ((title: string, objects: readonly PlayerObject[]) => void) | undefined;
  /** Physical 3D foreground inspection state for an existing tabletop card actor. */
  physicalInspection?: LivePhysicalInspectionState | null | undefined;
  /** Physical 3D foreground pile fan state (graveyard, exile, library). */
  physicalPile?: LivePhysicalPileState | null | undefined;
  /** Physical 3D foreground Casting card state (same persistent actor claimed from hand/inspect/pile). */
  physicalCasting?: LivePhysicalCastingCard | null | undefined;
  /** Physical 3D foreground Stack state (spells, copies, and abilities). */
  physicalStack?: LivePhysicalStackState | null | undefined;
  /** Physical 3D foreground Opening Hand / Mulligan / Companion state. */
  physicalOpeningHand?: LivePhysicalOpeningHandState | null | undefined;
  /** Physical 3D foreground Decision Tray (Scry, Surveil, Ordering, Search, Partition). */
  physicalDecisionTray?: LivePhysicalDecisionTrayState | null | undefined;
  /** Unified combat attacker/blocker choreography state. */
  combatState?: LiveCombatState | null | undefined;
  /** Authoritative reconciled visual-identity & movement frame for the current snapshot. */
  movementFrame?: ReconciledMovementFrame | undefined;
  /** Hand card currently lifted into Casting; hidden from the hand fan while its 3D actor lives in Casting. */
  hiddenHandHandle?: string | null | undefined;
  pendingLand?: {
    handle: string;
    visualId?: string | undefined;
    release: CastOrigin | null;
  } | null;
  /** Seats currently legal to target directly on their 3D playmats during targeting or combat. */
  targetableSeats?: ReadonlySet<string> | undefined;
  /** Seats currently locked in as targets/defenders. */
  targetedSeats?: ReadonlySet<string> | undefined;
  /** Click handler when targeting a player directly via their on-board seat plate. */
  onTargetSeat?: ((seatId: string) => void) | undefined;
  /** Height along the lower edge that floating controls cover, in pixels. */
  clearBottom?: number;
  handRightInset?: number;
  handBottomInset?: number;
  spectating?: boolean;
  /** A card offered as a choice for the action in progress. */
  isOffered?: (object: PlayerObject) => boolean;
  /** Player graphics quality preset. */
  graphicsQuality?: GraphicsQuality;
  /** Player camera angle preset. */
  cameraAngle?: CameraAngleMode;
  /** Event-driven camera choreography cue (combat, stack, mulligan, damage, victory). */
  cameraCue?: CameraEventCue;
  /** Non-prod DEV live camera framing overrides. */
  cameraTuning?: LiveCameraTuning | null;
  /** Authoritative snapshot used for diffing animation/audio cues (defaults to `snapshot`). */
  feedbackSnapshot?: PlayerSnapshot | undefined;
  /** Whether live transition animations should fire. */
  feedbackActive?: boolean | undefined;
  /** Whether sound effects should be audible. */
  audible?: boolean | undefined;
  /** Effective sound effects volume in [0, 1]. */
  effectsVolume?: number | undefined;
  /** Terminal outcome for match-end audio feedback. */
  outcome?: MatchOutcomeSound | null | undefined;
  /** Optional incremental cosmetics override (hot-swapped via `setCosmetics` with zero WebGL teardown). */
  cosmeticsOverride?: LiveMatchCosmeticsUpdate | null;
  roomRequest: RoomMountRequest;
  onRoomFailure: (reason: unknown) => void;
  /** Non-prod developer Free-Look camera toggle. */
  freeLook?: boolean;
  /** Optional live perf telemetry subscriber. */
  onMetrics?: ((metrics: SceneMetrics) => void) | undefined;
  /** Callback receiving the live Three.js scene handle for VFX & harness screenshots. */
  onSceneHandle?: ((handle: LiveMatchSceneHandle | null) => void) | undefined;
  onReadyChange: (ready: boolean) => void;
  /** Optional 0..1 room/scene loading progress callback for the match loading screen. */
  onLoadProgress?: ((fraction: number) => void) | undefined;
  /** Optional click handler when a player clicks a seat plate in whole-table Overview. */
  onSelectSeat?: ((seatId: string) => void) | undefined;
  onCard: (
    object: PlayerObject,
    zone: "hand" | "battlefield" | "command" | "exile",
    sourceRect: DOMRect,
  ) => void;
  /** A live player can activate the specific member hit in a spread of identical lands. */
  onActivatePermanent?: (object: PlayerObject, origin: DOMRect) => boolean;
  /** Optional direct play/cast callback triggered when dragging a hand card upward onto the table. */
  onHoldingChange?: (cancel: (() => void) | null) => void;
  kingdomFace?: KingdomFace;
  /** Pre-rendered composited face URLs for tabletop helper cards (Emblems, Monarch, City's Blessing). */
  helperFaceUrls?: ReadonlyMap<string, string> | undefined;
  /** Viewer emblem indices that currently have an activatable ability with priority. */
  activatableEmblemIndices?: ReadonlySet<number> | undefined;
  /** Inspect a tabletop helper card (Emblem, Monarch, City's Blessing) in 3D foreground. */
  onInspectHelper?: ((helper: TabletopHelperCard, rect: DOMRect) => void) | undefined;
  /** Directly activate a viewer's activatable emblem card from the tabletop. */
  onActivateEmblem?: ((emblemIndex: number) => void) | undefined;
  onRollPlanarDie?: (() => Promise<unknown>) | undefined;
  onCardPlay?: (
    object: PlayerObject,
    releasePos?: CastOrigin,
  ) => void | undefined;
  /** Inspect a visible opponent hand or source card without attempting a play. */
  onInspectRole?: (rect: DOMRect) => void;
  onCardInspect?: ((object: PlayerObject, sourceRect: DOMRect) => void) | undefined;
  /** Optional cancel callback triggered by right-clicking empty table space while targeting. */
  onCancelTargeting?: (() => void) | undefined;
  onPile: (pile: "library" | "graveyard" | "exile" | "planar" | "scheme", seatId: string) => void;
}): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<LiveMatchSceneHandle | null>(null);
  const projectedRef = useRef<ReadonlyMap<string, ProjectedCardRect>>(
    new Map(),
  );
  const [projected, setProjected] = useState<
    ReadonlyMap<string, ProjectedCardRect>
  >(() => new Map());
  const [stage, setStage] = useState({ width: 0, height: 0 });
  const [readyScene, setReadyScene] = useState<LiveMatchSceneHandle | null>(null);
  const [readyUrl, setReadyUrl] = useState<string | null>(null);
  const [playmatsReady, setPlaymatsReady] = useState(prepared?.playmatsReady ?? false);
  const decisionHost = usePhysicalDecisionHost();
  const localInteractionRef = useRef<CardInteractionController | null>(null);
  if (!decisionHost && !localInteractionRef.current) {
    localInteractionRef.current = new CardInteractionController();
  }
  const interaction = decisionHost?.interaction ?? localInteractionRef.current!;

  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const [draggedCard, setDraggedCard] = useState<LiveDraggedCard | null>(null);
  const releaseHand = useCallback(() => {
    const active = handDragRef.current;
    if (active) {
      interaction.endPointer(active.pointerId, true);
    }
    handDragRef.current = null;
    setDraggedCard(null);
    setHoveredKey(null);
  }, [interaction]);
  useEffect(() => releaseHand, [releaseHand]);
  useLayoutEffect(() => {
    // Rebind an active hand drag seamlessly if the engine rotated its opaque
    // object and/or zone handle (via VisualCardId + semantic zone check), and
    // cancel whenever the card left its eligible semantic zone or drag is suppressed.
    const drag = handDragRef.current;
    if (!drag) return;
    if (freeLook || hiddenHandHandle) {
      releaseHand();
      return;
    }
    const matchesSemanticZone = (obj: PlayerObject): boolean => {
      const z = snapshot.zones.find((entry) => entry.handle === obj.zone);
      if (!z) return false;
      if (drag.zoneType !== undefined) {
        return z.zoneType === drag.zoneType && z.ownerSeatId === drag.zoneOwnerSeatId;
      }
      return obj.zone === drag.object.zone;
    };
    // When authoritative VisualCardId continuity is available, match by visualId
    // FIRST (even on a direct handle match) so a handle swap can never rebind
    // an active drag onto a different card.
    if (drag.visualId && movementFrame) {
      for (const obj of snapshot.visibleObjects) {
        if (
          movementFrame.objectVisualIds.get(obj.handle) === drag.visualId &&
          matchesSemanticZone(obj)
        ) {
          const prevKey = drag.key;
          drag.key = obj.handle;
          drag.object = obj;
          if (prevKey !== obj.handle) {
            interaction.rebindActiveDragVisualId(prevKey, obj.handle);
            setDraggedCard((curr) =>
              curr ? { ...curr, key: obj.handle } : curr,
            );
          }
          return;
        }
      }
      releaseHand();
      return;
    }
    const direct = snapshot.visibleObjects.find((o) => o.handle === drag.key);
    if (direct && matchesSemanticZone(direct)) {
      drag.object = direct;
      return;
    }
    releaseHand();
  }, [hiddenHandHandle, snapshot.visibleObjects, snapshot.zones, movementFrame, interaction, releaseHand, freeLook]);
  const holding = !!draggedCard;
  useEffect(() => {
    if (!draggedCard?.velocityX) return;
    const timer = window.setTimeout(() =>
      setDraggedCard((card) => card && { ...card, velocityX: 0 }), 72);
    return () => window.clearTimeout(timer);
  }, [draggedCard]);
  useLayoutEffect(() => {
    if (!holding) return;
    onHoldingChange?.(releaseHand);
    return () => onHoldingChange?.(null);
  }, [holding, onHoldingChange, releaseHand]);
  useEffect(() => {
    if (!holding) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      releaseHand();
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", releaseHand);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("blur", releaseHand);
    };
  }, [holding, releaseHand]);
  const skipHandClick = useRef(false);
  const handDragRef = useRef<{
    pointerId: number;
    key: string;
    visualId?: string | undefined;
    zoneType?: string | undefined;
    zoneOwnerSeatId?: string | null | undefined;
    object: PlayerObject;
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    lastMoveMs: number;
    gripOffsetX: number;
    gripOffsetY: number;
    active: boolean;
  } | null>(null);
  const reduced = !useAllowsControlMotion();
  const account = useAccountSummary().data?.defaults;
  const defaultPlaymatId = useActivePlaymat();
  const defaultPlaymatEffect = useActivePlaymatEffect();
  const defaultDiceStyle = useActiveDiceId();

  // In a game these are the entitlement-checked selections from the accepted
  // deck. A null playmat is meaningful, even if the viewer owns another mat.
  const deck = seatAppearances?.get(snapshot.viewerSeatId);
  const appearance = seatAppearances ? deck : account;
  const viewerMatSeed = usePlaymatEffectSeeds().seedFor(playmatEffectIdOf(deck?.playmatEffectId));
  const sleeveSpec = cosmeticsOverride?.sleeveSpec !== undefined
    ? cosmeticsOverride.sleeveSpec
    : resolveSleeve3DSpec(appearance?.sleeveId);
  const backSpec = cosmeticsOverride?.backSpec !== undefined
    ? cosmeticsOverride.backSpec
    : resolveDeckSleeve({
        sleeveId: cosmeticsOverride?.sleeveSpec !== undefined
          ? cosmeticsOverride.sleeveSpec?.id ?? null
          : appearance?.sleeveId ?? null,
        backId: appearance?.backId ?? null,
      });
  const sleeveFinish = cosmeticsOverride?.sleeveFinish ??
    resolveSleeveFinish(sleeveSpec?.id);
  const playmatId = cosmeticsOverride?.playmatId !== undefined
    ? cosmeticsOverride.playmatId
    : deck ? deck.playmatId : defaultPlaymatId;
  const playmatEffect =
    cosmeticsOverride?.playmatEffect ?? defaultPlaymatEffect;
  const deckBoxColors = cosmeticsOverride?.deckBoxColors;
  const diceStyle =
    cosmeticsOverride?.diceStyle ??
    deck?.diceId ??
    defaultDiceStyle ??
    undefined;

  const crestNodes = useRef(new Map<string, HTMLElement>());
  const hitLayer = useRef<HTMLDivElement>(null);
  const portraits = useRef<HTMLDivElement>(null);
  const hitAnchorNodes = useRef(new Map<string, HTMLElement>());
  // Outlives the hover, so badges stay behind the card until it is back down.
  const raisedHandKey = useRef<string | null>(null);
  const seatAnchorNodes = useRef(new Map<string, HTMLElement>());
  const projectionContextRef = useRef<{
    carriedKey?: string | undefined;
    handSlots: ReadonlyMap<string, HandSlot>;
    handTop: number;
    hoveredKey: string | null;
    stage: { width: number; height: number };
  }>({
    handSlots: new Map(),
    handTop: Infinity,
    hoveredKey: null,
    stage: { width: 0, height: 0 },
  });
  const handleProject = useCallback(
    (next: ReadonlyMap<string, ProjectedCardRect>) => {
      const ctx = projectionContextRef.current;
      // React controls content and visibility. Track camera and hand motion
      // directly on the DOM before the browser composites this WebGL frame,
      // avoiding per-frame React re-renders during hovers and camera glides.
      const overlay = hitLayer.current;
      if (overlay && (ctx.carriedKey || overlay.style.clipPath))
        overlay.style.clipPath = heldCardClip(ctx.carriedKey ? next.get(ctx.carriedKey) : undefined);
      if (ctx.hoveredKey && ctx.handSlots.has(ctx.hoveredKey)) raisedHandKey.current = ctx.hoveredKey;
      // Once played it is a permanent like any other, and must not cut its own badges.
      else if (raisedHandKey.current && !ctx.handSlots.has(raisedHandKey.current)) raisedHandKey.current = null;
      const raised = raisedHandKey.current ? next.get(raisedHandKey.current) : undefined;
      if (portraits.current) portraits.current.style.clipPath = heldCardClip(raised);
      for (const [key, node] of crestNodes.current) {
        const rect = next.get(key);
        if (rect) positionCrest(node, rect);
      }
      for (const [key, node] of seatAnchorNodes.current) {
        const rect = next.get(key);
        if (rect) {
          const leftStr = `${snapHalfPx(rect.centerX)}px`;
          const topStr = `${snapHalfPx(rect.centerY)}px`;
          if (node.style.left !== leftStr) node.style.left = leftStr;
          if (node.style.top !== topStr) node.style.top = topStr;
        }
      }
      for (const [key, node] of hitAnchorNodes.current) {
        const slot = ctx.handSlots.get(key);
        if (slot && ctx.hoveredKey !== key) continue;
        const rect = hitRect(next, key);
        if (!rect) continue;
        if (!slot) setOverlayClip(node, raised ? overlayClipBehind(raised, rect) : "");
        positionHitAnchor(
          node,
          rect,
          slot,
          ctx.hoveredKey === key,
          ctx.handTop,
          ctx.stage.width,
          ctx.stage.height,
        );
      }
      const prev = projectedRef.current;
      projectedRef.current = next;
      if (hasAnchorListeners()) {
        notifyAnchorsChanged();
      }
      if (crestPresentationChanged(prev, next, ctx.stage)) {
        setProjected(next);
      }
    },
    [],
  );

  // Sync active DOM-anchored overlays when structural projection state changes.
  useLayoutEffect(() => {
    if (hasAnchorListeners()) notifyAnchorsChanged();
  }, [projected]);

  useLayoutEffect(() => {
    const node = root.current;
    if (!node) return;
    const measure = () => {
      const width = node.clientWidth;
      const height = node.clientHeight;
      setStage((prev) =>
        prev.width === width && prev.height === height ? prev : { width, height },
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  // Dice and pets answer a touch without the game's involvement.
  const playToy = useRef<(toy: "die" | "coin" | "pet", petId?: string) => void>(() => {});
  const { renderer, host } = useTableRenderer(
    { backSpec, sleeveFinish, sleeveSpec, playmatId, playmatEffect, deckBoxColors, diceStyle },
    onRoomFailure,
    {
      onProject: handleProject,
      onPlaymatsReady: () => setPlaymatsReady(true),
      onLoadProgress: (value) => onLoadProgress?.(value),
      onMetrics: (value) => onMetrics?.(value),
      onDiceRoll: ({ sides }) => playToy.current(sides === 2 ? "coin" : "die"),
      onPetInteract: ({ petId }) => playToy.current("pet", petId),
    },
    prepared,
  );
  const mountedScene = renderer?.scene ?? null;
  useEffect(() => {
    const node = root.current;
    if (!node || !mountedScene) return;
    let timeout: number | undefined;
    const restored = () => window.clearTimeout(timeout);
    const lost = () => {
      restored();
      timeout = window.setTimeout(() => onRoomFailure(new Error("WebGL context unavailable")), 8000);
    };
    node.addEventListener("webglcontextlost", lost, true);
    node.addEventListener("webglcontextrestored", restored, true);
    return () => {
      restored();
      node.removeEventListener("webglcontextlost", lost, true);
      node.removeEventListener("webglcontextrestored", restored, true);
    };
  }, [mountedScene, onRoomFailure]);
  const roomReady = mountedScene !== null && readyScene === mountedScene &&
    readyUrl === roomRequest.manifestUrl;
  useLayoutEffect(() => {
    if (!mountedScene) return;
    sceneRef.current = mountedScene;
    onSceneHandle?.(mountedScene);
    return () => {
      sceneRef.current = null;
      onSceneHandle?.(null);
    };
  }, [mountedScene, onSceneHandle]);

  // Incremental cosmetics hot-swap (zero WebGL teardown when changing sleeves, playmats, deck box, or dice).
  useEffect(() => {
    mountedScene?.setCosmetics({
      backSpec,
      sleeveFinish,
      sleeveSpec,
      playmatId,
      playmatEffect,
      playmatAssetBaseUrl: import.meta.env.BASE_URL,
      ...(deckBoxColors ? { deckBoxColors } : {}),
      ...(diceStyle ? { diceStyle } : {}),
    });
  }, [
    mountedScene,
    backSpec,
    sleeveFinish,
    sleeveSpec?.id,
    playmatId,
    playmatEffect.id,
    playmatEffect.seed,
    deckBoxColors,
    diceStyle,
  ]);

  useEffect(() => {
    if (!mountedScene || !renderer) return;
    let cancelled = false;
    setReadyScene(null);
    void renderer.load(roomRequest).then(
      (result) => {
        if (cancelled) return;
        if (result.status === "fail") onRoomFailure(result.reason);
        else {
          setReadyUrl(roomRequest.manifestUrl);
          setReadyScene(mountedScene);
        }
      },
      (error: unknown) => {
        if (!cancelled) onRoomFailure(error);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [mountedScene, renderer, roomRequest, onRoomFailure]);

  // Safety guard: once the room has settled, never let a missing playmat image hold the veil indefinitely.
  useEffect(() => {
    if (!roomReady || playmatsReady) return;
    const timer = window.setTimeout(() => setPlaymatsReady(true), 800);
    return () => window.clearTimeout(timer);
  }, [roomReady, playmatsReady]);

  // Warm initial visible card art immediately in parallel with 3D room loading
  // (capped at 1.8s after room+playmats settle so a slow CDN never blocks reveal).
  const [artLoaded, setArtLoaded] = useState(false);
  const [initialArtReady, setInitialArtReady] = useState(false);
  useEffect(() => {
    if (artLoaded) return;
    let cancelled = false;
    const urls = new Set<string>();
    for (const obj of snapshot.visibleObjects) {
      if (urls.size >= 16) break;
      const url = faceOf(obj);
      if (url) urls.add(url);
      const overlayUrl = faceDownScryfallUrl(obj.faceDown);
      if (overlayUrl) urls.add(overlayUrl);
    }
    if (urls.size === 0) {
      if (roomReady && playmatsReady) setArtLoaded(true);
      return;
    }
    let remaining = urls.size;
    const onDone = (): void => {
      remaining -= 1;
      if (!cancelled && remaining <= 0) setArtLoaded(true);
    };
    for (const url of urls) {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = onDone;
      img.onerror = onDone;
      img.src = url;
    }
    return () => {
      cancelled = true;
    };
  }, [artLoaded, roomReady, playmatsReady, snapshot.visibleObjects, faceOf]);

  useEffect(() => {
    if (!roomReady || !playmatsReady || initialArtReady) return;
    let cancelled = false;
    const finish = (): void => {
      if (cancelled) return;
      window.requestAnimationFrame(() => {
        if (cancelled) return;
        window.requestAnimationFrame(() => {
          if (!cancelled) setInitialArtReady(true);
        });
      });
    };
    if (artLoaded) {
      finish();
      return () => {
        cancelled = true;
      };
    }
    const cap = window.setTimeout(finish, 1800);
    return () => {
      cancelled = true;
      window.clearTimeout(cap);
    };
  }, [roomReady, playmatsReady, artLoaded, initialArtReady]);

  const tableReady = roomReady && playmatsReady && initialArtReady;
  useEffect(() => {
    onReadyChange(tableReady);
  }, [tableReady, onReadyChange]);

  // Clear hover highlight cleanly whenever switching between overview and seat views
  // so no hand card stays stuck lifted mid-camera-transition.
  const viewSeatKey = view.kind === "seat" ? view.seatId : null;
  const [clearTop, setClearTop] = useState<number>();
  useLayoutEffect(() => {
    const header = document.querySelector('[data-frame="hud-players"]');
    const back = document.querySelector("[data-return-seat]");
    if (!header) return;
    const measure = () => {
      const bottom = Math.max(
        header.getBoundingClientRect().bottom,
        back?.getBoundingClientRect().bottom ?? 0,
      );
      const next = bottom ? Math.ceil(bottom) + 12 : undefined;
      setClearTop((prev) => (prev === next ? prev : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(header);
    if (back) observer.observe(back);
    return () => observer.disconnect();
  }, [viewSeatKey, stage, tableReady]);
  useEffect(() => {
    setHoveredKey(null);
  }, [view.kind, viewSeatKey]);

  const role = spectating || presentingHand ? undefined : kingdomFace;
  const showRoleCard = !!role;
  const planechase = snapshot.planechase;
  const roll = planechase?.rollsThisTurn ?? planechase?.nextRollCost ?? 0;
  const rolling = useRef(false);
  const [handOrder, setHandOrder] = useState<HandOrder>();
  const layout = useMemo(
    () =>
      stage.width > 0
        ? layoutTable(
            snapshot,
            view,
            { ...stage, handRightInset, handBottomInset, showRoleCard },
            clearBottom,
            isPlayable,
            handOrder,
            seatPets,
            (card) => {
              const mark = marks?.get(card.handle);
              // Keep the row stable as choices temporarily reach their limit.
              if (individualCards?.has(card.handle) || mark === "gold" || mark === "linked" ||
                  (targetingActive && mark === "teal"))
                return card.handle;
              return `${mark ?? ""}:${!!isOffered?.(card)}`;
            },
            movementFrame
              ? (handle) => movementFrame.objectVisualIds.get(handle)
              : undefined,
          )
        : {
            clearBottom,
            handOrder,
            placements: [],
            planarDie: undefined,
            playmats: [],
            slots: [],
            roomReversed: false,
            focusedSeatId: view.kind === "seat" ? view.seatId : null,
            tilted: view.kind === "seat",
          },
    [snapshot, view, stage, clearBottom, handRightInset, handBottomInset, showRoleCard, isPlayable, handOrder, seatPets, marks, isOffered, individualCards, targetingActive, movementFrame],
  );
  useLayoutEffect(() => {
    if (layout.handOrder !== handOrder) setHandOrder(layout.handOrder);
  }, [handOrder, layout.handOrder]);

  const handTucked = tuckHand && !clearBottom;
  // A horizontal drag across a raised phone hand must stay outside the play area.
  const playBoundary = Math.min(
    stage.height * 0.72,
    stage.height - layout.clearBottom - 18,
  );
  const canDrop = (
    drag: NonNullable<typeof handDragRef.current>,
    x: number,
    y: number,
    clientY: number,
  ) =>
    x >= 0 && x < stage.width && y >= 0 && y < playBoundary &&
    drag.startY - clientY > 18 &&
    !!isPlayable?.(drag.object);
  // The opening dialog hides the viewer's fan. Prepare those known scans in
  // the scene cache now so the first frame after Keep can bind them directly.
  useEffect(() => {
    if (!presentingHand || !mountedScene) return;
    for (const placement of layout.placements) {
      if (placement.zone !== "hand" || placement.seatId !== snapshot.viewerSeatId ||
          placement.kind === "back" || placement.kind === "library") continue;
      const object = visibleObject(placement);
      if (object?.identity.kind !== "known") continue;
      const url = faceOf(object);
      if (url) mountedScene.prepareFace(url);
    }
  }, [presentingHand, mountedScene, layout.placements, snapshot.viewerSeatId, faceOf]);

  const visiblePlacements = useMemo(
    () =>
      hiddenHandHandle || presentingHand
        ? layout.placements.filter(
            (placement) =>
              !(
                (presentingHand &&
                  (placement.zone === "hand" || placement.inHandFan) &&
                  placement.seatId === snapshot.viewerSeatId) ||
                (placement.zone !== "pile" &&
                  placement.object?.handle === hiddenHandHandle)
              ),
          )
        : layout.placements,
    [
      layout.placements,
      hiddenHandHandle,
      presentingHand,
      snapshot.viewerSeatId,
    ],
  );

  const handSlots = useMemo(
    () => handHitSlots(visiblePlacements, handTucked, stage.height - handBottomInset),
    [visiblePlacements, handTucked, stage.height, handBottomInset],
  );
  const activeInspectKey = physicalInspection?.key ?? null;
  // The server can replace every handle under a stationary mouse. Reacquire
  // the actual hit slot after commit, without retaining the retired card.
  useLayoutEffect(() => {
    if (!hoveredKey || handDragRef.current || activeInspectKey || freeLook ||
        visiblePlacements.some(p => p.key === hoveredKey)) return;
    const hit = Array.from(handSlots.keys()).find(key => hitAnchorNodes.current.get(key)?.matches(":hover"));
    setHoveredKey(hit ?? null);
  }, [handSlots, hoveredKey, activeInspectKey, freeLook, visiblePlacements]);
  const handTop = Math.min(...Array.from(handSlots.values(), (slot) => slot.top));
  useEffect(() => {
    if (hoveredKey && handSlots.has(hoveredKey)) return;
    const timer = window.setTimeout(() => {
      raisedHandKey.current = null;
      if (portraits.current) portraits.current.style.clipPath = "";
      for (const node of hitAnchorNodes.current.values()) setOverlayClip(node, "");
    }, HAND_RETURN_MS);
    return () => window.clearTimeout(timer);
  }, [hoveredKey, handSlots]);
  // Only the complete, visible hand can be rearranged. Command, role and
  // exile shortcuts keep their own slots, even when they share the fan.
  const hand = useMemo(() => {
    if (spectating || !layout.handOrder || hiddenHandHandle || presentingHand || pendingLand) return [];
    const cards = visiblePlacements.filter((p) =>
      p.zone === "hand" && !p.opponentFan && p.seatId === snapshot.viewerSeatId);
    return cards.length === layout.handOrder.faces.length && cards.length > 1 ? cards : [];
  }, [layout.handOrder, visiblePlacements, snapshot.viewerSeatId, hiddenHandHandle, presentingHand, pendingLand, spectating]);
  const insertionAt = (key: string, x: number, y: number) =>
    x >= 0 && x < stage.width && y >= handTop - 16 && y < stage.height
      ? cardInsertion(hand, key, x)
      : null;
  const moveHand = (from: number, to: number) => {
    const order = layout.handOrder;
    if (!order) return;
    const next = moveHandOrder(order, from, to);
    if (next === order) return;
    setHandOrder(next);
    sceneRef.current?.playCardInteraction("reorder");
  };
  const handPreview = draggedCard && !draggedCard.overPlayZone
    ? insertionAt(draggedCard.key, draggedCard.x, draggedCard.y)
    : null;
  const seatDecks = useMemo(() => {
    const decks = new Map<string, NonNullable<LiveSceneCard["deck"]>>();
    for (const [seatId, appearance] of seatAppearances ?? []) {
      const sleeve = resolveSleeve3DSpec(appearance.sleeveId);
      const cardTier = appearance.cardEffectId
        ? wearTierOf(appearance.cardEffectId, "card")
        : null;
      const sleeveTier = appearance.sleeveEffectId
        ? wearTierOf(appearance.sleeveEffectId, "sleeve")
        : null;
      decks.set(seatId, {
        sleeve,
        back: resolveDeckSleeve(appearance),
        printedBack: resolveDeckSleeve({ sleeveId: null, backId: appearance.backId }),
        finish: resolveSleeveFinish(sleeve?.id ?? appearance.sleeveId),
        viewer: seatId === snapshot.viewerSeatId,
        ...(cardTier
          ? { cardEffect: { tier: cardTier, seed: seatCosmeticSeed(seatId, "card") } }
          : {}),
        ...(sleeveTier
          ? {
              sleeveEffect: {
                tier: sleeveTier,
                seed: seatCosmeticSeed(seatId, "sleeve"),
              },
            }
          : {}),
      });
    }
    return decks;
  }, [seatAppearances, snapshot.viewerSeatId]);

  interaction.setMandatoryDecision(Boolean(cameraDisabled && !activeInspectKey && !physicalPile));
  interaction.setTargetingActive(Boolean(targetingActive));
  interaction.setCombatSelectionActive(Boolean(eligibleAttackers?.size));
  interaction.setInspectedCard(activeInspectKey);
  interaction.setExpandedPile(physicalPile?.pileKey ?? null);

  useEffect(() => {
    if (activeInspectKey || physicalPile) setHoveredKey(null);
  }, [activeInspectKey, physicalPile]);

  const priorLand = useRef(pendingLand);
  useLayoutEffect(() => { priorLand.current = pendingLand; }, [pendingLand]);
  const liveMovementFrame = useMemo((): LiveMovementFrame | null => {
    if (!movementFrame) return null;
    return {
      continuityMode: movementFrame.continuityMode,
      fromEventSequence: movementFrame.fromEventSequence,
      toEventSequence: movementFrame.toEventSequence,
      events: movementFrame.events,
    };
  }, [movementFrame]);
  const castOffersBySource = useMemo(() => {
    const map = new Map<string, CastOffer>();
    for (const offer of castOffers ?? []) {
      map.set(offer.source, offer);
    }
    return map;
  }, [castOffers]);
  const sceneCards = useMemo((): LiveSceneCard[] => {
    const land = priorLand.current;
    const heldLandRect = land ? projectedRef.current.get(land.handle) : undefined;
    const landArrival = heldLandRect
      ? { x: heldLandRect.centerX, y: heldLandRect.centerY, width: heldLandRect.width }
      : land?.release;
    const landVisualId =
      land?.visualId ?? (land ? movementFrame?.objectVisualIds.get(land.handle) : undefined);
    return visiblePlacements.map((placement) => {
      const { kind, zone } = placement;
      const slot = handPreview?.positions.get(placement.key) ?? placement;
      const object = visibleObject(placement);
      const inFan =
        !placement.opponentFan && (zone === "hand" || placement.inHandFan);
      const y =
        slot.y + (handTucked && inFan ? placement.width * 0.24 : 0) +
        (!combatState && attackers?.has(placement.key) && zone === "battlefield"
          ? Math.sign(stage.height / 2 - placement.y) * placement.width * .23 : 0);
      // Keep the original hand actor above the table while awaiting the
      // server. A rejected drop settles back into its reserved fan slot.
      const pending = inFan && pendingLand?.handle === placement.key;
      const printed =
        object?.identity.kind === "known"
          ? object.identity.characteristics
          : null;
      const isFaceDownPermanent =
        zone === "battlefield" && Boolean(object?.faceDown);
      const faceDownOverlayUrl = isFaceDownPermanent
        ? faceDownScryfallUrl(object?.faceDown)
        : undefined;
      const print = object ? visiblePrint(prints, object) : undefined;
      const faceUrl = placement.roleCard
        ? role?.url
        : placement.helperCard
          ? helperFaceUrls?.get(placement.key)
          : object && kind !== "back" && kind !== "library" && !isFaceDownPermanent
            ? faceOf(object)
            : undefined;
      const isTransformedOnTable = Boolean(object?.transformFace?.backFaceUp);
      const backFaceUrl =
        object &&
        object.identity.kind === "known" &&
        !isFaceDownPermanent &&
        print?.backUrl
          ? ((isTransformedOnTable ? print.url : print.backUrl) ?? undefined)
          : undefined;
      const inspectFaceUrl =
        isFaceDownPermanent && object?.identity.kind === "known"
          ? (print?.url ?? faceOf(object))
          : undefined;
      const battlefieldAbilities =
        object && zone === "battlefield" && canActivate
          ? projectedActivatableAbilities(object)
          : [];
      const baseRim = pending
        ? null
        : resolveRim(placement, marks, isOffered, isPlayable);
      const isActivatableHelper = Boolean(
        placement.helperCard &&
          !spectating &&
          placement.seatId === snapshot.viewerSeatId &&
          placement.helperCard.emblemIndex !== undefined &&
          activatableEmblemIndices?.has(placement.helperCard.emblemIndex),
      );
      const activatableRim: LiveCardRim | null =
        !pending && !baseRim && (battlefieldAbilities.some((a) => a.kind !== "mana") || isActivatableHelper)
          ? "teal"
          : null;
      const hoverRim: LiveCardRim | null =
        !pending && !baseRim && !activatableRim && battlefieldAbilities.some((a) => a.kind === "mana")
          ? "teal"
          : null;
      const offer = object && canActivate ? castOffersBySource.get(object.handle) : undefined;
      const hoverPaySources =
        offer?.paySources?.length
          ? offer.paySources
          : battlefieldAbilities.length === 1 && battlefieldAbilities[0]?.activation?.paySources?.length
            ? battlefieldAbilities[0].activation.paySources
            : undefined;
      const foldedKeys = placement.landStack?.folded.length
        ? placement.landStack.folded.map((card) => card.handle)
        : undefined;
      const resolvedVisualId =
        object && zone !== "pile"
          ? movementFrame?.objectVisualIds.get(object.handle)
          : undefined;
      const isPendingLandArrival = Boolean(
        land &&
          landArrival &&
          zone === "battlefield" &&
          (placement.key === land.handle ||
            (landVisualId && resolvedVisualId === landVisualId)),
      );
      const cardTypes = object?.publicProperties?.cardTypes ?? [];
      const isLandCard =
        cardTypes.includes("land") && !cardTypes.includes("creature");
      const isPermanentCard =
        zone === "battlefield" ||
        cardTypes.some(
          (type) =>
            type === "land" ||
            type === "creature" ||
            type === "artifact" ||
            type === "enchantment" ||
            type === "planeswalker" ||
            type === "battle",
        );
      return {
        key: placement.key,
        visualId: resolvedVisualId,
        arrival: isPendingLandArrival ? landArrival ?? undefined : undefined,
        deck: cosmeticsOverride
          ? undefined
          : seatDecks.get(object?.ownerSeatId ?? placement.seatId),
        kind: isFaceDownPermanent ? "back" : kind,
        zone: inFan ? "hand" : zone === "pile" ? "pile" : "battlefield",
        faceDown: zone === "pile" && !placement.planar && !object && Boolean(placement.count),
        x: pending
          ? Math.max(stage.width * 0.2, Math.min(stage.width * 0.8, pendingLand.release?.x ?? stage.width / 2))
          : slot.x,
        y: pending
          ? Math.max(stage.height * 0.38, Math.min(stage.height * 0.65, pendingLand.release?.y ?? stage.height * 0.6))
          : y,
        width: pending ? pendingLand.release?.width ?? placement.width : placement.width,
        rotateDeg: pending ? 0 : slot.rotate,
        order: slot.order,
        count: placement.count,
        thickness: placement.thickness,
        rearRow: placement.rearRow,
        pileSeatId: zone === "pile" && !placement.planar && !placement.scheme ? placement.seatId : undefined,
        faceUrl,
        backFaceUrl,
        inspectFaceUrl,
        faceDownOverlayUrl,
        landscape: print?.layout === "planar" || Boolean(placement.planar),
        fallback: placement.roleCard && role
          ? { name: role.name, typeLine: role.typeLine, rulesText: role.oracleText }
          : placement.helperCard
            ? {
                name: placement.helperCard.name,
                typeLine: placement.helperCard.typeLine,
                rulesText: placement.helperCard.oracleText,
              }
            : printed
          ? {
              name: printed.name,
              typeLine: printed.typeLine,
              rulesText: printed.rulesText,
              stats:
                printed.printedPower != null && printed.printedToughness != null
                  ? `${printed.printedPower}/${printed.printedToughness}`
                  : undefined,
            }
          : undefined,
        rim: baseRim,
        activatableRim,
        hoverRim,
        hoverPaySources,
        foldedKeys,
        sourceZone: placement.helperCard
          ? undefined
          : zone === "command" || zone === "exile"
            ? zone
            : undefined,
        print: faceUrl || inspectFaceUrl ? print?.treatment : undefined,
        colorHex: object ? objectColorHex(object) : undefined,
        isLand: object ? isLandCard : undefined,
        isPermanent: object ? isPermanentCard : undefined,
        impactTier: object ? permanentImpactTier(object) : undefined,
        isViewer:
          (object?.controllerSeatId ?? object?.ownerSeatId ?? placement.seatId) ===
          snapshot.viewerSeatId,
      };
    });
  }, [
    visiblePlacements,
    handPreview,
    role,
    pendingLand,
    stage,
    seatDecks,
    cosmeticsOverride,
    handTucked,
    attackers,
    faceOf,
    prints,
    marks,
    canActivate,
    castOffersBySource,
    combatState,
    movementFrame,
    isOffered,
    isPlayable,
    snapshot.viewerSeatId,
  ]);

  const seatCount = snapshot.players.length;

  const cameraDrag = useTableGestures(root, {
    view,
    viewer: snapshot.viewerSeatId,
    slots: layout.slots,
    scene: mountedScene,
    interaction,
    disabled:
      !tableReady ||
      cameraDisabled ||
      freeLook ||
      !!draggedCard ||
      Boolean(activeInspectKey) ||
      Boolean(physicalPile),
    onChangeView,
    onLanding,
  });

  const seatSeals = useMemo((): readonly LiveSceneSeatSeal[] => {
    return snapshot.players
      .filter((player) => !player.eliminated)
      .map((player) => {
        const badge = seatBadges?.get(player.seatId);
        const portrait = badge?.portrait?.artUrl
          ? badge.portrait
          : defaultPortraitForSeed(player.seatId);
        return {
          seatId: player.seatId,
          sealId: badge?.sealId ?? DEFAULT_UNBADGED_SEAL_ID,
          portraitUrl: portrait.artUrl,
          portraitCrop: portrait.crop,
          isViewer: player.seatId === snapshot.viewerSeatId,
          targetable: Boolean(
            targetingActive &&
            onTargetSeat &&
            targetableSeats?.has(player.seatId),
          ),
          targeted: Boolean(targetedSeats?.has(player.seatId)),
        };
      });
  }, [
    snapshot.players,
    snapshot.viewerSeatId,
    seatBadges,
    targetingActive,
    onTargetSeat,
    targetableSeats,
    targetedSeats,
  ]);

  const scenePlaymats = useMemo(
    () =>
      layout.playmats.map((mat) => {
        const appearance = seatAppearances?.get(mat.seatId);
        const playmatEffectId =
          !cosmeticsOverride && appearance?.playmatEffectId
            ? playmatEffectIdOf(appearance.playmatEffectId)
            : undefined;
        return {
          ...mat,
          diceId: mat.isViewer ? diceStyle : appearance?.diceId,
          playmatId: cosmeticsOverride ? undefined : appearance?.playmatId,
          ...(playmatEffectId
            ? {
                playmatEffect: {
                  id: playmatEffectId,
                  seed: mat.isViewer ? viewerMatSeed : seatCosmeticSeed(mat.seatId, "playmat"),
                },
              }
            : {}),
        };
      }),
    [layout.playmats, cosmeticsOverride, seatAppearances, viewerMatSeed, diceStyle],
  );

  const scenePlanarDie = useMemo(
    () =>
      layout.planarDie && planechase
        ? {
            ...layout.planarDie,
            key: [snapshot.basis.gameId, snapshot.turn?.number, roll, planechase.lastRoll].join("/"),
            outcome: planechase.lastRoll,
            index: roll,
          }
        : undefined,
    [layout.planarDie, planechase, snapshot.basis.gameId, snapshot.turn?.number, roll],
  );

  const effectivePile = useMemo(
    () =>
      cosmeticsOverride && physicalPile
        ? {
            ...physicalPile,
            cards: physicalPile.cards.map((c) => ({ ...c, deck: undefined })),
          }
        : physicalPile,
    [cosmeticsOverride, physicalPile],
  );
  const effectiveCasting = useMemo(
    () =>
      cosmeticsOverride && physicalCasting
        ? { ...physicalCasting, deck: undefined }
        : physicalCasting,
    [cosmeticsOverride, physicalCasting],
  );
  const effectiveStack = useMemo(
    () =>
      cosmeticsOverride && physicalStack
        ? {
            ...physicalStack,
            items: physicalStack.items.map((item) => ({ ...item, deck: undefined })),
          }
        : physicalStack,
    [cosmeticsOverride, physicalStack],
  );
  const effectiveOpeningHand = useMemo(
    () =>
      cosmeticsOverride && physicalOpeningHand
        ? {
            ...physicalOpeningHand,
            cards: physicalOpeningHand.cards.map((c) => ({ ...c, deck: undefined })),
          }
        : physicalOpeningHand,
    [cosmeticsOverride, physicalOpeningHand],
  );
  const effectiveDecisionTray = useMemo(
    () =>
      cosmeticsOverride && physicalDecisionTray
        ? {
            ...physicalDecisionTray,
            zones: physicalDecisionTray.zones.map((z) => ({
              ...z,
              cards: z.cards.map((c) => ({ ...c, deck: undefined })),
            })),
          }
        : physicalDecisionTray,
    [cosmeticsOverride, physicalDecisionTray],
  );

  useEffect(() => {
    if (!mountedScene || stage.width <= 0 || stage.height <= 0) return;
    mountedScene.update({
      stage,
      tilted: layout.tilted,
      roomReversed: layout.roomReversed,
      cards: sceneCards,
      planarDie: scenePlanarDie,
      playmats: scenePlaymats,
      seatSeals,
      seatPets,
      focusedSeatId: layout.focusedSeatId,
      openingFrame,
      draggedCard,
      cameraDrag,
      clearTop,
      clearBottom: layout.clearBottom,
      handBottomInset: Math.max(clearBottom, handBottomInset),
      handRightInset,
      quickCamera,
      cameraCue,
      cameraTuning,
      hoveredKey:
        activeInspectKey || physicalPile || hoveredKey === pendingLand?.handle
          ? null
          : hoveredKey,
      inspection: physicalInspection,
      pile: effectivePile,
      casting: effectiveCasting,
      stack: effectiveStack,
      openingHand: effectiveOpeningHand,
      decisionTray: effectiveDecisionTray,
      combat: combatState,
      movementFrame: liveMovementFrame,
      reducedMotion: reduced,
      seatCount,
      graphicsQuality,
      cameraAngle,
      freeLook,
    });
  }, [
    mountedScene,
    stage,
    layout.tilted,
    scenePlanarDie,
    layout.roomReversed,
    scenePlaymats,
    seatSeals,
    seatPets,
    layout.focusedSeatId,
    openingFrame,
    sceneCards,
    pendingLand,
    draggedCard,
    cameraDrag,
    layout.clearBottom,
    clearBottom,
    handBottomInset,
    clearTop,
    handRightInset,
    quickCamera,
    cameraCue,
    cameraTuning,
    hoveredKey,
    activeInspectKey,
    physicalInspection,
    effectivePile,
    effectiveCasting,
    effectiveStack,
    effectiveOpeningHand,
    effectiveDecisionTray,
    combatState,
    liveMovementFrame,
    reduced,
    seatCount,
    graphicsQuality,
    cameraAngle,
    freeLook,
  ]);

  const playTableSound = useMatchFeedback({
    snapshot: feedbackSnapshot ?? snapshot,
    movementFrame,
    sceneRef,
    scene: mountedScene,
    active: feedbackActive,
    audible,
    volume: effectsVolume,
    outcome,
  });
  playToy.current = (toy, petId) => playTableSound(
    toy === "pet" ? { kind: "pet-react", ...(petId ? { petId } : {}) }
      : { kind: toy === "coin" ? "coin-flip" : "dice-roll", ...tableTossTiming(toy, reduced) },
  );

  const viewerSeat = snapshot.viewerSeatId;
  const latestProjected =
    projectedRef.current.size > 0 ? projectedRef.current : projected;

  const dieRect = latestProjected.get("plane:die");
  const rollLabel = planechase?.nextRollCost ? `Roll planar die for ${planechase.nextRollCost} mana` : "Roll planar die for free";
  const rollHint = !onRollPlanarDie &&
    "Roll in your main phase with priority, an empty stack and enough floating mana.";

  projectionContextRef.current = {
    carriedKey: draggedCard?.key,
    handSlots,
    handTop,
    hoveredKey,
    stage,
  };

  const shortcuts = new Set(
    visiblePlacements
      .filter((p) => p.inHandFan || p.opponentFan)
      .map((p) => p.object?.handle),
  );
  const hitItem = (placement: Placement): ReactElement => {
    const { kind, zone } = placement;
    const object = visibleObject(placement);
    const inFan =
      !placement.opponentFan && (zone === "hand" || placement.inHandFan);
    const pile = kind === "library" || kind === "exile" || kind === "graveyard";
    const anchored = object && !(pile && shortcuts.has(object.handle));
    // The accessible hit strip can be much smaller than the raised card.
    const sourceRect = (button: HTMLButtonElement) => {
      const bounds = root.current?.getBoundingClientRect();
      const card = projectedRef.current.get(placement.key);
      if (!bounds || !card) return button.getBoundingClientRect();
      return new DOMRect(bounds.left + card.left, bounds.top + card.top, card.width, card.height);
    };
    const inspectCard = (button: HTMLButtonElement) => {
      if (!object) return;
      setHoveredKey(null);
      onCardInspect?.(object, sourceRect(button));
    };
    const slot = handSlots.get(placement.key);
    const name = cardName(object);
    const owner = (seatNames.get(placement.seatId) ?? "").replace(/\s*·\s*Out$/, "");
    const mine = !spectating && placement.seatId === viewerSeat;
    const handIndex = mine && zone === "hand" ? hand.indexOf(placement) : -1;
    const ownerPossessive = mine ? "Your" : owner ? `${owner}’s` : "";
    const ownerPossessiveLower = mine ? "your" : owner ? `${owner}’s` : "";
    const cardCount = (n: number | undefined) => `${n} ${n === 1 ? "card" : "cards"}`;
    const label = placement.roleCard ? `${role?.name}, Kingdoms role. ${role?.oracleText}`
      : placement.helperCard ? `${placement.helperCard.name}${owner ? ` (${owner})` : ""}. ${placement.helperCard.oracleText}`
      : placement.scheme === "departed" ? `Departed schemes, ${cardCount(placement.count)}`
      : placement.scheme === "deck" ? `Scheme deck, ${cardCount(placement.count)}`
      : placement.scheme ? `${name}, ${placement.scheme} scheme`
      : placement.planar === "active" ? `${name}, active planar card. ${planechase?.deckSize} in planar deck`
      : placement.planar === "departed" ? `Departed planes, ${cardCount(placement.count)}` : pile
      ? `${ownerPossessive ? ownerPossessive + " " : ""}${kind}`
      : zone === "exile"
        ? `${name}, ${mine ? "playable from exile" : "in exile"}`
        : zone === "hand"
          ? object
            ? `${name}, in ${ownerPossessiveLower ? `${ownerPossessiveLower} ` : ""}hand`
            : `${ownerPossessive ? `${ownerPossessive} ` : ""}hand card`
          : zone === "command"
            ? `${ownerPossessive ? `${ownerPossessive} ` : ""}${object?.revealedCompanion ? "companion" : "commander"} ${name}${object?.revealedCompanion ? "" : ", in command zone"}`
            : `${!mine && owner ? `${owner}’s ` : ""}${name}${object?.tapped ? ", tapped" : ""}`;
    // Identical tokens share a fan. Draw the readout once on the leading copy.
    const permanent =
      zone === "battlefield" &&
      !placement.opponentFan &&
      (kind === "card" || (kind === "back" && Boolean(object)))
        ? object
        : null;
    const stats =
      permanent &&
      battlefieldStats(permanent, reconstructedDescriptors?.get(permanent.handle));
    const counters = permanent && battlefieldCounters(permanent);
    const designations = permanent ? battlefieldDesignations(permanent) : [];
    const leading = !placement.group || placement.group[0] === object || !!object?.attachedTo;
    const copies = leading && permanent && placement.group && !placement.landStack &&
      !placement.group.some(card => card.attachedTo) ? placement.group.length : null;
    const description = [
      stats?.description,
      permanent?.faceDown && "Face down",
      ...designations,
      copies && `${copies} copies`,
      counters?.description,
    ].filter(Boolean).join(", ");
    const casts =
      zone === "command" ? object?.commander?.commandZoneCasts : null;
    const commandBadge =
      casts && casts !== "0" ? `+${2 * Number(casts)}` : null;
    const inert = (kind === "back" && !object) ||
      (inFan && pendingLand?.handle === placement.key);
    const playable = object && !placement.opponentFan &&
      (inFan || zone === "command" || zone === "exile") && isPlayable?.(object);
    const canDrag = !inert && inFan && mine && object &&
      (handIndex >= 0 || (onCardPlay && playable));
    const badgeText = [commandBadge, ...(!permanent && object && kind === "card"
      ? object.counters.map(entry => `${entry.count} ${entry.name}`) : [])].filter(Boolean).join(" · ");

    const isTargetable = Boolean(
      targetingActive &&
      object &&
      (isOffered?.(object) || marks?.has(object.handle)),
    );
    const cardCursor = resolveCardCursor({
      targetKind: pile ? "pile" : "card",
      held: holding && draggedCard?.key === placement.key,
      targetingActive,
      targetable: isTargetable,
      interactive: !inert,
      disabled: inert,
    });

    const hitReactKey =
      (object && !pile ? movementFrame?.objectVisualIds.get(object.handle) : undefined) ??
      placement.key;

    return (
      <div
        key={hitReactKey}
        ref={(node) => {
          if (!node) {
            hitAnchorNodes.current.delete(placement.key);
            return;
          }
          hitAnchorNodes.current.set(placement.key, node);
          // Projection writes geometry between React commits. Always restore
          // the entire resting slot on exit, even if its initial and final
          // React values were identical during an interrupted lift.
          positionHitAnchor(node, hitRect(latestProjected, placement.key), slot,
            hoveredKey === placement.key, handTop, stage.width, stage.height, placement);
        }}
        className={s.hitAnchor}
        data-anchor={anchored ? `card:${object.handle}` : undefined}
        data-landscape-face={permanent?.publicProperties?.cardTypes.includes("battle") || undefined}
        style={{
          visibility: placement.key === activeInspectKey ? "hidden" : undefined,
          zIndex:
            !pile && hoveredKey === placement.key
              ? 500 + placement.order
              : inFan
                ? 200 + placement.order
                : placement.order,
        }}
      >
        <button
          type="button"
          className={canDrag ? `${s.hitButton} ${grip}` : s.hitButton}
          data-card-cursor={cardCursor}
          data-board-card={inFan ? undefined : placement.seatId}
          data-opponent-fan={placement.opponentFan || undefined}
          data-pile={placement.scheme ? "scheme-" + placement.scheme : placement.planar ?? (pile ? kind : undefined)}
          data-home-library={mine && kind === "library" ? "" : undefined}
          data-zone={zone === "pile" ? "battlefield" : zone}
          data-playable={playable ? "true" : undefined}
          data-offered={object && isOffered?.(object) ? "true" : undefined}
          data-mark={object ? marks?.get(object.handle) : undefined}
          aria-pressed={targetingActive && object && marks?.has(object.handle)
            ? marks.get(object.handle) === "gold" : undefined}
          aria-label={label}
          aria-description={description || undefined}
          aria-keyshortcuts={handIndex >= 0 ? "Alt+ArrowLeft Alt+ArrowRight" : undefined}
          onKeyDown={(event) => {
            if (handIndex < 0 || !event.altKey || holding ||
                (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
            event.preventDefault();
            event.stopPropagation();
            moveHand(handIndex, handIndex + (event.key === "ArrowLeft" ? -1 : 1));
          }}
          disabled={inert}
          onPointerEnter={event => {
            if (event.pointerType === "mouse" && !event.buttons && !activeInspectKey) setHoveredKey(placement.key);
          }}
          onPointerLeave={() => {
            setHoveredKey((current) =>
              current === placement.key ? null : current,
            );
          }}
          onPointerDown={(event) => {
            if (!canDrag || !object) return;
            if (!event.isPrimary || event.button !== 0) return;
            const decision = interaction.beginPointerDown({
              targetKind: "card",
              visualId: placement.key,
              pointerId: event.pointerId,
              pointerType: event.pointerType,
              clientX: event.clientX,
              clientY: event.clientY,
              thresholdPx: 7,
              holdDelayMs: Number.POSITIVE_INFINITY,
            });
            if (
              !decision.allowCardClick &&
              decision.owner !== "ordinary-card" &&
              decision.owner !== "targeting-combat"
            ) {
              interaction.endPointer(event.pointerId, true);
              return;
            }
            try {
              event.currentTarget.setPointerCapture(event.pointerId);
            } catch {
              // Synthetic pointer events in tests may not have an active pointerId.
            }
            skipHandClick.current = false;
            const bounds = root.current?.getBoundingClientRect();
            const proj = projectedRef.current.get(placement.key);
            const pointerStageX = bounds ? event.clientX - bounds.left : event.clientX;
            const pointerStageY = bounds ? event.clientY - bounds.top : event.clientY;
            const gripOffsetX = proj
              ? Math.max(-proj.width * 0.42, Math.min(proj.width * 0.42, pointerStageX - proj.centerX))
              : 0;
            const gripOffsetY = proj
              ? Math.max(-proj.height * 0.42, Math.min(proj.height * 0.42, pointerStageY - proj.centerY))
              : 0;
            const semanticZone = snapshot.zones.find((z) => z.handle === object.zone);
            handDragRef.current = {
              pointerId: event.pointerId,
              key: placement.key,
              visualId: movementFrame?.objectVisualIds.get(object.handle),
              zoneType: semanticZone?.zoneType,
              zoneOwnerSeatId: semanticZone?.ownerSeatId,
              object,
              startX: event.clientX,
              startY: event.clientY,
              lastX: event.clientX,
              lastY: event.clientY,
              lastMoveMs: performance.now(),
              gripOffsetX,
              gripOffsetY,
              active: false,
            };
          }}
          onPointerMove={(event) => {
            if (event.pointerType === "mouse" && !event.buttons && !activeInspectKey) setHoveredKey(placement.key);
            const drag = handDragRef.current;
            if (!drag || drag.key !== placement.key || drag.pointerId !== event.pointerId) return;
            const nowMs = performance.now();
            const dtSec = Math.min(0.05, Math.max(1 / 120, (nowMs - drag.lastMoveMs) / 1000));
            drag.lastMoveMs = nowMs;
            const proj = projectedRef.current.get(placement.key);
            const dragStep = interaction.handlePointerMove({
              pointerId: event.pointerId,
              clientX: event.clientX,
              clientY: event.clientY,
              dtSec,
              cardHalfWidthPx: Math.max(40, (proj?.width ?? placement.width) * 0.5),
              reducedMotion: reduced,
            });
            if (!drag.active && dragStep?.held) {
              drag.active = true;
              skipHandClick.current = true;
            }
            if (!drag.active) return;
            const bounds = root.current?.getBoundingClientRect();
            const x = bounds ? event.clientX - bounds.left : event.clientX;
            const y = bounds ? event.clientY - bounds.top : event.clientY;
            const velocityX = event.clientX - drag.lastX;
            const velocityY = event.clientY - drag.lastY;
            drag.lastX = event.clientX;
            drag.lastY = event.clientY;
            const overPlayZone = canDrop(drag, x, y, event.clientY);
            setDraggedCard({
              key: placement.key,
              x,
              y,
              gripOffsetX: drag.gripOffsetX,
              gripOffsetY: drag.gripOffsetY,
              velocityX,
              velocityY,
              overPlayZone,
            });
          }}
          onPointerUp={(event) => {
            const drag = handDragRef.current;
            if (!drag || drag.key !== placement.key || drag.pointerId !== event.pointerId) return;
            try {
              event.currentTarget.releasePointerCapture(event.pointerId);
            } catch {
              // Ignore if pointer capture was not active.
            }
            const proj = projectedRef.current.get(placement.key);
            // A quick flick can be coalesced to down/up with no intervening move.
            const finalStep = interaction.handlePointerMove({
              pointerId: event.pointerId,
              clientX: event.clientX,
              clientY: event.clientY,
              dtSec: 1 / 60,
              cardHalfWidthPx: Math.max(40, (proj?.width ?? placement.width) * 0.5),
              reducedMotion: reduced,
            });
            const releaseResult = interaction.endPointer(event.pointerId, false);
            if (drag.active || finalStep?.held || releaseResult?.wasHeld) {
              skipHandClick.current = true;
              const bounds = root.current?.getBoundingClientRect();
              const x = bounds ? event.clientX - bounds.left : event.clientX;
              const y = bounds ? event.clientY - bounds.top : event.clientY;
              const shouldPlay = canDrop(drag, x, y, event.clientY);
              handDragRef.current = null;
              setDraggedCard(null);
              setHoveredKey(null);
              if (shouldPlay && onCardPlay) {
                onCardPlay(drag.object, castOriginAtRelease(
                  drag.active ? projectedRef.current.get(drag.key) : undefined, x, y,
                ));
              } else {
                const drop = insertionAt(drag.key, x, y);
                if (drop) moveHand(drop.from, drop.to);
              }
              return;
            }
            handDragRef.current = null;
          }}
          onPointerCancel={(event) => {
            if (handDragRef.current?.pointerId === event.pointerId) releaseHand();
          }}
          onLostPointerCapture={(event) => {
            if (handDragRef.current?.pointerId === event.pointerId) releaseHand();
          }}
          onFocus={() => {
            if (!activeInspectKey) setHoveredKey(placement.key);
          }}
          onBlur={() => {
            setHoveredKey((current) =>
              current === placement.key ? null : current,
            );
          }}
          onContextMenu={(event) => {
            event.stopPropagation();
            if (placement.roleCard) {
              event.preventDefault();
              setHoveredKey(null);
              if (role) onInspectRole?.(sourceRect(event.currentTarget));
              return;
            }
            if (placement.helperCard) {
              event.preventDefault();
              setHoveredKey(null);
              onInspectHelper?.(placement.helperCard, sourceRect(event.currentTarget));
              return;
            }
            if (placement.planar === "departed" || placement.scheme === "departed") {
              event.preventDefault();
              setHoveredKey(null);
              onPile(placement.scheme ? "scheme" : "planar", placement.seatId);
              return;
            }
            if (pile && !placement.planar && !placement.scheme) {
              event.preventDefault();
              onPile(kind, placement.seatId);
              return;
            }
            if (placement.planar || placement.scheme || (object && !pile)) {
              event.preventDefault();
              inspectCard(event.currentTarget);
            }
          }}
          onClick={(event) => {
            if (placement.planar === "departed" || placement.scheme === "departed") {
              setHoveredKey(null);
              onPile(placement.scheme ? "scheme" : "planar", placement.seatId);
              return;
            }
            if (placement.planar || placement.scheme) {
              inspectCard(event.currentTarget);
              return;
            }
            if (placement.roleCard) {
              setHoveredKey(null);
              if (role) onInspectRole?.(sourceRect(event.currentTarget));
              return;
            }
            if (placement.helperCard) {
              setHoveredKey(null);
              const emblemIdx = placement.helperCard.emblemIndex;
              if (
                !spectating &&
                !targetingActive &&
                placement.seatId === viewerSeat &&
                emblemIdx !== undefined &&
                activatableEmblemIndices?.has(emblemIdx) &&
                onActivateEmblem
              ) {
                onActivateEmblem(emblemIdx);
                return;
              }
              onInspectHelper?.(placement.helperCard, sourceRect(event.currentTarget));
              return;
            }
            if (
              inFan &&
              event.detail !== 0 &&
              (skipHandClick.current ||
                !interaction.shouldAcceptCardClick(placement.key, false))
            ) {
              skipHandClick.current = false;
              return;
            }
            if (pile) {
              onPile(kind, placement.seatId);
              return;
            }
            // Inspect the badges without spending a mana ability. Target
            // selection and clicks on the card itself keep their usual path.
            if (permanent && !targetingActive && event.target instanceof Element &&
                event.target.closest("[data-card-counters]")) {
              onCard(permanent, "battlefield", sourceRect(event.currentTarget));
              return;
            }
            if (
              object && zone === "battlefield" && !targetingActive &&
              !placement.group?.some((card) => card.attachedTo)
            ) {
              const originRect = sourceRect(event.currentTarget);
              if (onActivatePermanent?.(object, originRect)) return;
              // In a stable folded land stack containing mixed tapped/untapped
              // copies, tapping the leading card activates an untapped folded
              // copy in place instead of expanding the physical 3D group fan.
              const untappedFolded = placement.landStack?.folded.find((card) => !card.tapped);
              if (untappedFolded && onActivatePermanent?.(untappedFolded, originRect)) return;
            }
            if (
              placement.group &&
              onGroup &&
              !targetingActive &&
              !marks?.has(object?.handle ?? "") &&
              !(object && isOffered?.(object))
            ) {
              onGroup(
                placement.group.some((c) => c.attachedTo)
                  ? "Attachments"
                  : name,
                placement.group,
              );
              return;
            }
            if (object && placement.opponentFan) {
              if (targetingActive && marks?.has(object.handle))
                onCard(object, "battlefield", sourceRect(event.currentTarget));
              else inspectCard(event.currentTarget);
              return;
            }
            if (object) onCard(object, zone === "pile" ? "battlefield" : zone, sourceRect(event.currentTarget));
          }}
        >
          <span className={s.raisedMask}>
          {permanent && eligibleAttackers?.has(permanent.handle) && !attackers?.has(permanent.handle) && (
            <span className={s.attackOffer} data-selected={marks?.get(permanent.handle) === "gold"} aria-hidden="true" />
          )}
          {leading && (stats || counters?.value) && (
            <span className={s.powerToughness} aria-hidden="true">
              {stats && <StatBadge stats={stats} />}
              {counters?.value && (counters.valueName === "loyalty"
                ? <LoyaltyBadge value={counters.value} />
                : <DefenseBadge value={counters.value} />)}
            </span>
          )}
          {copies && !permanent?.faceDown && <span className={s.copyCount} aria-hidden="true"><Signed text={`×${copies}`} /></span>}
          {leading && counters && counters.marks.length > 0 && <CardCounters marks={counters.marks} />}
          {leading && permanent && designations.length > 0 && <Designations card={permanent} />}
          {badgeText && <span className={s.badge} aria-hidden="true">{badgeText}</span>}
          </span>
        </button>
        {placement.landStack && placement.group && (
          <>
            {placement.landStack.folded.map(card => (
              <span key={card.handle} data-anchor={`card:${card.handle}`} className={s.foldedAnchor} />
            ))}
            <span className={s.raisedMask}>
            <button
              type="button"
              className={s.landCount}
              data-land-count={placement.landStack.count}
              data-far={placement.y < stage.height / 2 || undefined}
              aria-label={`Inspect ${placement.landStack.count} ${label}`}
              disabled={!onGroup || targetingActive}
              onClick={() => onGroup?.(name, placement.group!)}
            >
              <Signed text={`×${placement.landStack.count}`} />
            </button>
            </span>
          </>
        )}
      </div>
    );
  };

  return (
    <div
      ref={root}
      className={s.stage}
      data-match-table={view.kind}
      data-holding={holding || undefined}
      data-renderer="three-webgl2"
      data-graphics-quality={graphicsQuality}
      data-room-id={roomReady ? roomRequest.roomId : undefined}
      inert={!tableReady}
      data-free-look={freeLook ? "true" : undefined}
      onContextMenu={(event) => {
        if (targetingActive && onCancelTargeting) {
          event.preventDefault();
          onCancelTargeting();
        }
      }}
      role="group"
      aria-label={
        view.kind === "overview"
          ? "Whole table"
          : !spectating && view.seatId === viewerSeat
            ? "Your board"
            : seatNames.get(view.seatId)
              ? `${(seatNames.get(view.seatId) ?? "").replace(/\s*·\s*Out$/, "")}’s board`
              : "Board"
      }
    >
      <div ref={host} aria-hidden="true" />
      {!freeLook && (
        <div ref={hitLayer} className={s.hitLayer}>
          {visiblePlacements.map(hitItem)}
          {layout.planarDie && planechase && (
            <div className={s.hitAnchor} style={dieRect && {
              left: dieRect.left, top: dieRect.top, width: dieRect.width, height: dieRect.height,
            }} ref={node => {
              if (node) hitAnchorNodes.current.set("plane:die", node);
              else hitAnchorNodes.current.delete("plane:die");
            }}>
              <button type="button" className={s.hitButton} data-planar-die=""
                disabled={!onRollPlanarDie}
                aria-label={rollLabel}
                aria-description={[planechase.lastRoll && `Last roll ${planechase.lastRoll}`, rollHint]
                  .filter(Boolean).join(". ") || undefined}
                onClick={async () => {
                  if (!onRollPlanarDie || rolling.current) return;
                  rolling.current = true;
                  try { await onRollPlanarDie(); } finally { rolling.current = false; }
                }}
              >
                <span
                  className={s.planarDieBadge}
                  data-ready={onRollPlanarDie ? "true" : undefined}
                  aria-hidden="true"
                >
                  {planechase.nextRollCost ? `{${planechase.nextRollCost}}` : "Free"}
                  {planechase.lastRoll ? ` · ${planechase.lastRoll}` : ""}
                </span>
                <span className={s.planarDieHint} aria-hidden="true">{rollHint || rollLabel}</span>
              </button>
            </div>
          )}
          {/* Persistent 3D seat anchors so seat arrows always track each player's actual
              board seat (both on-screen and off-screen) instead of jumping to the top HUD bar. */}
          {snapshot.players.map((player) => {
            const seatKey = `seat-board:${player.seatId}`;
            const proj = latestProjected.get(seatKey);
            if (!proj) return null;
            return (
              <span
                key={`seat-anchor:${player.seatId}`}
                ref={(node) => {
                  if (node) seatAnchorNodes.current.set(seatKey, node);
                  else seatAnchorNodes.current.delete(seatKey);
                }}
                data-anchor={seatKey}
                aria-hidden="true"
                style={{
                  position: "absolute",
                  left: proj.centerX,
                  top: proj.centerY,
                  width: 1,
                  height: 1,
                  pointerEvents: "none",
                }}
              />
            );
          })}
          <div ref={portraits} className={s.hitLayer}>
          {snapshot.players.map((player) => {
            if (player.eliminated) return null;
            const isViewer = player.seatId === snapshot.viewerSeatId;
            const proj = latestProjected.get(`seat-board:${player.seatId}`);
            if (!proj || !isCrestVisible(proj, stage)) {
              return null;
            }
            const name = (seatNames.get(player.seatId) ?? "").replace(/\s*·\s*Out$/, "");
            const canTarget = Boolean(
              targetingActive &&
              onTargetSeat &&
              targetableSeats?.has(player.seatId),
            );
            const isTargeted = Boolean(targetedSeats?.has(player.seatId));
            const canFocus = Boolean(
              onSelectSeat &&
              (view.kind === "overview" || view.seatId !== player.seatId),
            );
            return (
              <BoardSeatCrest
                key={`seat-plate:${player.seatId}`}
                player={player}
                players={snapshot.players}
                visibleObjects={snapshot.visibleObjects}
                focusedSeatId={view.kind === "seat" ? view.seatId : snapshot.viewerSeatId}
                seatNames={seatNames}
                turnClock={seatTurnClocks?.get(player.seatId)}
                diameter={proj.width}
                anchorRef={(node) => {
                  const key = `seat-board:${player.seatId}`;
                  if (node) {
                    crestNodes.current.set(key, node);
                    positionCrest(node, projectedRef.current.get(key) ?? proj);
                  } else {
                    crestNodes.current.delete(key);
                  }
                }}
                canTarget={canTarget}
                isTargeted={isTargeted}
                ariaLabel={
                  canTarget
                    ? `${isTargeted ? "Remove target" : "Target"} ${isViewer ? "yourself" : name}`
                    : canFocus
                      ? isViewer && !spectating
                        ? "View your board"
                        : `View ${name}’s board`
                      : undefined
                }
                onClick={
                  canTarget
                    ? () => onTargetSeat?.(player.seatId)
                    : canFocus
                      ? () => onSelectSeat?.(player.seatId)
                      : undefined
                }
              />
            );
          })}
          </div>
        </div>
      )}
    </div>
  );
}
