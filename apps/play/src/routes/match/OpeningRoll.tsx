import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { AnimatePresence, MotionConfig, motion as animated, useIsPresent } from "motion/react";
import type { TableOpening } from "@spellwake/application-contracts";
import type { OpeningGrip } from "@spellwake/game-scene";
import { DiceD20 } from "@spellwake/ui/icons";
import { ActionButton, toast, useAllowsControlMotion } from "@spellwake/ui";
import type { SeatBadgeDisplay } from "../../match/match-sources";
import { Portrait } from "../../account/Portrait";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { formatBotName } from "../../lib/bot-names";
import { openingDice, openingViewerIndex, type RolledSeat } from "../../match/opening-roll";
import { playMatchOneShot } from "../../match/match-audio";
import { tableMats } from "../../match/table-model";
import { useTableLineup } from "../../match/table-lineup";
import { TableSeatAvatar } from "../events/TableAvatar";
import type { TableRoom } from "./RequiredRoom";
import { useTableRenderer, type TableRenderer } from "./use-table-renderer";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { useOpeningLoad } from "./use-opening-load";
import { watchOpeningProgress } from "../../match/opening-load";
import * as s from "./opening.css";

function seatName(
  seat: TableOpening["seats"][number],
  seatNames?: ReadonlyMap<string, string>,
) {
  return (
    seatNames?.get(seat.seatId) ??
    seat.name ??
    (seat.aiTier ? formatBotName(seat.seatId, seat.aiTier) : "Player")
  );
}

function RollPanel({
  children,
  label,
  compact = false,
}: {
  children: ReactNode;
  label?: string;
  compact?: boolean;
}) {
  const present = useIsPresent();
  return (
    <animated.section
      aria-label={label}
      inert={!present}
      className={s.rollPanel}
      data-compact={compact || undefined}
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: 6 }}
    >
      <div className={compact ? s.rollPill : s.rollCard}>{children}</div>
    </animated.section>
  );
}

function OpeningChoice({
  badges,
  seatNames,
  opening,
  seats,
  refresh,
  onDecided,
}: {
  badges: ReadonlyMap<string, SeatBadgeDisplay> | undefined;
  seatNames?: ReadonlyMap<string, string> | undefined;
  opening: TableOpening;
  seats: readonly RolledSeat[];
  onDecided: (seatId: string) => void;
  refresh?: (() => void) | undefined;
}) {
  const { state, services } = useAccount();
  const lineup = useTableLineup();
  const [pending, setPending] = useState<string | null>(null);
  const chooser = opening.seats.find(
    (seat) => seat.seatId === opening.chooserSeatId,
  );
  const first = opening.seats.find(
    (seat) => seat.seatId === opening.firstSeatId,
  );
  const canChoose = opening.yourChoice && !first && !!refresh;
  const choices =
    seats.length === 2
      ? [...seats].sort(
          (a, b) =>
            Number(a.seat.seatId === opening.chooserSeatId) -
            Number(b.seat.seatId === opening.chooserSeatId),
        )
      : seats;
  function avatar(seat: TableOpening["seats"][number], diameter: number) {
    const badge = badges?.get(seat.seatId);
    if (badge?.portrait) return <Portrait {...badge} diameter={diameter} />;
    const index = opening.seats.findIndex(s => s.seatId === seat.seatId);
    const player = lineup?.seats.length === seats.length ? lineup.seats[index] : undefined;
    const accountId = seats[0]?.seat.seatId === seat.seatId && state.status === "ready"
      ? state.session.accountId
      : player?.controllerKind === "human" ? player.accountId : null;
    return <TableSeatAvatar accountId={accountId} isBot={!!seat.aiTier}
      aiTier={seat.aiTier} diameter={diameter} />;
  }
  const choose = async (firstSeatId: string) => {
    if (!canChoose || pending || !services || state.status !== "ready") return;
    setPending(firstSeatId);
    try {
      const { gameId } = opening;
      const token = await ownerBearer(services, state.session);
      const response = await services.api.gameOpeningChoice(token, gameId, {
        gameId,
        firstSeatId,
      });
      if (
        response.status !== "success" ||
        response.data.gameId !== gameId ||
        !response.data.firstSeatId
      ) {
        toast.error("Couldn’t confirm the starting player.");
      } else onDecided(response.data.firstSeatId);
    } catch {
      toast.error("Couldn’t confirm the starting player.");
    } finally {
      setPending(null);
      refresh?.();
    }
  };
  return (
    <RollPanel label="Starting player">
      <div className={s.rollFocus}>
        <h2 className={s.rollTitle} role="status">
          {first
            ? `${seatName(first, seatNames)} plays first`
            : canChoose
              ? "Who plays first?"
              : !refresh
                ? "Starting game"
                : chooser
                ? `${seatName(chooser, seatNames)} chooses who plays first`
                : "Opening roll"}
        </h2>
        {!opening.fromPreviousGame && (
          <div className={s.results} aria-label="Opening rolls">
            {seats.map(({ seat, faces }) => (
              <span
                key={seat.seatId}
                className={s.roll}
                data-winner={seat.seatId === opening.chooserSeatId}
              >
                {avatar(seat, 22)}
                <span>{seatName(seat, seatNames)}</span>
                <span className={s.rollScore}>{faces.join(" → ")}</span>
              </span>
            ))}
          </div>
        )}
        <div className={s.rollActions} data-pod={seats.length > 2}>
          {!canChoose && <span className={s.rollWait} role="status">Waiting for a choice…</span>}
          {canChoose &&
            choices.map(({ seat }) => {
              const self = seat.seatId === opening.chooserSeatId;
              return (
                <ActionButton
                  key={seat.seatId}
                  treatment="form"
                  emphasis={self ? "primary" : "neutral"}
                  title={seats.length > 2 ? seatName(seat, seatNames) : undefined}
                  className={s.rollChoiceBtn}
                  icon={seats.length > 2 ? avatar(seat, 22) : undefined}
                  pending={pending === seat.seatId}
                  disabled={!!pending}
                  onClick={() => void choose(seat.seatId)}
                >
                  {opening.seats.length === 2 ? (
                    self ? (
                      "Play first"
                    ) : (
                      "Draw first"
                    )
                  ) : (
                    <span className={s.choiceName}>{seatName(seat, seatNames)}</span>
                  )}
                </ActionButton>
              );
            })}
        </div>
      </div>
    </RollPanel>
  );
}

