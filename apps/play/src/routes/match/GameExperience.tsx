import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import {
  clampPhysicalStackScroll,
  maxPhysicalStackScroll,
  type LiveMatchSceneHandle,
  type LivePhysicalCastingCard,
  type LivePhysicalPileCard,
  type LivePhysicalPileKind,
  type LivePhysicalPileState,
  type LivePhysicalStackItem,
  type LivePhysicalStackState,
  type LiveSceneCard,
} from "@spellwake/game-scene";
import {
  resolveFramePalette,
  type CardFrameAccent,
} from "@spellwake/card-renderer";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import {
  browsePile,
  groupPile,
  type BrowsedPile,
} from "../../match/browsed-pile";
import type { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import type { ReadyMatch } from "../../match/match-sources";
import type { ReconciledMovementFrame } from "../../match/movement-reconciler";
import type { TableView } from "../../match/table-model";
import { resolveObjectZoneType } from "../../match/action-wiring";
import { visiblePrint } from "../../match/match-prints";
import {
  STACK_CARD,
  STACK_PEEK,
  publicStackEffect,
  stackDetails,
  stackFaceHandle,
  stackIdentity,
  type CastOrigin,
} from "../../match/stack-layout";
import type { CastTarget } from "../../match/cast-draft";
import { toArtCropUrl } from "../../data/scryfall-images";
import {
  PhysicalCastingChrome,
  type CastSourceView,
} from "./casting";
import {
  useStackAbilityFaces,
  type StackAbilitySpecEntry,
} from "./stack-ability-faces";
import {
  useReconstructedCardFaces,
  type ReconstructedBattlefieldState,
} from "../../match/reconstructed-card";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { FoldedStackBrowser } from "./FoldedStackBrowser";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import {
  PhysicalInspectChrome,
  buildPhysicalInspectionState,
  computePhysicalInspectLayout,
} from "./PhysicalInspectChrome";
import { PhysicalPileChrome } from "./PhysicalPileChrome";
import { cardDetails } from "./CardCounters";
import { inspectionFacts } from "../../match/battlefield-stats";
import { resolveDeckSleeve, resolveSleeve3DSpec } from "../../cosmetics/sleeve-catalog";
import { usePaintedSleeveDataUrl } from "../../cosmetics/use-painted-sleeve";
import { MAGIC_CARD_BACK_URL, resolveSleeveFinish } from "../../cosmetics/card-backs";
import { wearTierOf } from "../../cosmetics/wear-effects";
import { faceDownScryfallUrl } from "../../match/face-down-art";
import { MatchSeatBar, type MatchSeatBarProps } from "./MatchSeatBar";
import { MatchStack, useStackColumn, useStackReading } from "./stack";
import { confirmedLines } from "../../match/combat-lines";
import { CombatLines } from "./combat";
import { MatchTable } from "./MatchTable";
import { useKingdomFace } from "./kingdoms-card";
import type { TableRoom } from "./RequiredRoom";

/** Camera focus and card inspection belong to the table, independent of who owns priority. */
const cameraStorageKey = (gameId: string) => `sw-match-camera:${gameId}`;

function readSavedTableView(
  snapshot: PlayerSnapshot,
): TableView {
  const fallback: TableView = { kind: "seat", seatId: snapshot.viewerSeatId };
  if (typeof window === "undefined") return fallback;
  try {
    const raw = window.sessionStorage.getItem(cameraStorageKey(snapshot.basis.gameId));
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as unknown;
    if (
      parsed &&
      typeof parsed === "object" &&
      (parsed as { kind?: unknown }).kind === "overview"
    ) {
      return { kind: "overview" };
    }
    if (
      parsed &&
      typeof parsed === "object" &&
      (parsed as { kind?: unknown }).kind === "seat" &&
      typeof (parsed as { seatId?: unknown }).seatId === "string" &&
      snapshot.players.some((p) => p.seatId === (parsed as { seatId: string }).seatId)
    ) {
      return { kind: "seat", seatId: (parsed as { seatId: string }).seatId };
    }
  } catch {
    // Ignore storage read errors in restricted contexts.
  }
  return fallback;
}

export function useGameView(
  snapshot: PlayerSnapshot,
  { spectating, beforePile }: { spectating: boolean; beforePile?: () => void },
) {
  const kingdomFace = useKingdomFace(snapshot, spectating);
  const [entryView] = useState<TableView>(() => readSavedTableView(snapshot));
  const [view, setView] = useState<TableView>(entryView);
  useEffect(() => {
    if (typeof window === "undefined") return;
    try {
      window.sessionStorage.setItem(
        cameraStorageKey(snapshot.basis.gameId),
        JSON.stringify(view),
      );
    } catch {
      // Ignore storage quota/access errors.
    }
  }, [snapshot.basis.gameId, view]);
  const [previewView, setPreviewView] = useState<TableView | null>(null);
  const [landing, setLanding] = useState<string | null>(null);
  const tableView: TableView =
    previewView ??
    (view.kind === "overview" ||
    snapshot.players.some((p) => p.seatId === view.seatId)
      ? view
      : { kind: "seat", seatId: snapshot.viewerSeatId });
  const [inspection, setInspection] = useState<(
    | { handle: string; role?: never; stack?: never }
    | { role: true; handle?: never; stack?: never }
    | { stack: string; handle?: never; role?: never }
  ) & {
    rect?: DOMRect | undefined;
    source?: "table" | "pile" | undefined;
  } | null>(null);
  const [pile, setPile] = useState<BrowsedPile | null>(null);
  // A group belongs to a single frame. Zone browsers follow later revisions.
  useEffect(() => {
    setPile((current) => (current && "cards" in current ? null : current));
  }, [snapshot.throughEventSequence]);
  const handleCardInspect = (
    obj: PlayerObject,
    rect?: DOMRect,
    source: "table" | "pile" = "table",
  ) => setInspection({ handle: obj.handle, rect, source });
  const openPile = (next: BrowsedPile) => {
    beforePile?.();
    setPile(next);
  };
  const openZoneCards = (title: string, objects: readonly PlayerObject[]) =>
    openPile(groupPile(title, objects));
  return {
    kingdomFace,
    entryView,
    view,
    setView,
    tableView,
    previewView,
    setPreviewView,
    landing,
    setLanding,
    inspection,
    setInspection,
    handleCardInspect,
    pile,
    setPile,
    openPile,
    openZoneCards,
  };
}

type TableProps = ComponentProps<typeof MatchTable>;
type InspectProps = ComponentProps<typeof CardInspectOverlay>;
type FrameProps = ComponentProps<typeof ImmersiveFrame>;

/** Only the playing route supplies game commands. Observation never fabricates a player source. */
type PlayBindings = {
  previewDisabled: boolean;
  onPileTarget?: ((object: PlayerObject, rect?: DOMRect) => boolean) | undefined;
  combat: Pick<ComponentProps<typeof CombatLines>, "lines">;
  stack: Pick<
    ComponentProps<typeof MatchStack>,
    | "pending"
    | "targets"
    | "activationPayment"
    | "previewTargets"
    | "locked"
    | "suspended"
    | "casting"
  >;
  casting?: {
    view: CastSourceView | null;
    activating: boolean;
    showCursorArrow: boolean;
    lockedTargets: readonly CastTarget[];
    castOrigin: CastOrigin | null;
    originPileKey?: string | null | undefined;
  } | undefined;
  table: Pick<
    TableProps,
    | "prepared"
    | "openingFrame"
    | "marks"
    | "castOffers"
    | "attackers"
    | "eligibleAttackers"
    | "canActivate"
    | "isPlayable"
    | "presentingHand"
    | "handTucked"
    | "targetingActive"
    | "individualCards"
    | "hiddenHandHandle"
    | "pendingLand"
    | "targetableSeats"
    | "targetedSeats"
    | "onTargetSeat"
    | "cameraCue"
    | "freeLook"
    | "onMetrics"
    | "onSceneHandle"
    | "onCard"
    | "onActivatePermanent"
    | "onCardPlay"
    | "onRollPlanarDie"
    | "onHoldingChange"
    | "onCancelTargeting"
    | "stagedMana"
    | "feedbackActive"
    | "audible"
    | "outcome"
  >;
  inspect: Omit<
    InspectProps,
    "object" | "onBattlefield" | "fromPile" | "artUrl" | "sourceRect" | "prints" | "onClose"
  >;
  seatMarks: MatchSeatBarProps["seatMarks"];
  gameEnded: boolean;
  onSeat: (id: string) => boolean | undefined;
  playerExtras: ReactNode;
  tableNames: TableProps["seatNames"];
  tableSnapshot: PlayerSnapshot;
};

type Props = Pick<
  FrameProps,
  "children" | "leading" | "side" | "tray" | "trayHeight"
> & {
  source: Pick<
    ReadyMatch,
    "seatNames" | "seatBadges" | "seatPets" | "seatAppearances" | "prints"
  >;
  snapshot: PlayerSnapshot;
  room: TableRoom;
  faceOf: TableProps["faceOf"];
  view: ReturnType<typeof useGameView>;
  camera: ReturnType<typeof useTableCameraHotkeys>;
  cameraDisabled: boolean;
  hidePlayers?: boolean;
  ready: boolean;
  setReady: (ready: boolean) => void;
  onLeave: () => void;
  title: string | undefined;
  subtitle: string;
  spectating?: boolean;
  handBottomInset?: number;
  handRightInset?: number;
  clearBottom?: number;
  inspected: PlayerObject | null;
  pileView: ReturnType<typeof browsePile> | null;
  /** Optional pre-computed battlefield reconstruction state shared from MatchPage so secondary sheets/prompts use the same rendered faces without duplicate work. */
  reconstructed?: ReconstructedBattlefieldState;
  /** Authoritative reconciled visual-identity & movement frame for the current snapshot. */
  movementFrame?: ReconciledMovementFrame | undefined;
  play?: PlayBindings;
};

function stackAbilityAccent(
  characteristics:
    | {
        name: string;
        typeLine: string;
        rulesText: string;
        manaCost: string | null;
      }
    | undefined,
): CardFrameAccent {
  if (!characteristics) return "gold";
  const key = resolveFramePalette(
    {
      name: characteristics.name,
      typeLine: characteristics.typeLine,
      oracleText: characteristics.rulesText,
      manaCost: characteristics.manaCost,
    },
    "auto",
  ).key;
  if (
    key === "W" ||
    key === "U" ||
    key === "B" ||
    key === "R" ||
    key === "G" ||
    key === "gold" ||
    key === "artifact" ||
    key === "colorless" ||
    key === "land"
  ) {
    return key;
  }
  return "gold";
}

const STACK_COLOR_MAP: Record<string, "W" | "U" | "B" | "R" | "G"> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
};

