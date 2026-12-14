import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { ActionMenu, Dialog, Divider, type MenuCommand } from "@spellwake/ui";
import {
  ArrowLeft,
  ChevronDown,
  History,
  HourglassHalf,
  SlidersHorizontal,
} from "@spellwake/ui/icons";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { browsePile } from "../../match/browsed-pile";
import { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import { viewingSnapshot, type ReplaySource } from "../../match/replay-sources";
import {
  resolveEffectiveSpectatorDelaySeconds,
  type SpectatorWindowPolicy,
} from "../../match/spectator-overlay";
import {
  verifyShuffleProof,
  type ShuffleVerificationReport,
} from "../../match/shuffle-verifier";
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
          {(source.formatName ?? source.title) && (
            <span className={s.format}>
              {source.formatName ?? source.title} {"\u00b7"}{" "}
            </span>
          )}
          {label}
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

function Options({
  source,
  snapshot,
  overview,
  toggle,
  visit,
  replay,
  onVerify,
}: {
  source: ViewingSource;
  snapshot: PlayerSnapshot;
  overview: boolean;
  toggle: () => void;
  visit: (id: string) => void;
  replay: boolean;
  onVerify: () => void;
}) {
  const [report, setReport] = useState<
    ShuffleVerificationReport | "checking" | null
  >(null);
  const button = useRef<HTMLButtonElement>(null);
  const proof = replay ? source.shuffleProof : null;
  const commands: MenuCommand[] = snapshot.players.map((player, index) => ({
    id: "seat-" + index,
    label: source.seatNames.get(player.seatId) || "Player " + (index + 1),
    detail:
      player.handCount + " in hand · " + player.libraryCount + " in library",
  }));
  commands.push({
    id: "overview",
    label: "Table overview",
    current: overview,
    dividerBefore: true,
  });
  if (source.everyHand !== null)
    commands.push({
      id: "hands",
      label: "Show every hand",
      current: source.everyHand,
    });
  if (proof) commands.push({ id: "verify", label: "Verify fair game" });
  useEffect(() => {
    if (!proof || report !== "checking") return;
    let cancelled = false;
    void verifyShuffleProof(proof).then(
      (result) => {
        if (!cancelled) setReport(result);
      },
      () => {
        if (!cancelled)
          setReport({
            ok: false,
            reason: "Local verification is unavailable in this browser.",
          });
      },
    );
    return () => {
      cancelled = true;
    };
  }, [proof, report]);
  return (
    <>
      <ActionMenu
        label="Viewing options"
        commands={commands}
        trigger={
          <button
            type="button"
            className={s.options}
            ref={button}
            aria-label="Viewing options"
          >
            <SlidersHorizontal size={21} aria-hidden />
          </button>
        }
        onCommand={(id) => {
          if (id.startsWith("seat-")) {
            const seat = snapshot.players[Number(id.slice(5))];
            if (seat) visit(seat.seatId);
          }
          if (id === "overview") toggle();
          if (id === "hands" && source.everyHand !== null)
            source.setEveryHand(!source.everyHand);
          if (id === "verify" && proof) {
            onVerify();
            setReport("checking");
          }
        }}
      />
      {proof && (
        <Dialog
          open={report !== null}
          title="Verify fair game"
          size="compact"
          onClose={() => setReport(null)}
          returnFocusRef={button}
        >
          <div className={s.verification} role="status">
            {!report || report === "checking" ? (
              "Verifying…"
            ) : report.ok ? (
              <>
                <p>The revealed seed matches the pregame commitment.</p>
                {report.openingRollVerified && (
                  <p>Opening d20 roll verified.</p>
                )}
                {report.finalEntropyPosition > 0 && (
                  <p>
                    {report.shufflesVerified} shuffles and{" "}
                    {report.randomDrawsVerified} random draws verified.
                  </p>
                )}
                <code>{proof.seedCommitment}</code>
              </>
            ) : (
              report.reason
            )}
          </div>
        </Dialog>
      )}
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
  const [ready, setReady] = useState(false);
  const [playing, setPlaying] = useState(false);
  const view = useGameView(snapshot);
  const { inspection, pile, setPile, setInspection } = view;
  const inspected = inspection
    ? (snapshot.visibleObjects.find((o) => o.handle === inspection.handle) ??
      null)
    : null;
  const pileView = pile
    ? browsePile(snapshot, pile, source.seatNames, undefined, !replay)
    : null;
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
    if (inspection && !inspected) setInspection(null);
  }, [viewingCards, inspection, inspected, setInspection]);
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
      subtitle={"Game " + (source.gameIndex + 1) + " · Preparing table"}
      spectating={!replay}
      hidePlayers={!visible}
      inspected={inspected}
      pileView={pileView}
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
          <TurnSummary turn={snapshot.turn} />
          {replay && (
            <ReplayTransport
              source={source}
              playing={playing}
              setPlaying={setPlaying}
              blocked={!ready || viewingCards}
            />
          )}
          <Options
            source={source}
            snapshot={snapshot}
            overview={view.tableView.kind === "overview"}
            toggle={camera.toggleOverview}
            visit={(seatId) => camera.visit({ kind: "seat", seatId })}
            replay={replay}
            onVerify={() => setPlaying(false)}
          />
        </section>
      )}
    </GameExperience>
  );
}
