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
  designPixels,
  EmptyState,
  LoadingShape,
  LoadingState,
  PlayerIdentity,
  RadioGroup,
  RangeSlider,
  SettingSwitch,
  TurnPhaseDisplay,
  type MatchPhase,
} from "@spellwake/ui";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import * as frame from "../../components/shell/frames.css";
import type { ReplaySource } from "../../match/replay-sources";
import {
  verifyShuffleProof,
  type ShuffleVerificationReport,
} from "../../match/shuffle-verifier";
import { seatBoard, type TableView } from "../../match/table-model";
import { useMatchTableSettings } from "../../match/use-match-table-settings";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { FoldedStackBrowser, type StackBrowserCard } from "./FoldedStackBrowser";
import { MatchTable } from "./MatchTable";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { PHASE_MAP, useLowerDock } from "./MatchPage";
import { SeatPortrait } from "./SeatPortrait";
import * as s from "./replay.css";

const ICON = designPixels(26);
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
  source,
  onBack,
}: {
  source: Ready;
  onBack: () => void;
}): ReactElement {
  const dock = useLowerDock();
  const { preferences, roomRequest } = useMatchTableSettings();
  const snapshot = source.snapshot;
  const [view, setView] = useState<TableView | null>(null);
  const [inspectedCard, setInspectedCard] = useState<PlayerObject | null>(null);
  const [browsedPile, setBrowsedPile] = useState<{
    seatId: string;
    zone: "library" | "graveyard";
  } | null>(null);
  const viewer = snapshot?.viewerSeatId ?? null;
  const shownView: TableView | null = snapshot
    ? view &&
      (view.kind === "overview" ||
        snapshot.players.some((p) => p.seatId === view.seatId))
      ? view
      : { kind: "seat", seatId: snapshot.viewerSeatId }
    : null;

  useEffect(() => {
    setInspectedCard(null);
    setBrowsedPile(null);
  }, [source.gameIndex, source.step, source.everyHand]);

  const pileCards = useMemo((): {
    title: string;
    cards: StackBrowserCard[];
  } | null => {
    if (!browsedPile || !snapshot) return null;
    const board = seatBoard(snapshot, browsedPile.seatId);
    const seatName = source.seatNames.get(browsedPile.seatId) ?? "";
    if (browsedPile.zone === "library") {
      const count = board.libraryCount;
      return {
        title: seatName ? `${seatName} · Library (${count})` : `Library (${count})`,
        cards: Array.from({ length: count }, (_, idx) => ({
          id: `lib-${browsedPile.seatId}-${idx}`,
          object: null,
          faceUp: false,
        })),
      };
    }
    return {
      title: seatName
        ? `${seatName} · Graveyard (${board.graveyard.length})`
        : `Graveyard (${board.graveyard.length})`,
      cards: board.graveyard.map((obj) => ({
        id: obj.handle,
        object: obj,
        faceUp: obj.identity.kind === "known",
      })),
    };
  }, [browsedPile, snapshot, source.seatNames]);

  return (
    <>
      <ImmersiveFrame
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <button
            type="button"
            className={frame.hudButton}
            aria-label="Back to history"
            onClick={onBack}
          >
            <ArrowLeft size={ICON} aria-hidden="true" />
          </button>
        }
        trailing={<MatchGlobalTrailing iconSize={ICON} onLeaveTable={onBack} />}
        players={snapshot?.players.map((player, index) => {
          const name = source.seatNames.get(player.seatId) ?? "";
          const life = Number(player.life);
          return (
            <PlayerIdentity
              key={player.seatId}
              presentation="seat"
              name={name}
              {...(!player.eliminated && Number.isFinite(life) ? { life } : {})}
              actionLabel={
                player.seatId === viewer
                  ? "View your board"
                  : name
                    ? `View ${name}’s board`
                    : "View board"
              }
              onActivate={() => setView({ kind: "seat", seatId: player.seatId })}
              takingTurn={
                snapshot.turn?.activeSeatIds.includes(player.seatId) ?? false
              }
              viewingOpponent={
                shownView?.kind === "seat" &&
                shownView.seatId === player.seatId &&
                player.seatId !== viewer
              }
              portrait={<SeatPortrait name={name} index={index} />}
            />
          );
        })}
        side={<Controls source={source} />}
      >
        {snapshot && shownView ? (
          <MatchTable
            // Nothing on a replayed table can be played.
            snapshot={{
              ...snapshot,
              decisions: [],
              turn: snapshot.turn && { ...snapshot.turn, prioritySeatIds: [] },
            }}
            view={shownView}
            seatNames={source.seatNames}
            faceOf={source.faceOf}
            clearBottom={dock.clearBottom}
            graphicsQuality={preferences.graphicsQuality}
            cameraAngle={preferences.cameraAngle}
            fastMode={preferences.spikeFastMode}
            roomRequest={roomRequest}
            onCard={(obj) => setInspectedCard(obj)}
            onCardInspect={(obj) => setInspectedCard(obj)}
            onPile={(zone, seatId) => setBrowsedPile({ seatId, zone })}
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
        object={inspectedCard}
        artUrl={inspectedCard ? source.faceOf(inspectedCard) : undefined}
        hasPriority={false}
        commandPending={false}
        onActivateAbility={noop}
        onClose={() => setInspectedCard(null)}
      />
      <FoldedStackBrowser
        open={pileCards !== null}
        title={pileCards?.title ?? ""}
        cards={pileCards?.cards ?? []}
        faceOf={source.faceOf}
        onSelectCard={(obj) => {
          setBrowsedPile(null);
          setInspectedCard(obj);
        }}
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
  source,
  onBack,
}: {
  source: ReplaySource;
  onBack: () => void;
}): ReactElement {
  if (source.status === "ready")
    return <ReadyReplay source={source} onBack={onBack} />;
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
      <EmptyState title="Replay unavailable" />
    </section>
  );
}
