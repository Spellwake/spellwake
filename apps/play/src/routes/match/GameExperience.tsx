import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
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
import type { TableView } from "../../match/table-model";
import { resolveObjectZoneType } from "../../match/action-wiring";
import { visiblePrint } from "../../match/match-prints";
import { stackDetails, stackFaceHandle, stackIdentity } from "../../match/stack-layout";
import {
  useReconstructedCardFaces,
  type ReconstructedBattlefieldState,
} from "../../match/reconstructed-card";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { FoldedStackBrowser } from "./FoldedStackBrowser";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { resolveDeckSleeve } from "../../cosmetics/sleeve-catalog";
import { usePaintedSleeveDataUrl } from "../../cosmetics/use-painted-sleeve";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import { faceDownScryfallUrl } from "../../match/face-down-art";
import { MatchSeatBar, type MatchSeatBarProps } from "./MatchSeatBar";
import { MatchStack, useStackReading } from "./stack";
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
  } | null>(null);
  const [pile, setPile] = useState<BrowsedPile | null>(null);
  // A group belongs to a single frame. Zone browsers follow later revisions.
  useEffect(() => {
    setPile((current) => (current && "cards" in current ? null : current));
  }, [snapshot.throughEventSequence]);
  const handleCardInspect = (obj: PlayerObject, rect?: DOMRect) =>
    setInspection({ handle: obj.handle, rect });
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
    | "castOrigin"
    | "activationPayment"
    | "previewTargets"
    | "locked"
    | "suspended"
    | "casting"
  >;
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
  play?: PlayBindings;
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
  const [progress, setProgress] = useState(0.14);
  useEffect(() => setProgress(0.14), [request.manifestUrl]);
  const onProgress = useCallback((fraction: number) => {
    setProgress((current) =>
      Math.max(current, 0.16 + Math.min(1, Math.max(0, fraction)) * 0.78),
    );
  }, []);
  const reading = useStackReading(snapshot);
  const stackEntry = inspection?.stack
    ? snapshot.stack.find((entry) => entry.handle === inspection.stack)
    : undefined;
  useEffect(() => {
    if (inspection?.stack && !stackEntry) view.setInspection(null);
  }, [inspection, stackEntry, view.setInspection]);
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
          inspectingHandle={inspection?.handle}
          onCardInspect={handleCardInspect}
          onInspectRole={rect => view.setInspection({ role: true, rect })}
          onPile={(zone, seatId, back) => openPile({ zone, seatId, back })}
          {...(play?.table ?? {
            onCard: (obj: PlayerObject, _zone: string, rect: DOMRect) =>
              handleCardInspect(obj, rect),
          })}
          marks={play?.table.marks ?? reading.marks}
        />
        <CombatLines lines={combatLines} follow={follow} />
        <MatchStack
          snapshot={snapshot}
          seatNames={seatNames}
          // Pass the un-reconstructed `faceOf` so stack ability trigger cards crop
          // the original Scryfall artwork instead of nesting a reconstructed card frame.
          faceOf={faceOf}
          isMultiFace={object => {
            const print = visiblePrint(prints, object);
            return print?.layout === "split" || print?.layout === "adventure" || print?.layout === "aftermath";
          }}
          selectedId={reading.selectedId}
          onSelect={reading.select}
          onInspect={(stack, rect) => view.setInspection({ stack, rect })}
          fastMode={preferences.spikeFastMode}
          follow={follow}
          clearBottom={inset}
          {...play?.stack}
        />
        {children}
      </ImmersiveFrame>
      <CardInspectOverlay
        object={inspectObject}
        seatNames={seatNames}
        stackCard={stackCard}
        roleCard={inspection?.role ? view.kingdomFace : undefined}
        onBattlefield={!!inspected && resolveObjectZoneType(snapshot, inspected) === "battlefield"}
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
        onClose={() => view.setInspection(null)}
      />
      <FoldedStackBrowser
        open={pileView !== null}
        title={pileView?.title ?? "Zone"}
        cards={pileView?.cards ?? []}
        shared={pileView?.shared}
        onChangeZone={(zone) => {
          if (pileView?.shared)
            openPile({ zone, seatId: pileView.shared.seatId });
        }}
        faceOf={effectiveFaceOf}
        inspecting={Boolean(inspection)}
        prints={prints}
        appearances={seatAppearances}
        appearance={
          pile && "zone" in pile ? seatAppearances?.get(pile.seatId) : undefined
        }
        libraryBack={pile && "zone" in pile ? pile.back : undefined}
        reducedMotion={preferences.spikeFastMode}
        onInspectCard={handleCardInspect}
        onSelectCard={(object, rect) => {
          if (play?.onPileTarget?.(object, rect)) view.setPile(null);
          else handleCardInspect(object, rect);
        }}
        onClose={() => view.setPile(null)}
      />
    </>
  );
}
