import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import { useReducedMotion } from "motion/react";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import {
  mountLiveMatchScene,
  PROCEDURAL_FELT_ROOM_ID,
  type CameraAngleMode,
  type CameraEventCue,
  type GraphicsQuality,
  type LiveCameraTuning,
  type LiveCardRim,
  type LiveDraggedCard,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type LiveSceneCard,
  type LiveSceneSeatSeal,
  type LiveTargetingFocus,
  type ProjectedCardRect,
  type RenderLightingMode,
  type RoomMountRequest,
  type SceneMetrics,
} from "@spellwake/game-scene";
import {
  buildSealGemOverlays,
  DEFAULT_UNBADGED_SEAL_ID,
  type PortraitSealId,
} from "@spellwake/rank-emblem";
import { sealGlbBaseUrl } from "../../account/seal-assets";
import {
  CARD_RATIO,
  layoutTable,
  type Placement,
  type TableView,
} from "../../match/table-model";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import {
  useActiveDiceId,
  useActivePlaymat,
  useActivePlaymatEffect,
} from "../../cosmetics/use-active-playmat";
import {
  useCardBackUrl,
  useEquippedSleeveSpec,
  useSleeveFinish,
} from "../../cosmetics/use-card-back-url";
import { useActiveWearEffects } from "../../cosmetics/use-wear-effects";
import { notifyAnchorsChanged } from "./anchors";
import { BoardSeatCrest } from "./BoardSeatCrest";
import type { CardMark } from "./combat";
import type { MatchSeatBadge } from "./MatchLoadingScreen";
import * as s from "./match-table.css";

export const cardName = (object: PlayerObject | null): string =>
  object?.identity.kind === "known"
    ? object.identity.characteristics.name
    : "Hidden card";

/** Power and toughness, when they are no longer what the card prints. */
function changedStats(object: PlayerObject): string | null {
  if (object.identity.kind !== "known" || !object.publicProperties) return null;
  const { power, toughness } = object.publicProperties;
  if (power === null || toughness === null) return null;
  const printed = object.identity.characteristics;
  const damaged = object.damageMarked !== "0";
  if (
    !damaged &&
    printed.printedPower === power &&
    printed.printedToughness === toughness
  )
    return null;
  return `${power}/${toughness}`;
}

function resolveRim(
  placement: Placement,
  marks: ReadonlyMap<string, CardMark> | undefined,
  isOffered: ((object: PlayerObject) => boolean) | undefined,
  isPlayable: ((object: PlayerObject) => boolean) | undefined,
): LiveCardRim | null {
  const object = placement.object;
  if (!object) return null;
  const mark = marks?.get(object.handle);
  if (mark) return mark;
  if (isOffered?.(object)) return "offered";
  if (
    (placement.zone === "hand" || placement.zone === "command") &&
    isPlayable?.(object)
  )
    return "playable";
  return null;
}

function rectsChanged(
  prev: ReadonlyMap<string, ProjectedCardRect>,
  next: ReadonlyMap<string, ProjectedCardRect>,
): boolean {
  if (prev.size !== next.size) return true;
  for (const [key, rect] of next) {
    const old = prev.get(key);
    if (
      !old ||
      Math.abs(old.left - rect.left) > 0.5 ||
      Math.abs(old.top - rect.top) > 0.5 ||
      Math.abs(old.width - rect.width) > 0.5 ||
      Math.abs(old.height - rect.height) > 0.5
    ) {
      return true;
    }
  }
  return false;
}

/**
 * The live Three.js 3D match tabletop and baked Cycles room renderer.
 *
 * Every card, pressed sleeve, instanced library/graveyard stack, playmat, 3D room,
 * shadow, hover lift, tap rotation, VFX cue, and status rim renders on WebGL2.
 * Visually transparent accessible buttons track each 3D card's projected screen
 * rectangle so keyboard/touch input, screen readers, combat lines, damage pills,
 * and cast-target lines align pixel-accurately with the 3D meshes.
 */
