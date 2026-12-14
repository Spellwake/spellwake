import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import {
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  Pause,
  Play,
  ShieldCheck,
  SkipBack,
  SkipForward,
} from "@spellwake/ui/icons";
import type { PlayerObject } from "@spellwake/application-contracts";
import {
  ActionButton,
  designPixels,
  EmptyState,
  LoadingShape,
  LoadingState,
  RadioGroup,
  RangeSlider,
  SettingSwitch,
  TurnPhaseDisplay,
  type MatchPhase,
} from "@spellwake/ui";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { PHASE_MAP } from "../../match/phase-map";
import type { ReplaySource } from "../../match/replay-sources";
import {
  verifyShuffleProof,
  type ShuffleVerificationReport,
} from "../../match/shuffle-verifier";
import type { TableView } from "../../match/table-model";
import { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import { RequiredRoom, type TableRoom } from "./RequiredRoom";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { browsePile, groupPile, type BrowsedPile } from "../../match/browsed-pile";
import { FoldedStackBrowser } from "./FoldedStackBrowser";
import { MatchTable } from "./MatchTable";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { MatchSeatBar } from "./MatchSeatBar";
import { useLowerDock } from "./MatchPage";
import * as hud from "./match-hud.css";
import * as s from "./replay.css";

const ICON = designPixels(22);
/** How long each step shows while the replay plays. */
const PLAY_STEP_MS = 1100;
const noop = (): void => undefined;

type Ready = Extract<ReplaySource, { status: "ready" }>;

function Controls({ source }: { source: Ready }): ReactElement {
  const [playing, setPlaying] = useState(false);
  const [verifyOpen, setVerifyOpen] = useState(false);
  const [verifyReport, setVerifyReport] =
    useState<ShuffleVerificationReport | null>(null);
  const verifySeq = useRef(0);
  const { step, steps, go } = source;
  const last = Math.max(0, steps - 1);
  useEffect(() => {
    verifySeq.current += 1;
    setVerifyOpen(false);
    setVerifyReport(null);
  }, [source.gameIndex, source.shuffleProof]);
  async function runShuffleCheck(): Promise<void> {
    if (!source.shuffleProof) return;
    const token = ++verifySeq.current;
    setVerifyOpen(true);
    try {
      const report = await verifyShuffleProof(source.shuffleProof);
      if (verifySeq.current === token) setVerifyReport(report);
    } catch {
      if (verifySeq.current === token) {
        setVerifyReport({
          ok: false,
          reason: "Local Web Crypto verification is unavailable in this browser context.",
        });
      }
    }
  }
  // Playing moves on a step at a time and stops at the end.
  useEffect(() => {
    if (!playing) return;
    if (step >= last) {
      setPlaying(false);
      return;
    }
    const timer = window.setTimeout(() => go(step + 1), PLAY_STEP_MS);
    return () => window.clearTimeout(timer);
  }, [playing, step, last, go]);
  useToastFeedback(
    source.notice
      ? [{ id: "replay-notice", tone: "error", text: source.notice }]
      : [],
  );
  const turn = source.snapshot?.turn ?? null;
  const phase = turn
    ? PHASE_MAP[turn.phase]
    : { phase: "beginning" as MatchPhase, label: "Opening" };
  const active = turn?.activeSeatIds[0];
  const activeName = active ? source.seatNames.get(active) : undefined;
  const turnLabel = turn
    ? activeName
      ? `Turn ${turn.number} · ${activeName}`
      : `Turn ${turn.number}`
    : "Opening";
  const reading = steps === 0;
  return (
    <section className={s.panel} aria-label="Replay">
      <p className={s.title}>
        <span className={s.kicker}>Replay</span> {source.title}
      </p>
      {source.games.length > 1 && (
        <RadioGroup
          label="Game"
          treatment="chips"
          value={String(source.gameIndex)}
          options={source.games.map((game, index) => ({
            value: String(index),
            label: game.label,
          }))}
          onValueChange={(value) => {
            setPlaying(false);
            source.chooseGame(Number(value));
          }}
        />
      )}
      {source.snapshot && (
        <TurnPhaseDisplay
          turnLabel={turnLabel}
          phase={phase.phase}
          phaseLabel={phase.label}
        />
      )}
      <div className={s.scrubber}>
        <RangeSlider
          label="Step"
          min={0}
          max={last}
          step={1}
          value={step}
          disabled={reading}
          valueText={`Step ${step + 1} of ${steps}`}
          onValueChange={(next) => {
            setPlaying(false);
            go(Math.round(next));
          }}
        />
      </div>
      <div className={s.buttons}>
        <button
          type="button"
          className={s.button}
          aria-label="Previous turn"
          disabled={reading || step === 0}
          onClick={() => {
            setPlaying(false);
            source.previousTurn();
          }}
        >
          <SkipBack aria-hidden="true" />
        </button>
        <button
          type="button"
          className={s.button}
          aria-label="Previous step"
          disabled={reading || step === 0}
          onClick={() => {
            setPlaying(false);
            go(step - 1);
          }}
        >
          <ChevronLeft aria-hidden="true" />
        </button>
        <button
          type="button"
          className={s.play}
          aria-label={playing ? "Pause" : "Play"}
          aria-pressed={playing}
          disabled={reading || (!playing && step >= last)}
          onClick={() => setPlaying((on) => !on)}
        >
          {playing ? <Pause aria-hidden="true" /> : <Play aria-hidden="true" />}
        </button>
        <button
          type="button"
          className={s.button}
          aria-label="Next step"
          disabled={reading || step >= last}
          onClick={() => {
            setPlaying(false);
            go(step + 1);
          }}
        >
          <ChevronRight aria-hidden="true" />
        </button>
        <button
          type="button"
          className={s.button}
          aria-label="Next turn"
          disabled={reading || step >= last}
          onClick={() => {
            setPlaying(false);
            source.nextTurn();
          }}
        >
          <SkipForward aria-hidden="true" />
        </button>
      </div>
      <p className={s.count} aria-hidden="true">
        {reading ? "Reading the game…" : `Step ${step + 1} of ${steps}`}
      </p>
      {source.everyHand !== null && (
        <div className={s.setting}>
          <span>Show every hand</span>
          <SettingSwitch
            label="Show every hand"
            checked={source.everyHand}
            onCheckedChange={source.setEveryHand}
          />
        </div>
      )}
      {source.shuffleProof && (
        <>
          <button
            type="button"
            className={s.verifyTrigger}
            onClick={() => void runShuffleCheck()}
          >
            <ShieldCheck size={16} aria-hidden="true" />
            Verify Fair Game
          </button>
          {verifyOpen && verifyReport && (
            <div className={s.verifyCard} role="status">
              {verifyReport.ok ? (
                <>
                  <p className={s.verifyOk}>
                    {source.shuffleProof.draws.length > 0 ||
                    verifyReport.finalEntropyPosition > 0 ? (
                      <>
                        Verified: SHA-256 commitment and contiguous tape [0..
                        {verifyReport.finalEntropyPosition}] matched (
                        {verifyReport.openingRollVerified
                          ? "opening d20 roll verified, "
                          : ""}
                        {verifyReport.shufflesVerified} shuffles,{" "}
                        {verifyReport.randomDrawsVerified} random draws, zero
                        hand smoothing).
                      </>
                    ) : (
                      <>
                        Verified: Pre-game SHA-256 commitment matched the
                        revealed master seed
                        {verifyReport.openingRollVerified
                          ? " and opening d20 roll"
                          : ""}
                        .
                      </>
                    )}
                  </p>
                  <p className={s.verifyHash}>
                    Commit: {source.shuffleProof.seedCommitment.slice(0, 24)}...
                  </p>
                </>
              ) : (
                <p className={s.verifyFail}>{verifyReport.reason}</p>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}

function ReadyReplay({
  room,
  source,
  onBack,
}: {
  source: Ready;
  room: TableRoom;
  onBack: () => void;
}): ReactElement {
  const dock = useLowerDock();
  const snapshot = source.snapshot;
  const { preferences, request: roomRequest } = room;
  const [tableReady, setTableReady] = useState(false);
  const [view, setView] = useState<TableView | null>(null);
  const [previewView, setPreviewView] = useState<TableView | null>(null);
  const [landing, setLanding] = useState<string | null>(null);
  const [inspection, setInspection] = useState<{card: PlayerObject; rect?: DOMRect | undefined} | null>(null);
  const inspectedCard = inspection?.card ?? null;
  const inspect = (card: PlayerObject, rect?: DOMRect) => setInspection({card, rect});
  const [browsedPile, setBrowsedPile] = useState<BrowsedPile | null>(null);
  const shownView: TableView | null = previewView ?? (snapshot
    ? view &&
      (view.kind === "overview" ||
        snapshot.players.some((p) => p.seatId === view.seatId))
      ? view
      : { kind: "seat", seatId: snapshot.viewerSeatId }
    : null);
  const viewingCards = Boolean(inspectedCard || browsedPile);

  const camera = useTableCameraHotkeys({
    seats: snapshot?.players ?? [],
    viewerSeatId: snapshot?.viewerSeatId ?? "",
    currentView: shownView ?? { kind: "overview" },
    onChangeView: setView,
    disabled: !tableReady || !snapshot || viewingCards || Boolean(previewView),
  });

  useEffect(() => {
    setInspection(null);
    setBrowsedPile(null);
  }, [source.gameIndex, source.step, source.everyHand]);

  const pileCards = useMemo(
    () => browsedPile && snapshot ? browsePile(snapshot, browsedPile, source.seatNames) : null,
    [browsedPile, snapshot, source.seatNames],
  );

  return (
    <>
      <ImmersiveFrame
        inert={Boolean(snapshot) && !tableReady}
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <button
            type="button"
            className={hud.circleHudAction}
            aria-label="Back to history"
            onClick={onBack}
          >
            <ArrowLeft size={ICON} aria-hidden="true" />
          </button>
        }
        trailing={<MatchGlobalTrailing onLeaveTable={onBack} />}
        players={
          snapshot && shownView ? (
            <MatchSeatBar
              snapshot={snapshot}
              seatNames={source.seatNames}
              seatBadges={source.seatBadges}
              tableView={shownView}
              landing={landing}
              onPreview={setPreviewView}
              previewDisabled={viewingCards}
              onToggleOverview={camera.toggleOverview}
              onActivateSeat={(seatId) => camera.visit({ kind: "seat", seatId })}
            />
          ) : null
        }
        side={<Controls source={source} />}
      >
        {snapshot && shownView ? (
          <MatchTable
            prints={source.prints}
            // Nothing on a replayed table can be played.
            snapshot={{
              ...snapshot,
              decisions: [],
              turn: snapshot.turn && { ...snapshot.turn, prioritySeatIds: [] },
            }}
            view={shownView}
            seatNames={source.seatNames}
            seatBadges={source.seatBadges}
            faceOf={source.faceOf}
            clearBottom={dock.clearBottom}
            handRightInset={dock.handRightInset}
            graphicsQuality={preferences.graphicsQuality}
            cameraAngle={preferences.cameraAngle}
            fastMode={preferences.spikeFastMode}
            roomRequest={roomRequest}
            onRoomFailure={room.onFailure}
            showLoadingVeil
            onReadyChange={setTableReady}
            onCard={(obj, _zone, rect) => inspect(obj, rect)}
            onCardInspect={inspect}
            onSelectSeat={(seatId) => camera.visit({ kind: "seat", seatId })}
            onChangeView={camera.visit}
            onLanding={setLanding}
            quickCamera={Boolean(previewView)}
            cameraDisabled={viewingCards || Boolean(previewView)}
            onGroup={(title, objects) => setBrowsedPile(groupPile(title, objects))}
            onPile={(zone, seatId, back) => setBrowsedPile({ seatId, zone, back })}
          />
        ) : (
          <div className={s.reading}>
            <LoadingState label="Reading the game…">
              <LoadingShape width={260} height={36} />
            </LoadingState>
          </div>
        )}
      </ImmersiveFrame>
      <CardInspectOverlay
        fromPile={Boolean(browsedPile)}
        prints={source.prints}
        object={inspectedCard}
        sourceRect={inspection?.rect}
        artUrl={inspectedCard ? source.faceOf(inspectedCard) : undefined}
        hasPriority={false}
        commandPending={false}
        onActivateAbility={noop}
        onClose={() => setInspection(null)}
      />
      <FoldedStackBrowser
        open={pileCards !== null}
        title={pileCards?.title ?? ""}
        cards={pileCards?.cards ?? []}
        prints={source.prints}
        faceOf={source.faceOf}
        inspecting={Boolean(inspectedCard)}
        libraryBack={browsedPile && "zone" in browsedPile ? browsedPile.back : undefined}
        reducedMotion={preferences.spikeFastMode}
        onSelectCard={inspect}
        onClose={() => setBrowsedPile(null)}
      />
    </>
  );
}

/**
 * A finished match, replayed on the table: every step of a game from the
 * player's own seat (or with every hand, once the game allows it), with the
 * steps to move through where the turn's actions were.
 */
export function ReplayPage({
  matchId,
  source,
  onBack,
}: {
  matchId: string;
  source: ReplaySource;
  onBack: () => void;
}): ReactElement {
  if (source.status === "ready")
    return (
      <RequiredRoom
        seed={matchId}
        seatCount={source.snapshot?.players.length ?? source.seatNames.size}
        onBack={onBack}
      >
        {(room) => (
          <ReadyReplay
            key={matchId}
            room={room}
            source={source}
            onBack={onBack}
          />
        )}
      </RequiredRoom>
    );
  if (source.status === "loading")
    return (
      <section className={s.empty} aria-label="Loading replay">
        <LoadingState label="Reading the match…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  return (
    <section className={s.empty} aria-label="Replay unavailable">
      <EmptyState title="Replay unavailable" action={<ActionButton onClick={onBack}>Back</ActionButton>} />
    </section>
  );
}
