import type { ReactElement } from "react";
import {
  Bolt,
  CircleDot,
  Radiation,
  Skull,
  Sparkles,
  Ticket,
} from "@spellwake/ui/icons";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { Portrait } from "../../account/Portrait";
import {
  collectPlayerCounters,
  type DisplaySeatCounter,
} from "../../match/seat-counters";
import type { TableView } from "../../match/table-model";
import type { SeatMark } from "./combat";
import type { MatchSeatBadge } from "./MatchLoadingScreen";
import { SeatPortrait } from "./SeatPortrait";
import * as s from "./match-hud.css";

const MANA_SYMBOL_CODE: Readonly<Record<string, string>> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
  colourless: "C",
};

const MANA_LABEL: Readonly<Record<string, string>> = {
  white: "White mana",
  blue: "Blue mana",
  black: "Black mana",
  red: "Red mana",
  green: "Green mana",
  colourless: "Colorless mana",
};

function isPositiveAmount(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed || trimmed === "0") return false;
  try {
    return BigInt(trimmed) > 0n;
  } catch {
    return Number(trimmed) > 0;
  }
}

/**
 * Dynamic rounded-square table layout icon matching the exact player count (2p–6p).
 */
function OverviewGridIcon({ seatCount }: { seatCount: number }): ReactElement {
  const count = Math.max(2, Math.min(6, seatCount));
  let rects: readonly { x: number; y: number; w: number; h: number }[];
  if (count === 2) {
    rects = [
      { x: 5, y: 2.5, w: 10, h: 6 },
      { x: 5, y: 11.5, w: 10, h: 6 },
    ];
  } else if (count === 3) {
    rects = [
      { x: 2.5, y: 3, w: 6.2, h: 5.5 },
      { x: 11.3, y: 3, w: 6.2, h: 5.5 },
      { x: 6.9, y: 11.5, w: 6.2, h: 5.5 },
    ];
  } else if (count === 4) {
    rects = [
      { x: 2.5, y: 2.5, w: 6.2, h: 6.2 },
      { x: 11.3, y: 2.5, w: 6.2, h: 6.2 },
      { x: 2.5, y: 11.3, w: 6.2, h: 6.2 },
      { x: 11.3, y: 11.3, w: 6.2, h: 6.2 },
    ];
  } else if (count === 5) {
    rects = [
      { x: 1.8, y: 3, w: 4.5, h: 5.5 },
      { x: 7.75, y: 3, w: 4.5, h: 5.5 },
      { x: 13.7, y: 3, w: 4.5, h: 5.5 },
      { x: 4.4, y: 11.5, w: 4.5, h: 5.5 },
      { x: 11.1, y: 11.5, w: 4.5, h: 5.5 },
    ];
  } else {
    rects = [
      { x: 1.8, y: 3, w: 4.5, h: 5.5 },
      { x: 7.75, y: 3, w: 4.5, h: 5.5 },
      { x: 13.7, y: 3, w: 4.5, h: 5.5 },
      { x: 1.8, y: 11.5, w: 4.5, h: 5.5 },
      { x: 7.75, y: 11.5, w: 4.5, h: 5.5 },
      { x: 13.7, y: 11.5, w: 4.5, h: 5.5 },
    ];
  }

  return (
    <svg
      width={18}
      height={18}
      viewBox="0 0 20 20"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      aria-hidden="true"
    >
      {rects.map((r, idx) => (
        <rect key={idx} x={r.x} y={r.y} width={r.w} height={r.h} rx={1.6} />
      ))}
    </svg>
  );
}

function SeatCounterIcon({
  counter,
}: {
  counter: DisplaySeatCounter;
}): ReactElement {
  const size = 10;
  switch (counter.tone) {
    case "poison":
      return <Skull size={size} aria-hidden="true" />;
    case "experience":
      return <Sparkles size={size} aria-hidden="true" />;
    case "energy":
      return <Bolt size={size} aria-hidden="true" />;
    case "rad":
      return <Radiation size={size} aria-hidden="true" />;
    default:
      if (counter.key.includes("ticket")) {
        return <Ticket size={size} aria-hidden="true" />;
      }
      return <CircleDot size={size} aria-hidden="true" />;
  }
}

export interface MatchSeatBarProps {
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  tableView: TableView;
  seatMarks?: ReadonlyMap<string, SeatMark> | undefined;
  gameEnded?: boolean;
  onToggleOverview: () => void;
  onActivateSeat: (seatId: string) => void;
}

/**
 * Top-center match seat bar:
 * - Strictly horizontally centered player plaques (2p–6p) connected by a bounded 2px line
 * - Overview toggle hangs cleanly to the left of the plaques (excluded from centering math)
 * - Active turn plaque gets a gold outline + centered top golden diamond pip
 * - Player counters and floating mana stack vertically along the right edge of each plaque
 */
