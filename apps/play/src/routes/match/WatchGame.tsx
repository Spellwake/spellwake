import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { ActionMenu, Divider } from "@spellwake/ui";
import {
  ArrowLeft,
  ChevronDown,
  History,
  HourglassHalf,
} from "@spellwake/ui/icons";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { usePageTitle } from "../../atoms/page-title";
import { browsePile } from "../../match/browsed-pile";
import { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import {
  MovementReconciler,
  type ReconciledMovementFrame,
} from "../../match/movement-reconciler";
import {
  createTrackedObjectInspectionState,
  resolveTrackedObjectInspection,
} from "../../match/inspection-continuity";
import { viewingPriority, viewingSnapshot, type ReplaySource } from "../../match/replay-sources";
import {
  resolveEffectiveSpectatorDelaySeconds,
  type SpectatorWindowPolicy,
} from "../../match/spectator-overlay";
import { GameExperience, useGameView } from "./GameExperience";
import { ReplayTransport } from "./ReplayTransport";
import type { TableRoom } from "./RequiredRoom";
import { TurnSummary } from "./TurnPhaseRail";
import * as hud from "./match-hud.css";
import * as s from "./replay.css";

export type ViewingSource = Extract<ReplaySource, { status: "ready" }>;

export type WatchMode =
  { kind: "replay" } | { kind: "spectator"; policy: SpectatorWindowPolicy };

function WatchHeading({
  source,
  mode,
  onBack,
}: {
  source: ViewingSource;
  mode: WatchMode;
  onBack: () => void;
}) {
  const replay = mode.kind === "replay";
  const delay = replay ? 0 : resolveEffectiveSpectatorDelaySeconds(mode.policy);
  const selectable = replay && source.games.length > 1;
  const label =
    source.games[source.gameIndex]?.label ?? "Game " + (source.gameIndex + 1);
  const content = (
    <>
      <span className={s.title}>
        {replay ? (
          <>
            <History size={18} aria-hidden />
            Replay
          </>
        ) : delay ? (
          <>
            <HourglassHalf size={16} aria-hidden />
            {Math.floor(delay / 60)}:{String(delay % 60).padStart(2, "0")} delay
          </>
        ) : (
          <>
            <span className={s.live} />
            Live
          </>
        )}
      </span>
      <span className={s.meta}>
        <span>
          {replay ? (
            <>
              {(source.formatName ?? source.title) && (
                <span className={s.format}>{source.formatName ?? source.title} · </span>
              )}
              {label}
            </>
          ) : (
            <>
              <span className={s.format}>{label} · </span>
              {mode.policy.revealHandsAfterDelay ? "Hands visible" : "Hands hidden"}
            </>
          )}
        </span>
        {selectable && <ChevronDown size={12} aria-hidden />}
      </span>
    </>
  );
  return (
    <>
      <button
        type="button"
        className={hud.circleHudAction}
        onClick={onBack}
        aria-label={replay ? "Back to history" : "Leave spectator view"}
      >
        <ArrowLeft size={22} aria-hidden />
      </button>
      <div className={s.heading} data-pod={source.seatNames.size > 2}>
        <Divider orientation="vertical" />
        {selectable ? (
          <ActionMenu
            label="Choose game"
            trigger={
              <button
                type="button"
                className={s.identity}
                aria-label={"Choose game, " + label}
              >
                {content}
              </button>
            }
            commands={source.games.map((game, index) => ({
              id: String(index),
              label: game.label,
              current: index === source.gameIndex,
            }))}
            onCommand={(value) => source.chooseGame(Number(value))}
          />
        ) : (
          <div className={s.identity}>{content}</div>
        )}
      </div>
    </>
  );
}

/** Both viewers adapt an authorized snapshot to the exact same table the players see. */
export function WatchGame({
  source,
  snapshot: frame,
  mode,
  onBack,
  room,
}: {
  source: ViewingSource;
  snapshot: PlayerSnapshot;
  mode: WatchMode;
  onBack: () => void;
  room: TableRoom;
}): ReactElement {
  const replay = mode.kind === "replay";
  const visible = replay || mode.policy.broadcastOverlayEnabled;
  const snapshot = useMemo(() => viewingSnapshot(frame), [frame]);
  const reconcilerRef = useRef<MovementReconciler | null>(null);
  if (!reconcilerRef.current) {
    reconcilerRef.current = new MovementReconciler();
  }
  const disclosureKey = source.disclosureKey ?? String(source.everyHand);
  const reconciledCacheRef = useRef<{
    snapshot: PlayerSnapshot;
    replay: boolean;
    disclosureKey: string | undefined;
    frame: ReconciledMovementFrame;
  } | null>(null);
  const movementFrame = useMemo(() => {
    const cached = reconciledCacheRef.current;
    if (
      cached &&
      cached.snapshot === snapshot &&
      cached.replay === replay &&
      cached.disclosureKey === disclosureKey
    ) {
      return cached.frame;
    }
    const next = reconcilerRef.current!.reconcile(snapshot, {
      delivery: replay ? "replay" : "spectator",
      ...(disclosureKey !== undefined ? { disclosureKey } : {}),
    });
    reconciledCacheRef.current = {
      snapshot,
      replay,
      disclosureKey,
      frame: next,
    };
    return next;
  }, [snapshot, replay, disclosureKey]);
  const [ready, setReady] = useState(false);
  const [playing, setPlaying] = useState(false);
  const view = useGameView(snapshot, { spectating: !replay });
  const watchTitle = useMemo(() => {
    const names = snapshot.players
      .map((p) => source.seatNames.get(p.seatId)?.trim() || "")
      .filter(Boolean);
    if (names.length === 2) {
      const pairing = `${names[0]} vs ${names[1]}`;
      return replay ? `Replay: ${pairing}` : `Spectating: ${pairing}`;
    }
    if (names.length > 2) {
      return replay
        ? `Replay · ${names.length}p Match`
        : `Spectating · ${names.length}p Match`;
    }
    return null;
  }, [snapshot.players, source.seatNames, replay]);
  usePageTitle(watchTitle);
  const { inspection, pile, setPile, setInspection } = view;
  const pileView = pile
    ? browsePile(snapshot, pile, source.seatNames, undefined, !replay)
    : null;
  const objectByHandle = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const trackedInspectionRef = useRef(createTrackedObjectInspectionState());
  const trackedInspection = resolveTrackedObjectInspection({
    snapshot,
    objectByHandle,
    inspectedHandle: inspection?.handle,
    source: inspection?.source,
    pileView,
    movementFrame,
    state: trackedInspectionRef.current,
  });
  const inspected = trackedInspection.object;
  const viewingCards = !!(inspection || pile);
  const camera = useTableCameraHotkeys({
    seats: snapshot.players,
    viewerSeatId: snapshot.viewerSeatId,
    currentView: view.tableView,
    onChangeView: view.setView,
    disabled: !ready || viewingCards || !!view.previewView,
  });
  useEffect(() => {
    if (viewingCards) setPlaying(false);
    trackedInspectionRef.current = trackedInspection.nextState;
    if (trackedInspection.reboundHandle && inspection?.handle) {
      setInspection({ ...inspection, handle: trackedInspection.reboundHandle });
    } else if (trackedInspection.shouldDismiss) {
      setInspection(null);
    }
  }, [
    viewingCards,
    inspection,
    trackedInspection.nextState,
    trackedInspection.reboundHandle,
    trackedInspection.shouldDismiss,
    setInspection,
  ]);
  useLayoutEffect(() => {
    setInspection(null);
    setPile(null);
  }, [source.gameIndex, source.step, source.everyHand, setInspection, setPile]);
  useToastFeedback(
    source.notice
      ? [{ id: "view-notice", tone: "error", text: source.notice }]
      : [],
  );
  const footer = useRef<HTMLElement>(null);
  const [height, setHeight] = useState(0);
  useLayoutEffect(() => {
    const node = footer.current;
    if (!node || !replay) return;
    const measure = () => setHeight(node.getBoundingClientRect().height);
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    measure();
    return () => observer.disconnect();
  }, [replay]);
  const [idle, setIdle] = useState(false);
  const wake = useCallback(() => setIdle(false), []);
  useEffect(() => {
    if (!playing) {
      wake();
      return;
    }
    let timer: number;
    const reset = () => {
      wake();
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setIdle(true), 3500);
    };
    reset();
    const events = [
      "pointermove",
      "pointerdown",
      "keydown",
      "focusin",
    ] as const;
    for (const event of events) window.addEventListener(event, reset);
    return () => {
      window.clearTimeout(timer);
      for (const event of events) window.removeEventListener(event, reset);
    };
  }, [playing, wake]);
  return (
    <GameExperience
      source={source}
      snapshot={snapshot}
      room={room}
      view={view}
      camera={camera}
      cameraDisabled={viewingCards}
      faceOf={source.faceOf}
      onLeave={onBack}
      ready={ready}
      setReady={setReady}
      title={source.title}
      subtitle={"Game " + (source.gameIndex + 1)}
      spectating={!replay}
      hidePlayers={!visible}
      inspected={inspected}
      pileView={pileView}
      movementFrame={movementFrame}
      trayHeight={0}
      handBottomInset={height}
      leading={<WatchHeading source={source} mode={mode} onBack={onBack} />}
    >
      {visible && (
        <section
          ref={footer}
          className={replay ? s.dock : s.corners}
          aria-label={replay ? "Replay" : "Spectator"}
          data-idle={idle && playing}
        >
          <TurnSummary turn={snapshot.turn} priority={viewingPriority(frame, source.seatNames)} />
          {replay && (
            <ReplayTransport
              source={source}
              playing={playing}
              setPlaying={setPlaying}
              blocked={!ready || viewingCards}
            />
          )}
        </section>
      )}
    </GameExperience>
  );
}