function RollPrompt({ scene, anchor, onThrow }: {
  anchor: OpeningGrip;
  scene: TableRenderer["scene"];
  onThrow: (vx?: number, vy?: number) => void;
}) {
  const grip = useRef<{
    id: number; x: number; y: number; startX: number; startY: number;
    at: number; vx: number; vy: number; dragging: boolean;
  } | null>(null);
  const [dragging, setDragging] = useState(false);
  const present = useIsPresent();
  useEffect(() => {
    if (dragging) return;
    // The opening decision has a server deadline. An unattended client
    // must still uncover that decision and admit the incoming game.
    const timer = window.setTimeout(() => onThrow(), 25000);
    return () => window.clearTimeout(timer);
  }, [dragging, onThrow]);
  return (
    <>
      <button
        type="button"
        className={s.grabDie}
        hidden={!present}
        style={{ top: `${anchor.y * 100}%`, left: `calc(50% + ${anchor.offset * 100}vmin)` }}
        aria-label="Throw your die"
        onPointerDown={e => {
          if (!e.isPrimary || e.button !== 0 || grip.current) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          grip.current = {
            id: e.pointerId, x: e.clientX, y: e.clientY, startX: e.clientX,
            startY: e.clientY, at: e.timeStamp, vx: 0, vy: 0, dragging: false,
          };
        }}
        onPointerMove={e => {
          const g = grip.current;
          if (!g || g.id !== e.pointerId) return;
          const dx = e.clientX - g.startX, dy = e.clientY - g.startY;
          if (!g.dragging && Math.hypot(dx, dy) < 4) return;
          const stage = e.currentTarget.parentElement!;
          // Smooth the last few samples so a tiny movement at release
          // doesn't erase the direction of a fast flick.
          const ms = Math.max(4, e.timeStamp - g.at);
          const dt = ms * stage.clientHeight / 1000;
          const weight = 1 - Math.exp(-ms / 32);
          g.vx += weight * ((e.clientX - g.x) / dt - g.vx);
          g.vy += weight * ((e.clientY - g.y) / dt - g.vy);
          g.x = e.clientX;
          g.y = e.clientY;
          g.at = e.timeStamp;
          g.dragging = true;
          setDragging(true);
          scene.openingGesture({
            kind: "drag",
            x: 0.5 + anchor.offset * Math.min(1, stage.clientHeight / stage.clientWidth) + dx / stage.clientWidth,
            y: anchor.y + dy / stage.clientHeight,
          });
        }}
        onPointerUp={e => {
          const g = grip.current;
          if (!g || g.id !== e.pointerId) return;
          grip.current = null;
          if (!g.dragging) return onThrow();
          // Pausing with the die in hand bleeds off the previous flick.
          const decay = Math.exp(-Math.max(0, e.timeStamp - g.at - 16) / 40);
          onThrow(g.vx * decay, g.vy * decay);
        }}
        onLostPointerCapture={e => {
          if (grip.current?.id !== e.pointerId) return;
          grip.current = null;
          setDragging(false);
          scene.openingGesture({ kind: "cancel" });
        }}
        onClick={(e) => {
          if (e.detail === 0) onThrow();
        }}
      />
      <RollPanel compact>
        <div className={s.rollPromptRow}>
          <span key={dragging ? "release" : "grab"} className={s.throwHint}>
            {dragging ? "Release to throw" : "Drag or click your die"}
          </span>
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            icon={<DiceD20 size={15} />}
            onClick={() => onThrow()}
          >
            Roll
          </ActionButton>
        </div>
      </RollPanel>
    </>
  );
}