export function MatchSeatBar({
  snapshot,
  seatNames,
  seatBadges,
  tableView,
  seatMarks,
  gameEnded = false,
  onToggleOverview,
  onActivateSeat,
}: MatchSeatBarProps): ReactElement {
  const podSize = snapshot.players.length;
  const overviewActive = tableView.kind === "overview";
  const portraitDiameter = podSize >= 6 ? 32 : 36;

  return (
    <div className={s.seatBarAnchor}>
      <button
        type="button"
        className={s.overviewBtn}
        aria-label={
          overviewActive ? "Return to your board" : "View the whole table"
        }
        aria-pressed={overviewActive}
        title={overviewActive ? "Return to your board" : "Table Overview"}
        onClick={onToggleOverview}
      >
        <OverviewGridIcon seatCount={podSize} />
      </button>

      <div className={s.seatRow} data-pod-size={podSize}>
        {snapshot.players.map((player, seatIndex) => {
          const name = seatNames.get(player.seatId) ?? "";
          const out = player.eliminated;
          const isViewer = player.seatId === snapshot.viewerSeatId;
          const takingTurn =
            !gameEnded &&
            !out &&
            (snapshot.turn?.activeSeatIds.includes(player.seatId) ?? false);
          const viewingOpponent =
            tableView.kind === "seat" &&
            tableView.seatId === player.seatId &&
            !isViewer;
          const recipient = seatMarks?.get(player.seatId);
          const counters = out ? [] : collectPlayerCounters(player);
          const floatingMana = out
            ? []
            : player.manaPool.filter((entry) => isPositiveAmount(entry.amount));
          const hasChips = counters.length > 0 || floatingMana.length > 0;
          const badge = seatBadges?.get(player.seatId);

          const isTargetCandidate =
            recipient === "target" || recipient === "offered";
          const isTargetLocked =
            recipient === "assigned" || recipient === "marked";
          const seatSubject = isViewer ? "yourself" : name || "player";
          const actionLabel = isTargetCandidate
            ? `Target ${seatSubject}`
            : isTargetLocked
              ? `Targeted ${seatSubject}`
              : isViewer
                ? "View your board"
                : name
                  ? `View ${name}’s board`
                  : "View board";

          const summaryParts: string[] = [];
          for (const c of counters) summaryParts.push(`${c.count} ${c.label}`);
          for (const m of floatingMana) {
            summaryParts.push(`${m.amount} ${MANA_LABEL[m.color] ?? m.color}`);
          }
          const resourceSummary =
            summaryParts.length > 0 ? `, ${summaryParts.join(", ")}` : "";

          return (
            <span
              key={player.seatId}
              className={s.seatAnchor}
              data-anchor={`seat:${player.seatId}`}
              data-has-chips={hasChips ? "true" : undefined}
              data-out={out || undefined}
              data-recipient={recipient}
            >
              <button
                type="button"
                className={s.seatCard}
                data-active-turn={takingTurn ? "true" : undefined}
                data-viewing={viewingOpponent ? "true" : undefined}
                data-out={out ? "true" : undefined}
                data-recipient={recipient}
                disabled={out && !isTargetCandidate && !isTargetLocked}
                aria-label={
                  out
                    ? `${name || "Player"}, ${isViewer ? "conceded" : "eliminated"}`
                    : `${actionLabel}, ${player.life} life${takingTurn ? ", active turn" : ""}${resourceSummary}`
                }
                aria-current={takingTurn ? "true" : undefined}
                onClick={() => onActivateSeat(player.seatId)}
              >
                {takingTurn && (
                  <span className={s.activeTurnDiamond} aria-hidden="true" />
                )}

                <span className={s.seatSealWrap}>
                  {badge ? (
                    <Portrait
                      portrait={badge.portrait}
                      sealId={badge.sealId}
                      diameter={portraitDiameter}
                    />
                  ) : (
                    <SeatPortrait name={name} index={seatIndex} />
                  )}
                </span>

                <span className={s.seatName}>{name || "Player"}</span>

                <span className={s.seatLife}>
                  {out ? (isViewer ? "Conceded" : "Out") : player.life}
                </span>
              </button>

              {hasChips && (
                <span
                  className={s.seatRightChips}
                  aria-hidden="true"
                >
                  {counters.map((counter) => (
                    <span
                      key={`ctr:${counter.key}`}
                      className={s.seatMicroChip}
                      title={`${counter.count} ${counter.label}`}
                    >
                      <span
                        className={s.seatMicroIcon}
                        data-tone={counter.tone}
                      >
                        <SeatCounterIcon counter={counter} />
                      </span>
                      <span>{counter.count}</span>
                    </span>
                  ))}
                  {floatingMana.map((mana) => {
                    const code = MANA_SYMBOL_CODE[mana.color] ?? "C";
                    const label = MANA_LABEL[mana.color] ?? mana.color;
                    return (
                      <span
                        key={`mana:${mana.color}`}
                        className={s.seatMicroChip}
                        title={`${mana.amount} ${label}`}
                      >
                        <img
                          className={s.seatManaImg}
                          src={`/mana-symbols/${code}.svg`}
                          alt=""
                          aria-hidden="true"
                        />
                        <span>{mana.amount}</span>
                      </span>
                    );
                  })}
                </span>
              )}
            </span>
          );
        })}
      </div>
    </div>
  );
}