export function MatchTable({
  snapshot,
  view,
  seatNames,
  seatBadges,
  faceOf,
  isPlayable,
  isOffered,
  marks,
  handTucked = false,
  targetingActive = false,
  seatSnapActive = false,
  hiddenHandHandle = null,
  targetableSeats,
  targetedSeats,
  onTargetSeat,
  clearBottom = 0,
  graphicsQuality = "high",
  cameraAngle = "classic",
  cameraCue = "idle",
  cameraTuning = null,
  fastMode = false,
  cosmeticsOverride = null,
  showAnchorDebug = false,
  showEdgeZones = false,
  foilAllCards = false,
  roomRequest,
  roomCatalogLoading = false,
  seatCountOverride,
  freeLook = false,
  lightingMode = "baked",
  onMetrics,
  onSceneHandle,
  onTableReady,
  onLoadProgress,
  onSelectSeat,
  onCard,
  onCardPlay,
  onCardInspect,
  onCancelTargeting,
  onPile,
}: {
  snapshot: PlayerSnapshot;
  view: TableView;
  seatNames: ReadonlyMap<string, string>;
  /** Optional 27-seal portrait badges shown on each seat plate in whole-table Overview. */
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  faceOf: (object: PlayerObject) => string | undefined;
  /** A card in hand the viewer may play now. */
  isPlayable?: (object: PlayerObject) => boolean;
  /** Rims for a declaration in progress, by card handle. */
  marks?: ReadonlyMap<string, CardMark> | undefined;
  /** While a spell waits for its target, the hand sinks to show the board. */
  handTucked?: boolean;
  /** While targeting a spell or declaring combat, moving the cursor toward opponents pans the camera. */
  targetingActive?: boolean;
  /** Keep discrete edge-to-edge seat snapping active across targeting, confirm, and unresolved stack spells. */
  seatSnapActive?: boolean;
  /** Hand card currently lifted into a cast draft; hidden from the 3D hand so it never snaps back. */
  hiddenHandHandle?: string | null | undefined;
  /** Seats currently legal to target directly on their 3D playmats during targeting or combat. */
  targetableSeats?: ReadonlySet<string> | undefined;
  /** Seats currently locked in as targets/defenders. */
  targetedSeats?: ReadonlySet<string> | undefined;
  /** Click handler when targeting a player directly via their on-board seat plate. */
  onTargetSeat?: ((seatId: string) => void) | undefined;
  /** Height along the lower edge that floating controls cover, in pixels. */
  clearBottom?: number;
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
  /** Spike Fast Mode: accelerates card travel, camera transitions, and VFX durations. */
  fastMode?: boolean;
  /** Optional incremental cosmetics override (hot-swapped via `setCosmetics` with zero WebGL teardown). */
  cosmeticsOverride?: LiveMatchCosmeticsUpdate | null;
  /** Non-prod DEV overlay visualizing projected 3D-to-2D card hitboxes and HUD safe zones. */
  showAnchorDebug?: boolean;
  /** Non-prod DEV overlay visualizing screen edge-resistance peek and detent snap borders. */
  showEdgeZones?: boolean;
  /** Non-prod DEV toggle highlighting live foil iridescence across cards. */
  foilAllCards?: boolean;
  /** Active 3D room bundle to mount beneath the tabletop (defaults to procedural felt). */
  roomRequest?: RoomMountRequest | undefined;
  /** True while the hosted 3D room catalog is still being resolved; holds the dark loading veil. */
  roomCatalogLoading?: boolean;
  /** Optional non-prod chair alignment override (2P / 4P / 6P). */
  seatCountOverride?: number | null | undefined;
  /** Non-prod developer Free-Look camera toggle. */
  freeLook?: boolean;
  /** Non-prod developer lighting mode toggle (Cycles baked vs raw unbaked). */
  lightingMode?: RenderLightingMode;
  /** Optional live perf telemetry subscriber. */
  onMetrics?: ((metrics: SceneMetrics) => void) | undefined;
  /** Callback receiving the live Three.js scene handle for VFX & harness screenshots. */
  onSceneHandle?: ((handle: LiveMatchSceneHandle | null) => void) | undefined;
  /** Fires once the initial 3D room, camera framing, and seat playmats are ready to reveal. */
  onTableReady?: (() => void) | undefined;
  /** Optional 0..1 room/scene loading progress callback for the match loading screen. */
  onLoadProgress?: ((fraction: number) => void) | undefined;
  /** Optional click handler when a player clicks a seat plate in whole-table Overview. */
  onSelectSeat?: ((seatId: string) => void) | undefined;
  onCard: (
    object: PlayerObject,
    zone: "hand" | "battlefield" | "command",
  ) => void;
  /** Optional direct play/cast callback triggered when dragging a hand card upward onto the table. */
  onCardPlay?: (
    object: PlayerObject,
    releasePos?: { x: number; y: number },
  ) => void | undefined;
  /** Optional close-up inspect callback triggered by right-clicking any card on hand or battlefield. */
  onCardInspect?: ((object: PlayerObject) => void) | undefined;
  /** Optional cancel callback triggered by right-clicking empty table space while targeting. */
  onCancelTargeting?: (() => void) | undefined;
  onPile: (pile: "library" | "graveyard", seatId: string) => void;
}): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sceneRef = useRef<LiveMatchSceneHandle | null>(null);
  const onMetricsRef = useRef(onMetrics);
  onMetricsRef.current = onMetrics;
  const onSceneHandleRef = useRef(onSceneHandle);
  onSceneHandleRef.current = onSceneHandle;
  const onTableReadyRef = useRef(onTableReady);
  onTableReadyRef.current = onTableReady;
  const onLoadProgressRef = useRef(onLoadProgress);
  onLoadProgressRef.current = onLoadProgress;

  const projectedRef = useRef<ReadonlyMap<string, ProjectedCardRect>>(
    new Map(),
  );
  const [projected, setProjected] = useState<
    ReadonlyMap<string, ProjectedCardRect>
  >(() => new Map());
  const [stage, setStage] = useState({ width: 0, height: 0 });
  const [mountedScene, setMountedScene] =
    useState<LiveMatchSceneHandle | null>(null);
  const [roomReady, setRoomReady] = useState(false);
  const [playmatsReady, setPlaymatsReady] = useState(false);
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const [draggedCard, setDraggedCard] = useState<LiveDraggedCard | null>(null);
  useEffect(() => {
    handDragRef.current = null;
    setDraggedCard(null);
  }, [hiddenHandHandle]);
  useEffect(() => {
    if (!draggedCard) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      handDragRef.current = null;
      setDraggedCard(null);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [draggedCard]);
  const lastStagePointerRef = useRef<{ x: number; y: number } | null>(null);
  const [targetPointer, setTargetPointer] = useState<{
    x: number;
    y: number;
  } | null>(null);
  const handDragRef = useRef<{
    key: string;
    object: PlayerObject;
    startX: number;
    startY: number;
    lastX: number;
    active: boolean;
    suppressNextClick: boolean;
  } | null>(null);
  const reduced = Boolean(useReducedMotion());
  const defaultSleeveUrl = useCardBackUrl();
  const defaultSleeveFinish = useSleeveFinish();
  const defaultSleeveSpec = useEquippedSleeveSpec();
  const defaultPlaymatId = useActivePlaymat();
  const defaultPlaymatEffect = useActivePlaymatEffect();
  const defaultDiceStyle = useActiveDiceId();
  const { cardEffect, sleeveEffect } = useActiveWearEffects();

  const sleeveUrl = cosmeticsOverride?.sleeveUrl ?? defaultSleeveUrl;
  const sleeveFinish = cosmeticsOverride?.sleeveFinish ?? defaultSleeveFinish;
  const sleeveSpec =
    cosmeticsOverride?.sleeveSpec !== undefined
      ? cosmeticsOverride.sleeveSpec
      : defaultSleeveSpec;
  const playmatId =
    cosmeticsOverride?.playmatId !== undefined
      ? cosmeticsOverride.playmatId
      : defaultPlaymatId;
  const playmatEffect =
    cosmeticsOverride?.playmatEffect ?? defaultPlaymatEffect;
  const deckBoxColors = cosmeticsOverride?.deckBoxColors;
  const diceStyle = cosmeticsOverride?.diceStyle ?? defaultDiceStyle ?? undefined;

  const initialCosmeticsRef = useRef({
    sleeveUrl,
    sleeveFinish,
    sleeveSpec,
    playmatId,
    playmatEffect,
    deckBoxColors,
    diceStyle,
  });
  initialCosmeticsRef.current = {
    sleeveUrl,
    sleeveFinish,
    sleeveSpec,
    playmatId,
    playmatEffect,
    deckBoxColors,
    diceStyle,
  };

  const handleProject = useCallback(
    (next: ReadonlyMap<string, ProjectedCardRect>) => {
      if (!rectsChanged(projectedRef.current, next)) return;
      projectedRef.current = next;
      setProjected(next);
    },
    [],
  );

  // Immediately sync all DOM-anchored overlays (combat lines, targeting arrows,
  // stack links, and damage pills) on the exact same frame the 3D camera moves.
  useLayoutEffect(() => {
    notifyAnchorsChanged();
  }, [projected]);

  useLayoutEffect(() => {
    const node = root.current;
    if (!node) return;
    const measure = () =>
      setStage({ width: node.clientWidth, height: node.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const controller = new AbortController();
    let handle: LiveMatchSceneHandle | null = null;
    let raf1 = 0;
    let raf2 = 0;
    // Give the full-screen loading screen and Spellwake morph loader 2 painted
    // frames to begin animating smoothly before WebGL initialization starts.
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        if (controller.signal.aborted) return;
        const initial = initialCosmeticsRef.current;
        const mounted = mountLiveMatchScene(canvas, {
          sleeveUrl: initial.sleeveUrl,
          sleeveFallbackUrl: MAGIC_CARD_BACK_URL,
          sleeveFinish: initial.sleeveFinish,
          sleeveSpec: initial.sleeveSpec,
          cardEffect,
          sleeveEffect,
          playmatId: initial.playmatId,
          playmatEffect: initial.playmatEffect,
          playmatAssetBaseUrl: import.meta.env.BASE_URL,
          deckBoxColors: initial.deckBoxColors,
          diceStyle: initial.diceStyle,
          sealGlbBaseUrl: sealGlbBaseUrl(),
          buildSealGems: (sealId) =>
            buildSealGemOverlays(sealId as PortraitSealId),
          onProject: handleProject,
          onPlaymatsReady: () => setPlaymatsReady(true),
          onLoadProgress: (fraction) => onLoadProgressRef.current?.(fraction),
          onMetrics: (metrics) => onMetricsRef.current?.(metrics),
          signal: controller.signal,
        });
        handle = mounted;
        sceneRef.current = mounted;
        setMountedScene(mounted);
        onSceneHandleRef.current?.(mounted);
      });
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      controller.abort();
      if (handle) {
        handle.dispose();
        if (sceneRef.current === handle) {
          sceneRef.current = null;
          setMountedScene(null);
          onSceneHandleRef.current?.(null);
        }
      }
    };
  }, [
    handleProject,
    cardEffect.tier,
    cardEffect.seed,
    sleeveEffect.tier,
    sleeveEffect.seed,
  ]);

  // Incremental cosmetics hot-swap (zero WebGL teardown when changing sleeves, playmats, deck box, or dice).
  useEffect(() => {
    mountedScene?.setCosmetics({
      sleeveUrl,
      sleeveFallbackUrl: MAGIC_CARD_BACK_URL,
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
    sleeveUrl,
    sleeveFinish,
    sleeveSpec?.id,
    playmatId,
    playmatEffect.id,
    playmatEffect.seed,
    deckBoxColors,
    diceStyle,
  ]);

  // Load or switch the active 3D room bundle once the room catalog has resolved.
  const effectiveRoomId = roomRequest?.roomId ?? PROCEDURAL_FELT_ROOM_ID;
  const effectiveManifestUrl = roomRequest?.manifestUrl;
  const effectiveDracoPath = roomRequest?.dracoPath;
  const effectiveTexturesBaseUrl = roomRequest?.texturesBaseUrl;
  useEffect(() => {
    const handle = mountedScene;
    if (!handle || roomCatalogLoading) return;
    let cancelled = false;
    void handle
      .setRoom({
        roomId: effectiveRoomId,
        manifestUrl: effectiveManifestUrl,
        dracoPath: effectiveDracoPath,
        texturesBaseUrl: effectiveTexturesBaseUrl,
      })
      .finally(() => {
        if (!cancelled) setRoomReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, [
    mountedScene,
    roomCatalogLoading,
    effectiveRoomId,
    effectiveManifestUrl,
    effectiveDracoPath,
    effectiveTexturesBaseUrl,
    cardEffect.tier,
    cardEffect.seed,
    sleeveEffect.tier,
    sleeveEffect.seed,
  ]);

  // Safety guard: once the room has settled, never let a missing playmat image hold the veil indefinitely.
  useEffect(() => {
    if (!roomReady || playmatsReady) return;
    const timer = window.setTimeout(() => setPlaymatsReady(true), 800);
    return () => window.clearTimeout(timer);
  }, [roomReady, playmatsReady]);

  // Hold the loading veil until initial visible card art textures have warmed
  // (capped at 1.8s so a slow CDN never blocks table reveal), plus two animation
  // frames so the lit tabletop and card art are painted before the fade-out begins.
  const [initialArtReady, setInitialArtReady] = useState(false);
  useEffect(() => {
    if (!roomReady || !playmatsReady || initialArtReady) return;
    let cancelled = false;
    const urls = new Set<string>();
    for (const obj of snapshot.visibleObjects) {
      if (urls.size >= 16) break;
      const url = faceOf(obj);
      if (url) urls.add(url);
    }
    const finish = (): void => {
      if (cancelled) return;
      window.requestAnimationFrame(() => {
        if (cancelled) return;
        window.requestAnimationFrame(() => {
          if (!cancelled) setInitialArtReady(true);
        });
      });
    };
    const cap = window.setTimeout(finish, 1800);
    if (urls.size === 0) {
      finish();
    } else {
      let remaining = urls.size;
      const onDone = (): void => {
        remaining -= 1;
        if (remaining <= 0) finish();
      };
      for (const url of urls) {
        const img = new Image();
        img.crossOrigin = "anonymous";
        img.onload = onDone;
        img.onerror = onDone;
        img.src = url;
      }
    }
    return () => {
      cancelled = true;
      window.clearTimeout(cap);
    };
  }, [roomReady, playmatsReady, initialArtReady, snapshot.visibleObjects, faceOf]);

  const tableReady = roomReady && playmatsReady && initialArtReady;
  useEffect(() => {
    if (tableReady) {
      onTableReadyRef.current?.();
    }
  }, [tableReady]);

  // Clear hover highlight cleanly whenever switching between overview and seat views
  // so no hand card stays stuck lifted mid-camera-transition.
  const viewSeatKey = view.kind === "seat" ? view.seatId : null;
  useEffect(() => {
    setHoveredKey(null);
  }, [view.kind, viewSeatKey]);

  const layout = useMemo(
    () =>
      stage.width > 0
        ? layoutTable(snapshot, view, stage, clearBottom)
        : {
            placements: [],
            playmats: [],
            labels: [],
            focusedSeatId: view.kind === "seat" ? view.seatId : null,
            tilted: view.kind === "seat",
          },
    [snapshot, view, stage, clearBottom],
  );

  const visiblePlacements = useMemo(
    () =>
      hiddenHandHandle
        ? layout.placements.filter(
            (placement) =>
              !(
                placement.zone === "hand" &&
                placement.object?.handle === hiddenHandHandle
              ),
          )
        : layout.placements,
    [layout.placements, hiddenHandHandle],
  );

  const sceneCards = useMemo((): LiveSceneCard[] => {
    return visiblePlacements.map((placement) => {
      const { object, kind, zone } = placement;
      const y =
        placement.y +
        (handTucked && zone === "hand"
          ? placement.width * CARD_RATIO * 0.3
          : 0);
      const printed =
        object?.identity.kind === "known"
          ? object.identity.characteristics
          : null;
      const faceUrl =
        object && kind !== "back" && kind !== "library"
          ? faceOf(object)
          : undefined;
      return {
        key: placement.key,
        kind,
        zone: zone === "command" ? "battlefield" : zone,
        x: placement.x,
        y,
        width: placement.width,
        rotateDeg: placement.rotate,
        order: placement.order,
        count: placement.count,
        faceUrl,
        fallback: printed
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
        rim: resolveRim(placement, marks, isOffered, isPlayable),
        foil:
          foilAllCards ||
          Boolean(
            object?.publicProperties?.supertypes?.includes("legendary"),
          ),
      };
    });
  }, [
    visiblePlacements,
    handTucked,
    faceOf,
    marks,
    isOffered,
    isPlayable,
    foilAllCards,
  ]);

  const seatCount = seatCountOverride ?? snapshot.players.length;

  useEffect(() => {
    if (view.kind !== "seat" || freeLook) {
      setTargetPointer(null);
      return;
    }
    const last = lastStagePointerRef.current;
    // Start centered on the current board so the camera only leans once you push toward an edge.
    setTargetPointer(
      last ?? { x: stage.width * 0.5, y: stage.height * 0.55 },
    );
    // Track pointer at window level so hovering over the top HUD bar, Turn Rail,
    // or cast card never breaks or resets edge-resistance / snap detection.
    const onWinMove = (event: PointerEvent) => {
      const bounds = root.current?.getBoundingClientRect();
      if (!bounds || bounds.width <= 0 || bounds.height <= 0) return;
      const x = Math.max(0, Math.min(bounds.width, event.clientX - bounds.left));
      const y = Math.max(0, Math.min(bounds.height, event.clientY - bounds.top));
      lastStagePointerRef.current = { x, y };
      setTargetPointer((prev) =>
        prev && Math.abs(prev.x - x) < 5 && Math.abs(prev.y - y) < 5
          ? prev
          : { x, y },
      );
    };
    const onDocLeave = () => {
      const bounds = root.current?.getBoundingClientRect();
      if (!bounds) return;
      setTargetPointer({ x: bounds.width * 0.5, y: bounds.height * 0.55 });
    };
    window.addEventListener("pointermove", onWinMove, { passive: true });
    document.documentElement.addEventListener("pointerleave", onDocLeave);
    return () => {
      window.removeEventListener("pointermove", onWinMove);
      document.documentElement.removeEventListener("pointerleave", onDocLeave);
    };
  }, [targetingActive, view.kind, freeLook, stage.width, stage.height]);

  const canSnapSeats = targetingActive || seatSnapActive;
  const targetingFocus = useMemo((): LiveTargetingFocus | null => {
    if (view.kind !== "seat" || freeLook || stage.width <= 0 || stage.height <= 0) {
      return null;
    }
    const pt = targetPointer ?? {
      x: stage.width * 0.5,
      y: stage.height * 0.55,
    };
    return {
      active: canSnapSeats,
      pointerX: pt.x,
      pointerY: pt.y,
    };
  }, [canSnapSeats, targetPointer, view.kind, freeLook, stage.width, stage.height]);

  const seatSeals = useMemo((): readonly LiveSceneSeatSeal[] => {
    return snapshot.players
      .filter((player) => !player.eliminated)
      .map((player) => {
        const badge = seatBadges?.get(player.seatId);
        return {
          seatId: player.seatId,
          sealId: badge?.sealId ?? DEFAULT_UNBADGED_SEAL_ID,
          portraitUrl: badge?.portrait?.artUrl ?? null,
          portraitCrop: badge?.portrait?.crop ?? null,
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

  useEffect(() => {
    if (!mountedScene || stage.width <= 0 || stage.height <= 0) return;
    mountedScene.update({
      stage,
      tilted: layout.tilted,
      cards: sceneCards,
      playmats: layout.playmats,
      seatSeals,
      focusedSeatId: layout.focusedSeatId,
      draggedCard,
      targetingFocus,
      cameraCue,
      cameraTuning,
      hoveredKey,
      reducedMotion: reduced,
      fastMode,
      seatCount,
      graphicsQuality,
      cameraAngle,
      freeLook,
      lightingMode,
    });
  }, [
    mountedScene,
    stage,
    layout.tilted,
    layout.playmats,
    seatSeals,
    layout.focusedSeatId,
    sceneCards,
    draggedCard,
    targetingFocus,
    cameraCue,
    cameraTuning,
    hoveredKey,
    reduced,
    fastMode,
    seatCount,
    graphicsQuality,
    cameraAngle,
    freeLook,
    lightingMode,
    cardEffect.tier,
    cardEffect.seed,
    sleeveEffect.tier,
    sleeveEffect.seed,
  ]);

  // Emit subtle 3D VFX when battlefield permanents appear or tap for mana.
  const prevBattlefieldRef = useRef<Map<string, boolean>>(new Map());
  useEffect(() => {
    const handle = sceneRef.current;
    const prev = prevBattlefieldRef.current;
    const next = new Map<string, boolean>();
    const bf = snapshot.zones.find((z) => z.zoneType === "battlefield");
    if (bf && bf.visibility !== "hidden") {
      const byHandle = new Map(
        snapshot.visibleObjects.map((obj) => [obj.handle, obj]),
      );
      for (const id of bf.objects) {
        const obj = byHandle.get(id);
        if (!obj) continue;
        next.set(id, obj.tapped);
        if (handle && prev.size > 0) {
          const prevTapped = prev.get(id);
          const pos = handle.getCardWorldPosition(`card:${id}`);
          if (pos) {
            if (prevTapped === undefined) {
              handle.triggerEffect({ kind: "card-play", at: pos });
            } else if (!prevTapped && obj.tapped) {
              handle.triggerEffect({ kind: "mana-tap", at: pos });
            }
          }
        }
      }
    }
    prevBattlefieldRef.current = next;
  }, [snapshot]);

  const viewerSeat = snapshot.viewerSeatId;

  const hitItem = (placement: Placement): ReactElement => {
    const { object, kind, zone } = placement;
    const rect = projected.get(placement.key);
    const fallbackH = placement.width * CARD_RATIO;
    const y =
      placement.y + (handTucked && zone === "hand" ? fallbackH * 0.3 : 0);
    const left = rect ? rect.left : placement.x - placement.width / 2;
    const top = rect ? rect.top : y - fallbackH / 2;
    const width = rect ? rect.width : placement.width;
    const height = rect ? rect.height : fallbackH;

    const name = cardName(object);
    const owner = seatNames.get(placement.seatId) ?? "";
    const mine = placement.seatId === viewerSeat;
    const ownerPossessive = mine ? "Your" : owner ? `${owner}’s` : "";
    const ownerPossessiveLower = mine ? "your" : owner ? `${owner}’s` : "";
    const label =
      kind === "library"
        ? `${ownerPossessive ? `${ownerPossessive} ` : ""}library, ${placement.count} cards`
        : kind === "graveyard"
          ? `${ownerPossessive ? `${ownerPossessive} ` : ""}graveyard, ${placement.count} cards, top card ${name}`
          : zone === "hand"
            ? object
              ? `${name}, in ${ownerPossessiveLower ? `${ownerPossessiveLower} ` : ""}hand`
              : `${ownerPossessive ? `${ownerPossessive} ` : ""}hand card`
            : zone === "command"
              ? `${ownerPossessive ? `${ownerPossessive} ` : ""}commander ${name}, in command zone`
              : `${!mine && owner ? `${owner}’s ` : ""}${name}${object?.tapped ? ", tapped" : ""}`;
    const stats = object && kind === "card" ? changedStats(object) : null;
    const counters =
      object && kind === "card"
        ? object.counters.map((entry) => `${entry.count} ${entry.name}`)
        : [];
    const commandBadge =
      zone === "command"
        ? object?.commander && object.commander.commandZoneCasts !== "0"
          ? `Command · ${object.commander.commandZoneCasts}`
          : "Command"
        : null;
    const inert = kind === "back" && !object;
    const tooSmall = placement.width < 44;
    const badgeText = [commandBadge, stats, ...counters]
      .filter(Boolean)
      .join(" · ");

    return (
      <div
        key={placement.key}
        className={s.hitAnchor}
        data-anchor={object ? `card:${object.handle}` : undefined}
        style={{
          left,
          top,
          width,
          height,
          zIndex:
            hoveredKey === placement.key
              ? 500 + placement.order
              : placement.zone === "hand"
                ? 200 + placement.order
                : placement.order,
        }}
      >
        {tooSmall ? (
          <span
            className={s.hitButton}
            role="img"
            aria-label={label}
            data-mark={object ? marks?.get(object.handle) : undefined}
          >
            {badgeText && (
              <span className={s.badge} aria-hidden="true">
                {badgeText}
              </span>
            )}
          </span>
        ) : (
          <button
            type="button"
            className={s.hitButton}
            data-zone={zone === "pile" ? "battlefield" : zone}
            data-playable={
              object &&
              (zone === "hand" || zone === "command") &&
              isPlayable?.(object)
                ? "true"
                : undefined
            }
            data-offered={object && isOffered?.(object) ? "true" : undefined}
            data-mark={object ? marks?.get(object.handle) : undefined}
            aria-label={label}
            disabled={inert}
            onPointerEnter={(event) => {
              if (event.pointerType === "mouse") setHoveredKey(placement.key);
            }}
            onPointerLeave={() => {
              setHoveredKey((current) =>
                current === placement.key ? null : current,
              );
            }}
            onPointerDown={(event) => {
              if (
                zone !== "hand" ||
                !object ||
                !onCardPlay ||
                placement.seatId !== viewerSeat
              )
                return;
              if (event.button !== 0 && event.pointerType === "mouse") return;
              try {
                event.currentTarget.setPointerCapture(event.pointerId);
              } catch {
                // Synthetic pointer events in tests may not have an active pointerId.
              }
              handDragRef.current = {
                key: placement.key,
                object,
                startX: event.clientX,
                startY: event.clientY,
                lastX: event.clientX,
                active: false,
                suppressNextClick: false,
              };
            }}
            onPointerMove={(event) => {
              const drag = handDragRef.current;
              if (!drag || drag.key !== placement.key) return;
              const dist = Math.hypot(
                event.clientX - drag.startX,
                event.clientY - drag.startY,
              );
              if (!drag.active && dist >= 7) {
                drag.active = true;
                drag.suppressNextClick = true;
              }
              if (!drag.active) return;
              const bounds = root.current?.getBoundingClientRect();
              const x = bounds ? event.clientX - bounds.left : event.clientX;
              const y = bounds ? event.clientY - bounds.top : event.clientY;
              const velocityX = event.clientX - drag.lastX;
              drag.lastX = event.clientX;
              const overPlayZone = y < stage.height * 0.72;
              setDraggedCard({
                key: placement.key,
                x,
                y,
                velocityX,
                overPlayZone,
              });
            }}
            onPointerUp={(event) => {
              const drag = handDragRef.current;
              if (!drag || drag.key !== placement.key) return;
              try {
                event.currentTarget.releasePointerCapture(event.pointerId);
              } catch {
                // Ignore if pointer capture was not active.
              }
              if (drag.active) {
                const bounds = root.current?.getBoundingClientRect();
                const x = bounds ? event.clientX - bounds.left : event.clientX;
                const y = bounds ? event.clientY - bounds.top : event.clientY;
                const shouldPlay = y < stage.height * 0.72;
                handDragRef.current = null;
                setDraggedCard(null);
                if (shouldPlay && onCardPlay) {
                  onCardPlay(drag.object, { x, y });
                }
                return;
              }
              handDragRef.current = null;
            }}
            onPointerCancel={() => {
              handDragRef.current = null;
              setDraggedCard(null);
            }}
            onFocus={() => setHoveredKey(placement.key)}
            onBlur={() => {
              setHoveredKey((current) =>
                current === placement.key ? null : current,
              );
            }}
            onContextMenu={(event) => {
              if (targetingActive && onCancelTargeting) {
                event.preventDefault();
                event.stopPropagation();
                onCancelTargeting();
                return;
              }
              if (!object) return;
              event.preventDefault();
              event.stopPropagation();
              onCardInspect?.(object);
            }}
            onClick={() => {
              if (
                handDragRef.current?.key === placement.key &&
                handDragRef.current.suppressNextClick
              ) {
                handDragRef.current = null;
                return;
              }
              handDragRef.current = null;
              if (kind === "library" || kind === "graveyard")
                onPile(kind, placement.seatId);
              else if (object)
                onCard(
                  object,
                  zone === "hand"
                    ? "hand"
                    : zone === "command"
                      ? "command"
                      : "battlefield",
                );
            }}
          >
            {badgeText && (
              <span className={s.badge} aria-hidden="true">
                {badgeText}
              </span>
            )}
          </button>
        )}
      </div>
    );
  };

  return (
    <div
      ref={root}
      className={s.stage}
      data-match-table={view.kind}
      data-renderer="three-webgl2"
      data-graphics-quality={graphicsQuality}
      data-room-id={effectiveRoomId}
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
          : view.seatId === viewerSeat
            ? "Your board"
            : seatNames.get(view.seatId)
              ? `${seatNames.get(view.seatId)}’s board`
              : "Board"
      }
    >
      <canvas ref={canvasRef} className={s.canvas} aria-hidden="true" />
      {!onTableReady && (
        <div
          className={s.loadingVeil}
          data-ready={tableReady ? "true" : "false"}
          aria-hidden={tableReady}
        >
          {!tableReady && (
            <span className={s.loadingVeilLabel}>Preparing table…</span>
          )}
        </div>
      )}
      {!freeLook && (
        <div className={s.hitLayer}>
          {visiblePlacements.map(hitItem)}
          {/* Persistent 3D seat anchors so seat arrows always track each player's actual
              board seat (both on-screen and off-screen) instead of jumping to the top HUD bar. */}
          {snapshot.players.map((player) => {
            const proj = projected.get(`seat-board:${player.seatId}`);
            if (!proj) return null;
            return (
              <span
                key={`seat-anchor:${player.seatId}`}
                data-anchor={`seat-board:${player.seatId}`}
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
          {layout.labels.map((label) => {
            const proj = projected.get(`seat-label:${label.seatId}`);
            const player = snapshot.players.find(
              (p) => p.seatId === label.seatId,
            );
            const name = seatNames.get(label.seatId) ?? "";
            const canTarget = Boolean(
              targetingActive &&
                onTargetSeat &&
                targetableSeats?.has(label.seatId),
            );
            const isTargeted = Boolean(targetedSeats?.has(label.seatId));
            const pos = {
              left: proj ? proj.centerX : label.x,
              top: proj ? proj.centerY : label.y,
            };
            return (
              <BoardSeatCrest
                key={label.seatId}
                name={name}
                player={player}
                diameter={proj ? proj.width : 54}
                size="compact"
                style={pos}
                canTarget={canTarget}
                isTargeted={isTargeted}
                ariaLabel={
                  canTarget
                    ? `${isTargeted ? "Remove target" : "Target"} ${label.seatId === snapshot.viewerSeatId ? "yourself" : name}`
                    : onSelectSeat
                      ? label.seatId === snapshot.viewerSeatId
                        ? "View your board"
                        : `View ${name}’s board`
                      : undefined
                }
                onClick={
                  canTarget
                    ? () => onTargetSeat?.(label.seatId)
                    : onSelectSeat
                      ? () => onSelectSeat(label.seatId)
                      : undefined
                }
              />
            );
          })}
          {view.kind === "seat" &&
            snapshot.players.map((player) => {
              if (player.eliminated) return null;
              const isViewer = player.seatId === snapshot.viewerSeatId;
              const proj = projected.get(`seat-board:${player.seatId}`);
              if (
                !proj ||
                proj.centerX < 28 ||
                proj.centerX > stage.width - 28 ||
                proj.centerY < 48 ||
                proj.centerY > stage.height - 32
              ) {
                return null;
              }
              const name = seatNames.get(player.seatId) ?? "";
              const canTarget = Boolean(
                targetingActive &&
                  onTargetSeat &&
                  targetableSeats?.has(player.seatId),
              );
              const isTargeted = Boolean(targetedSeats?.has(player.seatId));
              const canFocus = Boolean(
                !isViewer && onSelectSeat && view.seatId !== player.seatId,
              );
              return (
                <BoardSeatCrest
                  key={`seat-plate:${player.seatId}`}
                  name={name}
                  player={player}
                  diameter={proj.width}
                  size="regular"
                  hideName={isViewer}
                  style={{ left: proj.centerX, top: proj.centerY }}
                  canTarget={canTarget}
                  isTargeted={isTargeted}
                  ariaLabel={
                    canTarget
                      ? `${isTargeted ? "Remove target" : "Target"} ${isViewer ? "yourself" : name}`
                      : canFocus
                        ? `View ${name}’s board`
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
      )}
      {showEdgeZones && !freeLook && stage.width > 0 && stage.height > 0 && (() => {
        const leftX = stage.width * 0.09;
        const rightX = stage.width * 0.91;
        const topY = stage.height * 0.22;
        const topFullY = stage.height * 0.06;
        const bottomY = stage.height * 0.84;
        const pt = targetPointer;
        const inLeft = pt ? pt.x < leftX : false;
        const inRight = pt ? pt.x > rightX : false;
        const inTop = pt ? pt.y < topY : false;
        const inBottom = pt ? pt.y > bottomY : false;
        const inEdge = inLeft || inRight || inTop || inBottom;
        const labelChip: CSSProperties = {
          position: "absolute",
          fontSize: 11,
          fontFamily: '"IBM Plex Mono", ui-monospace, monospace',
          padding: "2px 7px",
          borderRadius: 4,
          background: "rgba(9, 12, 18, 0.86)",
          border: "1px solid rgba(94, 199, 196, 0.55)",
          color: "#9cd8d4",
          whiteSpace: "nowrap",
        };
        return (
          <div
            aria-hidden="true"
            style={{
              position: "absolute",
              inset: 0,
              pointerEvents: "none",
              zIndex: 46,
            }}
          >
            {/* Top edge resistance & snap band (0..22%, 100% by 6%) */}
            <div
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                top: 0,
                height: topY,
                background: inTop
                  ? "rgba(94, 199, 196, 0.2)"
                  : "rgba(94, 199, 196, 0.09)",
                borderBottom: "1.5px dashed rgba(94, 199, 196, 0.85)",
              }}
            >
              <div
                style={{
                  position: "absolute",
                  left: 0,
                  right: 0,
                  top: topFullY,
                  borderTop: "1px dotted rgba(231, 207, 159, 0.72)",
                }}
              />
              <span style={{ ...labelChip, left: "50%", bottom: 6, transform: "translateX(-50%)" }}>
                TOP EDGE ZONE (y ≤ 22% · full pull at 6%)
              </span>
            </div>
            {/* Bottom edge band (84..100%) */}
            <div
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                top: bottomY,
                bottom: 0,
                background: inBottom
                  ? "rgba(94, 199, 196, 0.2)"
                  : "rgba(94, 199, 196, 0.08)",
                borderTop: "1.5px dashed rgba(94, 199, 196, 0.85)",
              }}
            >
              <span style={{ ...labelChip, left: "50%", top: 6, transform: "translateX(-50%)" }}>
                BOTTOM EDGE ZONE (y ≥ 84%)
              </span>
            </div>
            {/* Left edge band (0..9%) */}
            <div
              style={{
                position: "absolute",
                left: 0,
                top: topY,
                width: leftX,
                height: bottomY - topY,
                background: inLeft
                  ? "rgba(94, 199, 196, 0.2)"
                  : "rgba(94, 199, 196, 0.08)",
                borderRight: "1.5px dashed rgba(94, 199, 196, 0.85)",
              }}
            >
              <span style={{ ...labelChip, left: 6, top: "50%", transform: "translateY(-50%)" }}>
                L ≤ 9%
              </span>
            </div>
            {/* Right edge band (91..100%) */}
            <div
              style={{
                position: "absolute",
                left: rightX,
                top: topY,
                right: 0,
                height: bottomY - topY,
                background: inRight
                  ? "rgba(94, 199, 196, 0.2)"
                  : "rgba(94, 199, 196, 0.08)",
                borderLeft: "1.5px dashed rgba(94, 199, 196, 0.85)",
              }}
            >
              <span style={{ ...labelChip, right: 6, top: "50%", transform: "translateY(-50%)" }}>
                R ≥ 91%
              </span>
            </div>
            {/* Live status chip */}
            <span
              style={{
                ...labelChip,
                left: "50%",
                top: topY + 10,
                transform: "translateX(-50%)",
                borderColor: inEdge ? "#e7cf9f" : "rgba(94, 199, 196, 0.55)",
                color: inEdge ? "#f4ead2" : "#9cd8d4",
              }}
            >
              {inEdge
                ? canSnapSeats
                  ? "EDGE RESISTANCE → HOLD TO SNAP SEAT"
                  : "EDGE RESISTANCE PEEK (IDLE)"
                : "CALM BOARD DEADZONE (9%–91% X · 22%–84% Y)"}
            </span>
          </div>
        );
      })()}
      {showAnchorDebug && !freeLook && (
        <div
          aria-hidden="true"
          style={{
            position: "absolute",
            inset: 0,
            pointerEvents: "none",
            zIndex: 45,
          }}
        >
          {/* Lower dock safe-zone clearance line */}
          {clearBottom > 0 && (
            <div
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                bottom: clearBottom,
                height: 1,
                borderTop: "1px dashed rgba(242, 206, 118, 0.72)",
              }}
            >
              <span
                style={{
                  position: "absolute",
                  left: 12,
                  bottom: 4,
                  fontSize: 10,
                  fontFamily: '"IBM Plex Mono", ui-monospace, monospace',
                  color: "#f2ce76",
                  background: "rgba(9, 12, 18, 0.78)",
                  padding: "1px 5px",
                  borderRadius: 4,
                }}
              >
                UI Safe Dock Clearance ({Math.round(clearBottom)}px)
              </span>
            </div>
          )}
          {Array.from(projected.entries()).map(([key, rect]) => (
            <div
              key={`dbg:${key}`}
              style={{
                position: "absolute",
                left: rect.left,
                top: rect.top,
                width: rect.width,
                height: rect.height,
                border: "1px solid rgba(127, 233, 224, 0.62)",
                background: "rgba(127, 233, 224, 0.06)",
                boxSizing: "border-box",
              }}
            />
          ))}
        </div>
      )}
    </div>
  );
}
