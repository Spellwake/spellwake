import { useLayoutEffect, useRef, useState } from "react";
import { type TableOpening } from "@spellwake/application-contracts";
import { paintCosmeticDice2D, resolveDice3DSpec } from "@spellwake/game-scene";
import { ActionButton, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { formatBotName } from "../../lib/bot-names";
import { openingScores } from "../../match/opening-roll";
import * as s from "./opening.css";

function seatName(seat: TableOpening["seats"][number]) {
  return (
    seat.name ??
    (seat.aiTier ? formatBotName(seat.seatId, seat.aiTier) : "Player")
  );
}

function Die({ diceId, face }: { diceId: string; face: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const spec = resolveDice3DSpec(diceId);
  useLayoutEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (spec && context) paintCosmeticDice2D(context, 256, 256, spec, face);
  }, [spec, face]);
  if (!spec) return <span>{face}</span>;
  return (
    <canvas
      ref={canvas}
      width={256}
      height={256}
      className={s.die}
      role="img"
      aria-label={`Rolled ${face}`}
    />
  );
}

export function RollResults({
  opening,
  compact = false,
}: {
  opening: TableOpening;
  compact?: boolean;
}) {
  const scores = openingScores(opening);
  if (!scores) return null;
  return (
    <div
      className={s.results}
      data-compact={compact}
      aria-label="Opening rolls"
    >
      {opening.seats.map((seat) => {
        const rolls = scores.get(seat.seatId)!;
        return (
          <div
            key={seat.seatId}
            className={s.roll}
            data-winner={seat.seatId === opening.chooserSeatId}
          >
            <Die diceId={seat.diceId} face={rolls.at(-1)!} />
            <span>
              {seatName(seat)}
              {rolls.length > 1 && ` · ${rolls.join(" → ")}`}
              {compact && opening.firstSeatId === seat.seatId && " plays first"}
            </span>
          </div>
        );
      })}
    </div>
  );
}

export function OpeningChoice({
  opening,
  refresh,
}: {
  opening: TableOpening;
  refresh?: (() => void) | undefined;
}) {
  const { state, services } = useAccount();
  const [pending, setPending] = useState(false);
  const [decided, setDecided] = useState<string | null>(null);
  const chooser = opening.seats.find(
    (seat) => seat.seatId === opening.chooserSeatId,
  );
  const first = opening.seats.find(
    (seat) => seat.seatId === (opening.firstSeatId ?? decided),
  );
  const canChoose = opening.yourChoice && !first && !!refresh;
  const choose = async (firstSeatId: string) => {
    if (!canChoose || pending || !services || state.status !== "ready") return;
    setPending(true);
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
      } else setDecided(response.data.firstSeatId);
    } catch {
      toast.error("Couldn’t confirm the starting player.");
    } finally {
      setPending(false);
      refresh?.();
    }
  };
  return (
    <section className={s.presentation} aria-label="Starting player">
      <div className={s.focus}>
        <h2 className={s.title} role="status">
          {first
            ? `${seatName(first)} plays first`
            : canChoose
              ? "Who plays first?"
              : chooser && refresh
                ? `${seatName(chooser)} chooses who plays first`
                : "Opening roll"}
        </h2>
        <RollResults opening={opening} />
        {canChoose && (
          <div className={s.actions}>
            {opening.seats.map((seat) => {
              const self = seat.seatId === opening.chooserSeatId;
              return (
                <ActionButton
                  key={seat.seatId}
                  treatment="form"
                  emphasis={self ? "primary" : "neutral"}
                  disabled={pending}
                  onClick={() => void choose(seat.seatId)}
                >
                  {opening.seats.length === 2
                    ? self
                      ? "Play first"
                      : "Draw first"
                    : seatName(seat)}
                </ActionButton>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