export function GameExperience({
  source,
  snapshot,
  room,
  faceOf,
  view,
  camera,
  cameraDisabled,
  hidePlayers,
  ready,
  setReady,
  onLeave,
  title,
  subtitle,
  spectating,
  handBottomInset = 0,
  handRightInset = 0,
  clearBottom = 0,
  inspected,
  pileView,
  reconstructed: providedReconstructed,
  movementFrame,
  play,
  leading,
  side,
  tray,
  trayHeight,
  children,
}: Props) {
  const { preferences, request } = room;
  const { prints, seatNames, seatBadges, seatPets, seatAppearances } = source;
  const {
    inspection,
    pile,
    handleCardInspect,
    openPile,
    tableView,
    previewView,
  } = view;
  const tableSceneRef = useRef<LiveMatchSceneHandle | null>(null);
  const playOnSceneHandle = play?.table.onSceneHandle;
  const handleSceneHandle = useCallback(
    (handle: LiveMatchSceneHandle | null) => {
      tableSceneRef.current = handle;
      playOnSceneHandle?.(handle);
    },
    [playOnSceneHandle],
  );
  const [viewport, setViewport] = useState(() => ({
    width: typeof window !== "undefined" ? window.innerWidth : 1280,
    height: typeof window !== "undefined" ? window.innerHeight : 720,
  }));
  useEffect(() => {
    if (typeof window === "undefined") return;
    const onResize = () =>
      setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const [inspectFlipped, setInspectFlipped] = useState(false);
  const [pileScroll, setPileScroll] = useState(0);
  const [pileHoverIndex, setPileHoverIndex] = useState<number | null>(null);
  const stackHoverHandleRef = useRef<string | null>(null);
  const [stackScrollOffset, setStackScrollOffset] = useState(0);
  const [stackExpanded, setStackExpanded] = useState(false);
  const stackColumnHostRef = useRef<HTMLDivElement>(null);
  const inspectedStackVisualIdRef = useRef<string | null>(null);
  const [progress, setProgress] = useState(0.14);
  useEffect(() => setProgress(0.14), [request.manifestUrl]);
  const onProgress = useCallback((fraction: number) => {
    setProgress((current) =>
      Math.max(current, 0.16 + Math.min(1, Math.max(0, fraction)) * 0.78),
    );
  }, []);
  const reading = useStackReading(snapshot);
  const nonAwaitingStackEntries = useMemo(
    () => snapshot.stack.filter((entry) => !entry.awaitingPayment),
    [snapshot.stack],
  );
  const prevStackTopHandleRef = useRef<string | null>(null);
  useEffect(() => {
    const maxScroll = maxPhysicalStackScroll(
      nonAwaitingStackEntries.length,
      STACK_PEEK.most,
    );
    const nextTop = nonAwaitingStackEntries.at(-1)?.handle ?? null;
    if (nextTop !== prevStackTopHandleRef.current) {
      prevStackTopHandleRef.current = nextTop;
      setStackScrollOffset(maxScroll);
    } else {
      setStackScrollOffset((curr) =>
        clampPhysicalStackScroll(curr, nonAwaitingStackEntries.length, STACK_PEEK.most),
      );
    }
  }, [nonAwaitingStackEntries]);

  const stackEntry = useMemo(() => {
    if (!inspection?.stack) return undefined;
    const direct = snapshot.stack.find((entry) => entry.handle === inspection.stack);
    if (direct) return direct;
    // Preserve stack inspection across opaque stack handle rotations via Phase 1 VisualCardId.
    const trackedVisual = inspectedStackVisualIdRef.current;
    if (trackedVisual && movementFrame) {
      for (const entry of snapshot.stack) {
        if (movementFrame.stackVisualIds.get(entry.handle) === trackedVisual) {
          return entry;
        }
      }
    }
    return undefined;
  }, [inspection?.stack, snapshot.stack, movementFrame]);

  useEffect(() => {
    if (inspection?.stack) {
      if (stackEntry) {
        inspectedStackVisualIdRef.current =
          movementFrame?.stackVisualIds.get(stackEntry.handle) ?? null;
        if (stackEntry.handle !== inspection.stack) {
          view.setInspection({ ...inspection, stack: stackEntry.handle });
        }
      } else {
        inspectedStackVisualIdRef.current = null;
        view.setInspection(null);
      }
    } else {
      inspectedStackVisualIdRef.current = null;
    }
  }, [inspection, stackEntry, movementFrame, view.setInspection]);
  const stackFace = stackEntry && stackFaceHandle(snapshot.stack, stackEntry);
  const inspectObject = stackEntry
    ? snapshot.visibleObjects.find((object) => object.handle === stackFace) ?? null
    : inspected;
  const concealed = inspectObject?.identity.kind === "concealed" ? inspectObject : null;
  const faceDownBack = Boolean(concealed || inspectObject?.faceDown);
  const appearance = inspectObject && seatAppearances?.get(inspectObject.ownerSeatId);
  const reminder = faceDownScryfallUrl(inspectObject?.faceDown);
  const reverse = usePaintedSleeveDataUrl(appearance ? resolveDeckSleeve(appearance) : null,
    faceDownBack && !reminder, 512);
  const publicFaceDownUrl = faceDownBack ? (reminder ?? reverse ?? MAGIC_CARD_BACK_URL) : undefined;
  const stackCard = useMemo(() => {
    if (!stackEntry) return undefined;
    const objects = new Map(snapshot.visibleObjects.map((object) => [object.handle, object]));
    const name = (handle: string) => {
      const object = objects.get(handle);
      return object?.identity.kind === "known" ? object.identity.characteristics.name : undefined;
    };
    const lines = stackDetails(stackEntry, name, (target) => {
      if (target.kind === "seat") return seatNames.get(target.seatId);
      if (target.kind === "object") return name(target.handle) ?? "Card";
      return stackIdentity(snapshot.stack, target.handle, objects);
    }, stackFace ? objects.get(stackFace) : undefined);
    return {
      entry: stackEntry,
      controller: seatNames.get(stackEntry.controllerSeatId),
      lines,
    };
  }, [snapshot, stackEntry, stackFace, seatNames]);
  const tableSnapshot = play?.tableSnapshot ?? snapshot;
  const combatLines = useMemo(() => play?.combat.lines ??
    (snapshot.combat ? confirmedLines(snapshot.combat) : []),
    [play?.combat.lines, snapshot.combat]);
  const battlefieldObjects = useMemo(
    () =>
      providedReconstructed
        ? []
        : tableSnapshot.visibleObjects.filter(
            (obj) => resolveObjectZoneType(tableSnapshot, obj) === "battlefield",
          ),
    [providedReconstructed, tableSnapshot],
  );
  const ownedReconstructed = useReconstructedCardFaces(battlefieldObjects, prints);
  const reconstructed = providedReconstructed ?? ownedReconstructed;
  const effectiveFaceOf = useCallback(
    (obj: PlayerObject): string | undefined =>
      reconstructed.faceUrls.get(obj.handle) ?? faceOf(obj),
    [reconstructed.faceUrls, faceOf],
  );
  const inset = Math.max(clearBottom, handBottomInset);
  const follow = [
    tableView.kind === "seat" ? tableView.seatId : "table",
    snapshot.throughEventSequence,
    inset,
  ].join(":");
  const visit = (seatId: string) => camera.visit({ kind: "seat", seatId });

  const physicalPileKind: LivePhysicalPileKind | null =
    pile &&
    "zone" in pile &&
    (pile.zone === "graveyard" || pile.zone === "exile" || pile.zone === "library")
      ? pile.zone
      : null;
  const physicalPileSeatId =
    physicalPileKind && pile && "zone" in pile ? pile.seatId : null;
  const physicalPileKey =
    physicalPileKind && physicalPileSeatId
      ? `${physicalPileSeatId}:${physicalPileKind}`
      : null;
  const isPhysicalPileZone = Boolean(physicalPileKey && pileView !== null);
  const isPhysicalPile = Boolean(
    isPhysicalPileZone && (pileView?.cards.length ?? 0) > 0,
  );

  // Auto-close empty physical piles (e.g. clicking an empty graveyard/library
  // or losing the last card mid-browse) so an invisible overlay never traps input.
  useEffect(() => {
    if (isPhysicalPileZone && (pileView?.cards.length ?? 0) === 0) {
      view.setInspection(null);
      view.setPile(null);
    }
  }, [isPhysicalPileZone, pileView?.cards.length, view.setInspection, view.setPile]);

  useEffect(() => {
    setPileScroll(0);
    setPileHoverIndex(null);
  }, [physicalPileKey]);

  const seatPileDecks = useMemo(() => {
    const decks = new Map<string, NonNullable<LiveSceneCard["deck"]>>();
    for (const [seatId, seatAppearance] of seatAppearances ?? []) {
      const sleeve = resolveSleeve3DSpec(seatAppearance.sleeveId);
      const cardTier = seatAppearance.cardEffectId
        ? wearTierOf(seatAppearance.cardEffectId, "card")
        : null;
      const sleeveTier = seatAppearance.sleeveEffectId
        ? wearTierOf(seatAppearance.sleeveEffectId, "sleeve")
        : null;
      let hash = 2166136261;
      const hashFor = (salt: string) => {
        hash = 2166136261;
        const input = `${seatId}:${salt}`;
        for (let i = 0; i < input.length; i += 1) {
          hash ^= input.charCodeAt(i);
          hash = Math.imul(hash, 16777619);
        }
        return ((hash >>> 0) % 9999) + 1;
      };
      decks.set(seatId, {
        sleeve,
        back: resolveDeckSleeve(seatAppearance),
        printedBack: resolveDeckSleeve({ sleeveId: null, backId: seatAppearance.backId }),
        finish: resolveSleeveFinish(sleeve?.id ?? seatAppearance.sleeveId),
        viewer: seatId === snapshot.viewerSeatId,
        ...(cardTier
          ? { cardEffect: { tier: cardTier, seed: hashFor("card") } }
          : {}),
        ...(sleeveTier
          ? { sleeveEffect: { tier: sleeveTier, seed: hashFor("sleeve") } }
          : {}),
      });
    }
    return decks;
  }, [seatAppearances, snapshot.viewerSeatId]);

  const isPhysicalPileInspect = Boolean(
    isPhysicalPile &&
      !stackEntry &&
      inspection?.source === "pile" &&
      inspected &&
      pileView?.cards.some(
        (card) => card.faceUp && card.id === inspected.handle,
      ),
  );
  const isPhysicalStackInspect = Boolean(
    stackEntry && !stackEntry.awaitingPayment,
  );
  // If an inspected pile card leaves or becomes concealed mid-inspection,
  // dismiss inspection cleanly instead of falling back to the legacy 2D overlay.
  useEffect(() => {
    if (isPhysicalPile && inspection?.source === "pile" && !isPhysicalPileInspect) {
      view.setInspection(null);
    }
  }, [isPhysicalPile, inspection?.source, isPhysicalPileInspect, view.setInspection]);
  const candidatePhysicalKey = isPhysicalStackInspect
    ? stackEntry!.handle
    : isPhysicalPileInspect
      ? inspected!.handle
      : !stackEntry &&
          !pileView &&
          inspection?.source !== "pile" &&
          !play?.table.presentingHand
        ? inspection?.role && view.kingdomFace
          ? `${snapshot.viewerSeatId}:role`
          : inspected?.handle ?? null
        : null;
  const isPhysicalTabletopInspect = Boolean(
    candidatePhysicalKey &&
      (isPhysicalStackInspect ||
        isPhysicalPileInspect ||
        tableSceneRef.current?.hasCardActor(candidatePhysicalKey)),
  );
  const physicalInspectKey = isPhysicalTabletopInspect
    ? candidatePhysicalKey
    : null;
  useEffect(() => {
    setInspectFlipped(false);
  }, [physicalInspectKey]);

  const castingView = play?.casting?.view ?? null;
  const hasCasting = Boolean(castingView || play?.stack.casting);
  const stackCol = useStackColumn(
    stackColumnHostRef,
    nonAwaitingStackEntries.length,
    inset,
    hasCasting,
  );
  const stackCompact = Boolean(
    stackCol?.stack.compactStack &&
      !play?.stack.pending &&
      !play?.stack.targets &&
      !play?.stack.locked,
  );
  const stackFolded = stackCompact && !stackExpanded;
  useEffect(() => {
    if (!nonAwaitingStackEntries.length || !stackCompact) {
      setStackExpanded(false);
    }
  }, [nonAwaitingStackEntries.length, stackCompact]);

  const objectsByHandle = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const stackSpellHandles = useMemo(() => {
    const stackZone = snapshot.zones.find((zone) => zone.zoneType === "stack");
    return new Set(stackZone?.visibility === "visible" ? stackZone.objects : []);
  }, [snapshot.zones]);

  const stackAbilitySpecs = useMemo((): readonly StackAbilitySpecEntry[] => {
    const list: StackAbilitySpecEntry[] = [];
    for (const entry of nonAwaitingStackEntries) {
      const faceHandle = stackFaceHandle(nonAwaitingStackEntries, entry);
      const srcObj = faceHandle ? objectsByHandle.get(faceHandle) : undefined;
      const rawUrl = srcObj ? faceOf(srcObj) : undefined;
      const known = srcObj?.identity.kind === "known" ? srcObj.identity : null;
      const isSpell =
        !entry.oracleText && faceHandle !== null && stackSpellHandles.has(faceHandle);
      if (isSpell && rawUrl && known) continue;
      const controllerName = seatNames.get(entry.controllerSeatId) ?? "";
      const frameAccent = stackAbilityAccent(known?.characteristics);
      const wubrg = (srcObj?.publicProperties?.colors ?? [])
        .map((c) => STACK_COLOR_MAP[c])
        .filter((c): c is "W" | "U" | "B" | "R" | "G" => Boolean(c));
      const artCropUrl = rawUrl ? (toArtCropUrl(rawUrl) ?? rawUrl) : undefined;
      if (isSpell && known) {
        const spec = {
          name: known.characteristics.name,
          typeLine: known.characteristics.typeLine,
          oracleText: known.characteristics.rulesText,
          artUrl: artCropUrl,
          frameAccent,
          ...(wubrg.length ? { colorIndicator: wubrg } : {}),
        };
        list.push({
          handle: entry.handle,
          cacheKey: `spell:${entry.handle}:${spec.name}:${spec.typeLine}:${spec.oracleText}:${artCropUrl ?? ""}`,
          spec,
        });
      } else {
        const name = known?.characteristics.name ?? entry.label;
        const typeLine = !known && controllerName ? controllerName : entry.label;
        const oracleText = publicStackEffect(entry, srcObj);
        const spec = {
          name,
          typeLine,
          oracleText,
          artUrl: artCropUrl,
          frameAccent,
          ...(wubrg.length ? { colorIndicator: wubrg } : {}),
        };
        list.push({
          handle: entry.handle,
          cacheKey: `ability:${entry.handle}:${name}:${typeLine}:${oracleText}:${artCropUrl ?? ""}`,
          spec,
        });
      }
    }
    return list;
  }, [nonAwaitingStackEntries, objectsByHandle, stackSpellHandles, faceOf, seatNames]);

  const stackAbilityFaceUrls = useStackAbilityFaces(stackAbilitySpecs);
  const stackAbilityKeyByHandle = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of stackAbilitySpecs) {
      map.set(item.handle, item.cacheKey);
    }
    return map;
  }, [stackAbilitySpecs]);

  const physicalCasting = useMemo((): LivePhysicalCastingCard | null => {
    if (!castingView || !stackCol?.cast) return null;
    const obj = objectsByHandle.get(castingView.source);
    const print = obj ? visiblePrint(prints, obj) : undefined;
    const isTransformed = Boolean(obj?.transformFace?.backFaceUp);
    const faceUrl = obj ? (effectiveFaceOf(obj) ?? castingView.face.src) : castingView.face.src;
    const backFaceUrl = print?.backUrl
      ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
      : undefined;
    const knownChars = obj?.identity.kind === "known" ? obj.identity.characteristics : null;
    const widthPx = STACK_CARD.width * stackCol.cast.scale;
    const heightPx = STACK_CARD.height * stackCol.cast.scale;
    const ownerSeat = obj?.ownerSeatId ?? snapshot.viewerSeatId;
    return {
      key: castingView.source,
      visualId: movementFrame?.objectVisualIds.get(castingView.source),
      submittedFromKey: castingView.submittedFrom,
      activating: play?.casting?.activating,
      stageCenterX: stackCol.cast.x + widthPx / 2,
      stageCenterY: stackCol.cast.y + heightPx / 2,
      stageWidth: widthPx,
      stageHeight: heightPx,
      faceUrl,
      backFaceUrl,
      fallback: knownChars
        ? {
            name: knownChars.name,
            typeLine: knownChars.typeLine,
            rulesText: knownChars.rulesText,
            stats:
              knownChars.printedPower != null && knownChars.printedToughness != null
                ? `${knownChars.printedPower}/${knownChars.printedToughness}`
                : undefined,
          }
        : {
            name: castingView.face.name,
            rulesText: castingView.face.rulesText,
          },
      print: faceUrl ? print?.treatment : undefined,
      deck: seatPileDecks.get(ownerSeat),
      originPileKey: play?.casting?.originPileKey ?? undefined,
      originStagePos: play?.casting?.castOrigin ?? undefined,
    };
  }, [
    castingView,
    stackCol?.cast,
    objectsByHandle,
    prints,
    effectiveFaceOf,
    snapshot.viewerSeatId,
    movementFrame,
    play?.casting?.activating,
    play?.casting?.originPileKey,
    play?.casting?.castOrigin,
    seatPileDecks,
  ]);

  const physicalStack = useMemo((): LivePhysicalStackState | null => {
    if (!nonAwaitingStackEntries.length || !stackCol?.stack) return null;
    const targetIds = play?.stack.targets?.ids;
    const items: LivePhysicalStackItem[] = nonAwaitingStackEntries.map((entry) => {
      const faceHandle = stackFaceHandle(nonAwaitingStackEntries, entry);
      const srcObj = faceHandle ? objectsByHandle.get(faceHandle) : undefined;
      const isSpell =
        !entry.oracleText && faceHandle !== null && stackSpellHandles.has(faceHandle);
      const isCopy = Boolean(entry.copyOf);
      const print = srcObj ? visiblePrint(prints, srcObj) : undefined;
      const isTransformed = Boolean(srcObj?.transformFace?.backFaceUp);
      const rawUrl = srcObj ? effectiveFaceOf(srcObj) : undefined;
      const abilityKey = stackAbilityKeyByHandle.get(entry.handle);
      const abilityUrl = abilityKey ? stackAbilityFaceUrls.get(abilityKey) : undefined;
      const faceUrl = isSpell && rawUrl ? rawUrl : abilityUrl;
      const backFaceUrl =
        isSpell && print?.backUrl
          ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
          : undefined;
      const knownChars =
        srcObj?.identity.kind === "known" ? srcObj.identity.characteristics : null;
      const ownerSeat = srcObj?.ownerSeatId ?? entry.controllerSeatId;
      const rim = targetIds?.has(entry.handle)
        ? "offered"
        : reading.selectedId === entry.handle
          ? "gold"
          : null;
      return {
        stackHandle: entry.handle,
        sourceObjectHandle: entry.sourceObject,
        visualId:
          movementFrame?.stackVisualIds.get(entry.handle) ??
          (isSpell && !isCopy && entry.sourceObject
            ? movementFrame?.objectVisualIds.get(entry.sourceObject)
            : undefined),
        kind: isCopy ? "copy" : isSpell ? "spell" : "ability",
        isCopy,
        controllerSeatId: entry.controllerSeatId,
        faceUrl,
        backFaceUrl,
        fallback: isSpell && knownChars
          ? {
              name: knownChars.name,
              typeLine: knownChars.typeLine,
              rulesText: knownChars.rulesText,
              stats:
                knownChars.printedPower != null && knownChars.printedToughness != null
                  ? `${knownChars.printedPower}/${knownChars.printedToughness}`
                  : undefined,
            }
          : {
              name: knownChars?.name ?? entry.label,
              typeLine: entry.label,
              rulesText: publicStackEffect(entry, srcObj),
            },
        print: isSpell && faceUrl ? print?.treatment : undefined,
        deck: seatPileDecks.get(ownerSeat),
        rim,
        originKey: entry.copyOf ?? entry.sourceObject ?? undefined,
      };
    });
    const scale = stackCol.stack.scale;
    return {
      items,
      anchorX: stackCol.stack.x,
      anchorY: stackCol.stack.y,
      scale,
      cardWidthPx: STACK_CARD.width * scale,
      cardHeightPx: STACK_CARD.height * scale,
      titleStepPx: STACK_PEEK.y * scale,
      visibleTitles: STACK_PEEK.most,
      scrollOffset: stackScrollOffset,
      folded: stackFolded,
      hoveredStackHandle: isPhysicalStackInspect ? null : stackHoverHandleRef.current,
      selectedStackHandle: reading.selectedId,
      inspectedStackHandle: isPhysicalStackInspect ? physicalInspectKey : null,
    };
  }, [
    nonAwaitingStackEntries,
    stackCol?.stack,
    play?.stack.targets?.ids,
    objectsByHandle,
    stackSpellHandles,
    prints,
    effectiveFaceOf,
    stackAbilityKeyByHandle,
    stackAbilityFaceUrls,
    reading.selectedId,
    movementFrame,
    seatPileDecks,
    stackScrollOffset,
    stackFolded,
    isPhysicalStackInspect,
    physicalInspectKey,
  ]);

  const handleStackHover = useCallback((nextHandle: string | null) => {
    if (stackHoverHandleRef.current === nextHandle) return;
    stackHoverHandleRef.current = nextHandle;
    tableSceneRef.current?.setStackHover(nextHandle);
  }, []);
  const handleStackScrollChange = useCallback((nextScroll: number) => {
    setStackScrollOffset(nextScroll);
    tableSceneRef.current?.setStackScroll(nextScroll);
  }, []);

  const physicalPileCards = useMemo((): readonly LivePhysicalPileCard[] => {
    if (!isPhysicalPile || !pileView || !physicalPileSeatId) return [];
    const pileDefaultDeck = seatPileDecks.get(physicalPileSeatId);
    return pileView.cards.map((card, index): LivePhysicalPileCard => {
      const obj =
        card.faceUp && card.object?.identity.kind === "known"
          ? card.object
          : null;
      const ownerDeck = obj
        ? (seatPileDecks.get(obj.ownerSeatId) ?? pileDefaultDeck)
        : pileDefaultDeck;
      if (!obj) {
        // Strict viewer privacy: concealed cards carry zero face/print/playable data.
        return {
          key: card.id,
          index,
          faceDown: true,
          deck: ownerDeck,
        };
      }
      const print = visiblePrint(prints, obj);
      const faceUrl = effectiveFaceOf(obj);
      const isTransformed = Boolean(obj.transformFace?.backFaceUp);
      const backFaceUrl = print?.backUrl
        ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
        : undefined;
      const chars = obj.identity.kind === "known" ? obj.identity.characteristics : null;
      return {
        key: card.id,
        index,
        faceDown: false,
        faceUrl,
        backFaceUrl,
        fallback: chars
          ? {
              name: chars.name,
              typeLine: chars.typeLine,
              rulesText: chars.rulesText,
              stats:
                chars.printedPower != null && chars.printedToughness != null
                  ? `${chars.printedPower}/${chars.printedToughness}`
                  : undefined,
            }
          : undefined,
        print: faceUrl ? print?.treatment : undefined,
        playable: Boolean(card.playable),
        deck: ownerDeck,
      };
    });
  }, [
    isPhysicalPile,
    pileView,
    physicalPileSeatId,
    seatPileDecks,
    prints,
    effectiveFaceOf,
  ]);

  const physicalPile = useMemo((): LivePhysicalPileState | null => {
    if (!isPhysicalPile || !physicalPileKind || !physicalPileSeatId || !physicalPileKey) {
      return null;
    }
    return {
      pileKey: physicalPileKey,
      kind: physicalPileKind,
      seatId: physicalPileSeatId,
      originKey: physicalPileKey,
      cards: physicalPileCards,
      scrollPosition: pileScroll,
      hoveredIndex: isPhysicalPileInspect ? null : pileHoverIndex,
      inspectedKey: isPhysicalPileInspect ? physicalInspectKey : null,
    };
  }, [
    isPhysicalPile,
    physicalPileKind,
    physicalPileSeatId,
    physicalPileKey,
    physicalPileCards,
    pileScroll,
    pileHoverIndex,
    isPhysicalPileInspect,
    physicalInspectKey,
  ]);

  const handlePhysicalPileScroll = useCallback((nextScroll: number) => {
    setPileScroll(nextScroll);
    tableSceneRef.current?.setPileScroll(nextScroll);
  }, []);
  const handlePhysicalPileHover = useCallback((nextIndex: number | null) => {
    setPileHoverIndex(nextIndex);
    tableSceneRef.current?.setPileHover(nextIndex);
  }, []);

  const inspectedOnBattlefield =
    Boolean(inspected) &&
    resolveObjectZoneType(snapshot, inspected!) === "battlefield";
  const physicalInspectObject = isPhysicalStackInspect ? inspectObject : inspected;
  const physicalPrint =
    isPhysicalTabletopInspect && physicalInspectObject
      ? visiblePrint(prints, physicalInspectObject)
      : undefined;
  const physicalCanFlip = Boolean(
    isPhysicalTabletopInspect &&
      physicalInspectObject &&
      physicalInspectObject.identity.kind === "known" &&
      (Boolean(physicalPrint?.backUrl) ||
        (!isPhysicalPileInspect &&
          !isPhysicalStackInspect &&
          Boolean(physicalInspectObject.faceDown))),
  );
  const physicalLandscape = Boolean(
    isPhysicalTabletopInspect && !isPhysicalStackInspect && physicalPrint?.layout === "planar",
  );
  const physicalHasActions = Boolean(
    isPhysicalTabletopInspect &&
      !isPhysicalStackInspect &&
      inspected &&
      play?.inspect.hasPriority &&
      ((play.inspect.abilities?.length ?? 0) > 0 ||
        Boolean(play.inspect.canCastOrPlay && play.inspect.onCastOrPlay) ||
        ((play.inspect.specialActions?.length ?? 0) > 0 &&
          Boolean(play.inspect.onSpecialAction))),
  );
  const physicalHasDetails = useMemo(() => {
    if (!isPhysicalTabletopInspect) return false;
    if (isPhysicalStackInspect) {
      return Boolean(
        stackCard &&
          (stackCard.controller ||
            stackCard.lines.length > 0 ||
            stackCard.entry.oracleText?.trim()),
      );
    }
    if (physicalHasActions) return true;
    if (!inspected) return false;
    const facts = inspectionFacts(inspected, inspectedOnBattlefield, seatNames);
    return Boolean(
      cardDetails(
        inspected,
        inspectedOnBattlefield,
        reconstructed.activeDescriptors.get(inspected.handle),
        facts,
      ),
    );
  }, [
    isPhysicalTabletopInspect,
    isPhysicalStackInspect,
    stackCard,
    physicalHasActions,
    inspected,
    inspectedOnBattlefield,
    seatNames,
    reconstructed.activeDescriptors,
  ]);
  const physicalInspectLayout = useMemo(
    () =>
      computePhysicalInspectLayout({
        viewportWidth: viewport.width,
        viewportHeight: viewport.height,
        landscape: physicalLandscape,
        hasActions: physicalHasActions,
        hasDetails: physicalHasDetails,
      }),
    [
      viewport.width,
      viewport.height,
      physicalLandscape,
      physicalHasActions,
      physicalHasDetails,
    ],
  );
  const physicalInspection = useMemo(
    () =>
      physicalInspectKey
        ? buildPhysicalInspectionState({
            key: physicalInspectKey,
            flipped: inspectFlipped,
            layout: physicalInspectLayout,
          })
        : null,
    [physicalInspectKey, inspectFlipped, physicalInspectLayout],
  );
  const handlePhysicalPointerTilt = useCallback((nx: number, ny: number) => {
    tableSceneRef.current?.setInspectionPointer(nx, ny);
  }, []);
  const getPhysicalProjectedRect = useCallback(
    () =>
      physicalInspectKey
        ? (tableSceneRef.current?.getProjectedCardRect(physicalInspectKey) ?? null)
        : null,
    [physicalInspectKey],
  );
  const getAnyProjectedCardRect = useCallback(
    (key: string) => tableSceneRef.current?.getProjectedCardRect(key) ?? null,
    [],
  );
  const closeInspection = useCallback(() => {
    view.setInspection(null);
  }, [view.setInspection]);
  const handlePileCardInspect = useCallback(
    (obj: PlayerObject, rect?: DOMRect) => handleCardInspect(obj, rect, "pile"),
    [handleCardInspect],
  );
  return (
    <>
      {!play?.table.prepared && (
        <MatchLoadingScreen
          ready={ready}
          viewerProgress={ready ? 100 : Math.floor(progress * 100)}
          snapshot={hidePlayers ? undefined : snapshot}
          seatNames={seatNames}
          seatBadges={seatBadges}
          title={title}
          subtitle={subtitle}
          spectating={spectating}
        />
      )}
      <ImmersiveFrame
        inert={!ready}
        leading={leading}
        playersLabel="Players"
        players={
          !hidePlayers && (
            <>
              <MatchSeatBar
                onOpenPile={view.openPile}
                snapshot={tableSnapshot}
                seatNames={seatNames}
                seatBadges={seatBadges}
                spectating={!!spectating}
                tableView={tableView}
                landing={view.landing}
                onPreview={view.setPreviewView}
                previewDisabled={play?.previewDisabled ?? cameraDisabled}
                seatMarks={play?.seatMarks ?? reading.seatMarks}
                gameEnded={play?.gameEnded ?? false}
                onToggleOverview={camera.toggleOverview}
                onActivateSeat={(id) => {
                  if (!play?.onSeat(id)) visit(id);
                }}
              />
              {play?.playerExtras}
            </>
          )
        }
        trailing={<MatchGlobalTrailing onLeaveTable={onLeave} />}
        side={side}
        tray={tray}
        trayHeight={trayHeight}
      >
        <MatchTable
          kingdomFace={view.kingdomFace}
          snapshot={tableSnapshot}
          spectating={!!spectating}
          view={tableView}
          seatNames={play?.tableNames ?? seatNames}
          seatBadges={seatBadges}
          seatPets={seatPets}
          seatAppearances={seatAppearances}
          faceOf={effectiveFaceOf}
          prints={prints}
          reconstructedDescriptors={reconstructed.activeDescriptors}
          onChangeView={camera.visit}
          onLanding={view.setLanding}
          onSelectSeat={visit}
          onGroup={view.openZoneCards}
          quickCamera={Boolean(previewView)}
          cameraDisabled={cameraDisabled || Boolean(previewView)}
          clearBottom={clearBottom}
          handRightInset={handRightInset}
          handBottomInset={handBottomInset}
          graphicsQuality={preferences.graphicsQuality}
          cameraAngle={preferences.cameraAngle}
          fastMode={preferences.spikeFastMode}
          feedbackSnapshot={snapshot}
          effectsVolume={(preferences.master * preferences.effects) / 10000}
          audible={ready}
          roomRequest={request}
          onRoomFailure={room.onFailure}
          onReadyChange={setReady}
          onLoadProgress={onProgress}
          inspectingHandle={isPhysicalTabletopInspect ? undefined : inspection?.handle}
          physicalInspection={physicalInspection}
          physicalPile={physicalPile}
          physicalCasting={physicalCasting}
          physicalStack={physicalStack}
          movementFrame={movementFrame}
          onCardInspect={handleCardInspect}
          onInspectRole={rect => view.setInspection({ role: true, rect, source: "table" })}
          onPile={(zone, seatId) => openPile({ zone, seatId })}
          {...(play?.table ?? {
            onCard: (obj: PlayerObject, _zone: string, rect: DOMRect) =>
              handleCardInspect(obj, rect, "table"),
          })}
          onSceneHandle={handleSceneHandle}
          marks={play?.table.marks ?? reading.marks}
        />
        <div ref={stackColumnHostRef} aria-hidden="true" style={{ display: "none" }} />
        <CombatLines lines={combatLines} follow={follow} />
        <MatchStack
          snapshot={snapshot}
          seatNames={seatNames}
          isMultiFace={object => {
            const print = visiblePrint(prints, object);
            return print?.layout === "split" || print?.layout === "adventure" || print?.layout === "aftermath";
          }}
          selectedId={reading.selectedId}
          onSelect={reading.select}
          onInspect={(stack, rect) => view.setInspection({ stack, rect })}
          place={stackCol?.stack}
          inspectedStackHandle={isPhysicalStackInspect ? physicalInspectKey : null}
          scrollOffset={stackScrollOffset}
          onScrollOffsetChange={handleStackScrollChange}
          onHoverStackItem={handleStackHover}
          folded={stackFolded}
          onExpandedChange={setStackExpanded}
          fastMode={preferences.spikeFastMode}
          follow={follow}
          clearBottom={inset}
          {...play?.stack}
        />
        {play?.casting && (
          <PhysicalCastingChrome
            view={play.casting.view}
            activating={play.casting.activating}
            stackCount={nonAwaitingStackEntries.length}
            place={stackCol?.cast}
            showCursorArrow={play.casting.showCursorArrow}
            lockedTargets={play.casting.lockedTargets}
            getProjectedCardRect={getAnyProjectedCardRect}
            follow={follow}
            clearBottom={clearBottom}
          />
        )}
        {children}
      </ImmersiveFrame>
      {isPhysicalTabletopInspect && physicalInspectKey ? (
        <PhysicalInspectChrome
          inspectKey={physicalInspectKey}
          object={physicalInspectObject}
          roleCard={inspection?.role ? view.kingdomFace : undefined}
          stackCard={isPhysicalStackInspect ? stackCard : undefined}
          seatNames={seatNames}
          onBattlefield={!isPhysicalStackInspect && inspectedOnBattlefield}
          reconstructedDescriptor={
            !isPhysicalStackInspect && inspected
              ? reconstructed.activeDescriptors.get(inspected.handle)
              : undefined
          }
          layout={physicalInspectLayout}
          canFlip={physicalCanFlip}
          flipped={inspectFlipped}
          onToggleFlip={() => setInspectFlipped((current) => !current)}
          onPointerTilt={handlePhysicalPointerTilt}
          getProjectedRect={getPhysicalProjectedRect}
          {...(!isPhysicalStackInspect && play?.inspect
            ? play.inspect
            : {
                hasPriority: false,
                commandPending: false,
                onActivateAbility: () => undefined,
              })}
          onClose={closeInspection}
        />
      ) : !(isPhysicalPile && inspection?.source === "pile") && !isPhysicalStackInspect ? (
        <CardInspectOverlay
          object={inspectObject}
          seatNames={seatNames}
          stackCard={stackCard}
          roleCard={inspection?.role ? view.kingdomFace : undefined}
          onBattlefield={inspectedOnBattlefield}
          sourceRect={inspection?.rect}
          prints={prints}
          fromPile={Boolean(pileView)}
          artUrl={concealed ? publicFaceDownUrl
            : inspectObject ? effectiveFaceOf(inspectObject) : undefined}
          faceDownBackUrl={inspectObject?.faceDown ? publicFaceDownUrl : undefined}
          reconstructedDescriptor={
            inspected ? reconstructed.activeDescriptors.get(inspected.handle) : undefined
          }
          {...(!stackCard && play?.inspect ? play.inspect : {
            hasPriority: false,
            commandPending: false,
            onActivateAbility: () => undefined,
          })}
          onClose={closeInspection}
        />
      ) : null}
      {isPhysicalPile && physicalPileKind && physicalPileSeatId && pileView && (
        <PhysicalPileChrome
          kind={physicalPileKind}
          seatId={physicalPileSeatId}
          accessibleLabel={pileView.title}
          cards={pileView.cards}
          viewport={viewport}
          scrollPosition={pileScroll}
          onScrollChange={handlePhysicalPileScroll}
          hoveredIndex={pileHoverIndex}
          onHoverIndexChange={handlePhysicalPileHover}
          inspectedKey={isPhysicalPileInspect ? physicalInspectKey : null}
          onInspectCard={handlePileCardInspect}
          onSelectCard={(object, rect) => {
            if (play?.onPileTarget?.(object, rect)) view.setPile(null);
            else handlePileCardInspect(object, rect);
          }}
          onClose={() => {
            view.setInspection(null);
            view.setPile(null);
          }}
        />
      )}
      <FoldedStackBrowser
        open={pileView !== null && !isPhysicalPileZone}
        title={pileView?.title ?? "Zone"}
        cards={pileView?.cards ?? []}
        faceOf={effectiveFaceOf}
        inspecting={Boolean(inspection)}
        prints={prints}
        appearances={seatAppearances}
        appearance={
          pile && "zone" in pile ? seatAppearances?.get(pile.seatId) : undefined
        }
        reducedMotion={preferences.spikeFastMode}
        onInspectCard={handlePileCardInspect}
        onSelectCard={(object, rect) => {
          if (play?.onPileTarget?.(object, rect)) view.setPile(null);
          else handlePileCardInspect(object, rect);
        }}
        onClose={() => view.setPile(null)}
      />
    </>
  );
}