/** Keep one renderer through preparation, the roll, admission and opening hand. */
export function OpeningTable({
  room,
  seatNames,
  seatBadges: badges,
  opening,
  viewerSeatId,
  title,
  structure,
  refresh,
  onCanceled,
  onBack,
  children,
}: {
  room: TableRoom;
  seatNames?: ReadonlyMap<string, string> | undefined;
  seatBadges?: ReadonlyMap<string, SeatBadgeDisplay> | undefined;
  opening: TableOpening;
  viewerSeatId?: string | undefined;
  title?: string | undefined;
  structure?: string | undefined;
  refresh?: (() => void) | undefined;
  onCanceled: (gameId: string) => void;
  onBack: () => void;
  children:
    | ((
        renderer: TableRenderer,
        ready: (value: boolean) => void,
        arrived: boolean,
        dealing: boolean,
      ) => ReactElement)
    | null;
}) {
  const lineup = useTableLineup();
  const [arrival, setArrival] = useState(opening);
  // Pin the first real roll for this game, even if admission follows immediately.
  if (arrival.preparing && !opening.preparing) setArrival(opening);
  const [viewerIndex, setViewerIndex] = useState(() =>
    openingViewerIndex(arrival, viewerSeatId,
      lineup?.seats.findIndex(player => player.accountId === lineup.viewer) ?? -1),
  );
  const seats = useMemo(() => openingDice(arrival, viewerIndex), [arrival, viewerIndex]);
  const { services } = useAccount();
  const [anchor, setAnchor] = useState<OpeningGrip>();
  const [released, setReleased] = useState(false);
  const [dealing, setDealing] = useState(false);
  const [waitingForRoll, setWaitingForRoll] = useState(false);
  const [peerCount, setPeerCount] = useState(0);
  const waiting = !!anchor && !released;
  const [settled, setSettled] = useState(false);
  const [shown, setShown] = useState(false);
  const [boardReady, setBoardReady] = useState(false);
  const [decided, setDecided] = useState<string | null>(null);
  const firstSeatId = opening.firstSeatId ?? decided;
  const [revealed, setRevealed] = useState(false);
  const clearing = useRef(false);
  const motion = useAllowsControlMotion();
  const roll = !opening.fromPreviousGame;
  const { request, preferences, onFailure } = room;
  const { spikeFastMode, graphicsQuality, cameraAngle } = preferences;
  const effectsVolume = (preferences.master * preferences.effects) / 10000;
  const effectsVolumeRef = useRef(effectsVolume);
  effectsVolumeRef.current = effectsVolume;
  const playDieCue = useCallback(() => {
    playMatchOneShot({ kind: "dice-roll" }, effectsVolumeRef.current);
  }, []);
  const load = useOpeningLoad(opening, !children, motion && !spikeFastMode, refresh, onCanceled);
  const { setLoaded, released: showTable } = load;
  useEffect(() => {
    if (children || !opening.preparing) return;
    return watchOpeningProgress(load.progress, () =>
      onFailure(new Error("Opening room stopped loading")),
    );
  }, [children, opening.gameId, opening.preparing, load.progress, onFailure]);
  const { host, renderer } = useTableRenderer({}, onFailure, {
    onLoadProgress: load.setFraction,
  });
  const scene = renderer?.scene;
  // A multiplayer reservation can precede the seat query. Pin the local
  // die as soon as either the query or the load report identifies it.
  const localSeat = load.status?.viewer ?? viewerSeatId;
  useLayoutEffect(() => {
    if (showTable || viewerIndex >= 0 || !localSeat) return;
    const index = arrival.seats.findIndex(seat => seat.seatId === localSeat);
    if (index >= 0) setViewerIndex(index);
  }, [arrival, localSeat, viewerIndex, showTable]);
  const chooserIsAi = Boolean(
    arrival.seats.find((s) => s.seatId === arrival.chooserSeatId)?.aiTier,
  );
  const [canThrow] = useState(
    () => roll && (!opening.firstSeatId || chooserIsAi) && (!children || chooserIsAi),
  );
  const interactive = canThrow && viewerIndex >= 0;
  const toss = useCallback((vx = 0, vy = 0) => {
    if (scene?.openingGesture({ kind: "throw", vx, vy })) {
      setReleased(true);
      playDieCue();
    }
  }, [scene, playDieCue]);
  useEffect(() => {
    if (
      waiting &&
      (spikeFastMode || (!chooserIsAi && (children || opening.firstSeatId)))
    ) {
      toss();
    }
  }, [waiting, children, opening.firstSeatId, chooserIsAi, spikeFastMode, toss]);
  const syncThrow = services?.openingThrow;
  const admitted = !chooserIsAi && (!!children || !!opening.firstSeatId);
  const releasePeer = useCallback((index: number) => {
    if (scene?.openingGesture({ kind: "peer", index })) {
      setPeerCount(count => count + 1);
      playDieCue();
    }
  }, [scene, playDieCue]);
  // The first toss belongs to its seat. Poll only during the short opening
  // window. Missing signals, older clients and bots cannot stall admission.
  useEffect(() => {
    if (!scene || !anchor || settled) return;
    if (waiting && !admitted && !spikeFastMode) return;
    const timers = seats.slice(1).map(({ seat }, i) => {
      const delay = admitted || spikeFastMode ? 0 : seat.aiTier ? 280 + i * 260 : 10000;
      return window.setTimeout(() => releasePeer(i + 1), delay);
    });
    return () => timers.forEach(id => window.clearTimeout(id));
  }, [scene, anchor, settled, waiting, seats, admitted, spikeFastMode, releasePeer]);
  useEffect(() => {
    if (!scene || !anchor || !syncThrow || admitted || settled) return;
    const controller = new AbortController();
    const { signal } = controller;
    const peers = seats.slice(1).filter(s => !s.seat.aiTier);
    let timer: number | undefined;
    let publish = released;
    const check = async () => {
      const data = await syncThrow(opening.gameId, publish, signal).catch(() => null);
      if (signal.aborted || !data || data.viewer !== seats[0]?.seat.seatId) return;
      publish = false;
      for (const [index, { seat }] of seats.entries()) {
        if (!data.thrown.includes(seat.seatId)) continue;
        if (index === 0 && !released) toss();
        if (index > 0) releasePeer(index);
      }
      if (peers.some(({ seat }) => !data.thrown.includes(seat.seatId))) {
        timer = window.setTimeout(() => void check(), 480);
      }
    };
    void check();
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, [scene, anchor, admitted, released, seats, opening.gameId, syncThrow, toss, settled, releasePeer]);
  useEffect(() => {
    if (!released || settled) return;
    const timer = window.setTimeout(() => setWaitingForRoll(true), 1500);
    return () => window.clearTimeout(timer);
  }, [released, settled]);
  // A late live layout can take several frames to build. Do not start it
  // mid-throw, when the dice need an uninterrupted frame budget.
  const live = !!children && settled;
  const framing = settled && (roll ? shown : true);
  const viewer = seats[0]?.seat.seatId;
  const [seatIds] = useState(() => opening.seats.map((s) => s.seatId));
  const arrived = live && boardReady && revealed;
  useLayoutEffect(() => {
    const node = host.current;
    if (!node || !scene || live) return;
    const measure = () => {
      const { clientWidth: width, clientHeight: height } = node;
      if (width && height)
        scene.update({
          stage: { width, height },
          ...(framing && viewer ? {
            ...tableMats(seatIds, viewer, { width, height }),
            focusedSeatId: viewer,
            openingFrame: true,
          } : {}),
          cards: [],
          hoveredKey: null,
          tilted: true,
          reducedMotion: !motion,
          fastMode: spikeFastMode,
          seatCount: seats.length,
          graphicsQuality,
          cameraAngle,
        });
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    return () => resize.disconnect();
  }, [
    host,
    scene,
    live,
    seats,
    framing,
    viewer,
    seatIds,
    motion,
    spikeFastMode,
    graphicsQuality,
    cameraAngle,
  ]);
  useLayoutEffect(() => {
    if (!scene || !renderer || clearing.current) return;
    let disposed = false;
    try {
      void renderer
        .load(request)
        .then((result) => {
          if (disposed) return;
          if (result.status === "fail") onFailure(result.reason);
          else setLoaded(true);
        })
        .catch((error) => {
          if (!disposed) onFailure(error);
        });
    } catch (error) {
      onFailure(error);
    }
    return () => {
      disposed = true;
      scene.setOpeningRoll(null);
    };
  }, [scene, renderer, request, onFailure, setLoaded]);
  // Stage the dice and lock the opening camera while MatchLoadingScreen still
  // covers the canvas so the empty main table never flashes before the roll.
  useLayoutEffect(() => {
    if (arrival.preparing || !scene || clearing.current || !roll) return;
    if (!seats.length) {
      onFailure(new Error("Invalid opening rolls"));
      return;
    }
    scene.setOpeningRoll(seats);
  }, [arrival.preparing, scene, seats, roll, onFailure]);
  useLayoutEffect(() => {
    if (!showTable || arrival.preparing || !scene || clearing.current) return;
    if (!seats.length) {
      onFailure(new Error("Invalid opening rolls"));
      return;
    }
    if (!roll) {
      setSettled(true);
      return;
    }
    scene.setOpeningRoll(seats, () => setSettled(true), interactive ? setAnchor : undefined);
    if (!interactive) playDieCue();
  }, [showTable, arrival.preparing, scene, seats, roll, interactive, onFailure, playDieCue]);
  useEffect(() => {
    if (!settled || !roll) return;
    const timer = window.setTimeout(
      () => setShown(true),
      spikeFastMode ? 90 : 320,
    );
    return () => window.clearTimeout(timer);
  }, [settled, spikeFastMode, roll]);
  useEffect(() => {
    // Keep the dice in view until the real board can take over, so there
    // is no intermediate empty table or second loading screen.
    if (!scene || !settled || (roll && !shown) || clearing.current) return;
    if (!live || !boardReady) return;
    clearing.current = true;
    if (roll) scene.setOpeningRoll(null, () => setRevealed(true), undefined, () => setDealing(true));
    else setRevealed(true);
  }, [scene, shown, settled, live, boardReady, roll]);
  return (
    <>
      <MatchLoadingScreen
        ready={showTable}
        onLeave={onBack}
        leaveLabel="Back"
        opening={opening}
        title={title}
        structure={structure}
        {...(seatNames ? { seatNames } : {})}
        seatBadges={badges}
        viewerSeatId={localSeat ?? opening.seats[viewerIndex]?.seatId}
        viewerProgress={load.progress}
        seatLoadProgress={load.status?.progress}
        {...(load.retrying ? { subtitle: "Reconnecting…" } : {})}
      />
      {live && renderer ? (
        <div className={arrived ? s.liveTable : s.concealHud}>
          {children(renderer, setBoardReady, arrived, dealing)}
        </div>
      ) : (
        <div ref={host} className={s.rollStage} aria-hidden="true" />
      )}
      {!arrived && (
        <div className={s.rollStage} data-opening-table="" data-motion={motion && !spikeFastMode}>
          <MotionConfig transition={{ duration: motion && !spikeFastMode ? 0.15 : 0 }}>
            <AnimatePresence>
              {waiting && scene && !spikeFastMode && (
                <RollPrompt key="roll" anchor={anchor} scene={scene} onThrow={toss} />
              )}
              {waitingForRoll && peerCount < seats.length - 1 && !settled && (
                <RollPanel key="waiting" compact>
                  <span className={s.throwHint} role="status">
                    Waiting for the other {seats.length === 2 ? "roll" : "rolls"}…
                  </span>
                </RollPanel>
              )}
              {settled && !firstSeatId && !live && !!refresh && (
                <OpeningChoice
                  key="choice"
                  badges={badges}
                  seatNames={seatNames}
                  opening={opening}
                  seats={seats}
                  refresh={refresh}
                  onDecided={setDecided}
                />
              )}
              {settled && Boolean(firstSeatId) && !live && (
                <RollPanel key="starting" label="Starting game" compact>
                  <span className={s.throwHint} role="status">
                    Starting game…
                  </span>
                </RollPanel>
              )}
            </AnimatePresence>
          </MotionConfig>
        </div>
      )}
    </>
  );
}
