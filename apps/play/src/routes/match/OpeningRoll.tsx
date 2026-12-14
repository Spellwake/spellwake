import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import type { TableOpening } from "@spellwake/application-contracts";
import { ActionButton, toast, useAllowsControlMotion } from "@spellwake/ui";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { formatBotName } from "../../lib/bot-names";
import { openingDice, type RolledSeat } from "../../match/opening-roll";
import { tableMats } from "../../match/table-model";
import { useTableLineup } from "../../match/table-lineup";
import { TableSeatAvatar } from "../events/TableAvatar";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import type { TableRoom } from "./RequiredRoom";
import { useTableRenderer, type TableRenderer } from "./use-table-renderer";
import * as s from "./opening.css";
import * as progress from "./match-progress.css";

function seatName(seat: TableOpening["seats"][number]) {
  return (
    seat.name ??
    (seat.aiTier ? formatBotName(seat.seatId, seat.aiTier) : "Player")
  );
}

function OpeningChoice({
  opening,
  seats,
  refresh,
  onDecided,
}: {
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
    <section className={s.rollPanel} aria-label="Starting player">
      <div className={s.rollFocus}>
        <h2 className={s.title} role="status">
          {first
            ? `${seatName(first)} plays first`
            : canChoose
              ? "Who plays first?"
              : !refresh
                ? "Starting game"
                : chooser
                ? `${seatName(chooser)} chooses who plays first`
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
                {seatName(seat)} · {faces.join(" → ")}
              </span>
            ))}
          </div>
        )}
        <div className={s.rollActions} data-pod={seats.length > 2}>
          {!canChoose && (
            <span className={s.rollWait} role="status">
              <SpellwakeLogo active mode="loader" className={s.waitLogo} />
              {first || !refresh ? "Preparing opening hands…" : "Waiting for a choice…"}
            </span>
          )}
          {canChoose &&
            choices.map(({ seat }) => {
              const self = seat.seatId === opening.chooserSeatId;
              const index = opening.seats.findIndex(
                (entry) => entry.seatId === seat.seatId,
              );
              const participant =
                lineup?.seats.length === seats.length
                  ? lineup.seats[index]
                  : null;
              const accountId =
                self && state.status === "ready"
                  ? state.session.accountId
                  : participant?.controllerKind === "human"
                    ? participant.accountId
                    : null;
              return (
                <ActionButton
                  key={seat.seatId}
                  title={seats.length > 2 ? seatName(seat) : undefined}
                  className={self ? progress.next : progress.other}
                  icon={
                    seats.length > 2 && (seat.aiTier || accountId) ? (
                      <TableSeatAvatar
                        accountId={seat.aiTier ? null : (accountId ?? null)}
                        isBot={!!seat.aiTier}
                        aiTier={seat.aiTier}
                        diameter={36}
                      />
                    ) : undefined
                  }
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
                    <span className={s.choiceName}>{seatName(seat)}</span>
                  )}
                </ActionButton>
              );
            })}
        </div>
      </div>
    </section>
  );
}

/** The game has a room and committed rolls before it has a playable context.
 * Keep the same renderer through the roll, server admission and opening hand. */
export function OpeningTable({
  room,
  opening,
  refresh,
  children,
}: {
  room: TableRoom;
  opening: TableOpening;
  refresh?: (() => void) | undefined;
  children:
    | ((
        renderer: TableRenderer,
        ready: (value: boolean) => void,
        arrived: boolean,
      ) => ReactElement)
    | null;
}) {
  const lineup = useTableLineup();
  const [seats] = useState(() =>
    openingDice(
      opening,
      lineup?.seats.findIndex((player) => player.accountId === lineup.viewer) ??
        (opening.yourChoice
          ? opening.seats.findIndex((s) => s.seatId === opening.chooserSeatId)
          : 0),
    ),
  );
  const [ready, setReady] = useState(false);
  const [settled, setSettled] = useState(false);
  const [shown, setShown] = useState(false);
  const [boardReady, setBoardReady] = useState(false);
  const [decided, setDecided] = useState<string | null>(null);
  const firstSeatId = opening.firstSeatId ?? decided;
  const [revealed, setRevealed] = useState(false);
  const clearing = useRef(false);
  const [progress, setProgress] = useState(0);
  const motion = useAllowsControlMotion();
  const roll = !opening.fromPreviousGame;
  const { request, preferences, onFailure } = room;
  const { spikeFastMode, graphicsQuality, cameraAngle } = preferences;
  const { host, renderer } = useTableRenderer({}, onFailure, {
    onLoadProgress: setProgress,
  });
  const scene = renderer?.scene;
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
      if (!seats.length) throw new Error("Invalid opening rolls");
      if (roll) scene.setOpeningRoll(seats);
      void renderer
        .load(request)
        .then((result) => {
          if (disposed) return;
          if (result.status === "fail") onFailure(result.reason);
          else {
            setReady(true);
            if (roll) scene.setOpeningRoll(seats, () => setSettled(true));
            else setSettled(true);
          }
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
  }, [scene, renderer, request, onFailure, seats, roll]);
  useEffect(() => {
    if (!settled || !roll) return;
    const timer = window.setTimeout(
      () => setShown(true),
      spikeFastMode ? 260 : 950,
    );
    return () => window.clearTimeout(timer);
  }, [settled, spikeFastMode, roll]);
  useEffect(() => {
    // The first game view may arrive well after the play/draw decision.
    // Move off the dice as soon as admission begins, independently of the
    // deal. Only the live board can unlock the opening hand.
    if (!scene || !settled || (roll && !shown) || clearing.current) return;
    if (live ? !boardReady : !firstSeatId && refresh) return;
    clearing.current = true;
    if (roll) scene.setOpeningRoll(null, () => setRevealed(true));
    else setRevealed(true);
  }, [scene, shown, settled, firstSeatId, refresh, live, boardReady, roll]);
  return (
    <>
      {live && renderer ? (
        <div className={arrived ? s.liveTable : s.concealHud}>
          {children(renderer, setBoardReady, arrived)}
        </div>
      ) : (
        <div ref={host} className={s.rollStage} aria-hidden="true" />
      )}
      {!arrived && (
        <div className={s.rollStage} data-opening-table="">
          <MatchLoadingScreen ready={ready} viewerLoadProgress={progress} />
          {settled && (
            <OpeningChoice
              opening={firstSeatId ? { ...opening, firstSeatId } : opening}
              seats={seats}
              refresh={refresh}
              onDecided={setDecided}
            />
          )}
        </div>
      )}
    </>
  );
}
