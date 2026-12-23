import { useLayoutEffect, useRef, type ReactElement } from "react";
import { useSeatPreview } from "./use-seat-preview";
import { AnimatePresence, motion } from "motion/react";
import { CardIcon } from "../../components/CardIcon";
import { CommanderDamageIcon } from "./CommanderDamageIcon";
import { Tooltip, useAllowsControlMotion } from "@spellwake/ui";
import { controlMotion } from "@spellwake/ui/motion";
import {
  Bolt,
  CircleDot,
  Crown,
  Eye,
  Gauge,
  Hourglass,
  Lock,
  MoonStars,
  Skull,
  Sparkles,
  Sun,
  Ticket,
} from "@spellwake/ui/icons";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { revealedPiles, type BrowsedPile } from "../../match/browsed-pile";
import { Portrait } from "../../account/Portrait";
import {
  collectSeatResources,
  publicSeatRole,
  type SeatResources,
  type DisplaySeatCounter,
} from "../../match/seat-counters";
import type { TableView } from "../../match/table-model";
import type { SeatMark } from "./combat";
import type { MatchSeatBadge } from "./MatchLoadingScreen";
import { SeatPortrait } from "./SeatPortrait";
import * as s from "./match-hud.css";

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
  const size = 14;
  switch (counter.key) {
    case "monarch": return <Crown size={size} aria-hidden="true" />;
    case "city-blessing": return <Sun size={size} aria-hidden="true" />;
    case "speed": return <Gauge size={size} aria-hidden="true" />;
    case "phased-out": return <Hourglass size={size} aria-hidden="true" />;
  }
  switch (counter.tone) {
    case "poison":
      return <Skull size={size} aria-hidden="true" />;
    case "experience":
      return <Sparkles size={size} aria-hidden="true" />;
    case "energy":
      return <Bolt size={size} aria-hidden="true" />;
    case "rad":
      return <CardIcon name="rad" size={size} />;
    case "commander":
    case "commander-danger":
      return <CommanderDamageIcon direction={counter.direction} size={size} />;
    default:
      if (counter.key.includes("ticket")) {
        return <Ticket size={size} aria-hidden="true" />;
      }
      return <CircleDot size={size} aria-hidden="true" />;
  }
}

// Release the reveal mask once open. It would otherwise cut the glass to its
// destination width on the very first frame of a contraction.
const reveal = {
  opacity: 1,
  clipPath: "inset(0 0 0% 0)",
  transitionEnd: { clipPath: "none" },
};
const tucked = { opacity: 0, clipPath: "inset(0 0 100% 0)" };
const settle = { duration: controlMotion.settle, ease: controlMotion.ease };
const retract = { duration: controlMotion.feedback, ease: controlMotion.ease };
// Let the edge clear the incoming symbols and divider before they fade in.
const revealItem = {
  ...retract,
  delay: controlMotion.settle - controlMotion.feedback,
};
const instant = { duration: 0 };

/** Only the glass resizes. Each keyed symbol and amount travel together at their natural size. */
function ResourceStrip({
  commanderDamage,
  counters,
  mana,
  seatId,
  reveals,
  onOpenPile,
}: SeatResources & {
  seatId: string;
  reveals: ReturnType<typeof revealedPiles>;
  onOpenPile: (pile: BrowsedPile) => void;
}): ReactElement {
  const reduced = !useAllowsControlMotion();
  const hasTop = commanderDamage.length > 0 || counters.length > 0 || reveals.length > 0;
  const count = commanderDamage.length + counters.length + mana.length + reveals.length;
  const dense = count > 4;
  const transition = reduced ? instant : settle;
  const movement = {
    layout: reduced ? false : ("position" as const),
    initial: reduced ? false : { opacity: 0, y: -3 },
    animate: { opacity: 1, y: 0 },
    transition: reduced ? instant : { ...settle, opacity: revealItem },
  };
  return (
    <AnimatePresence>
      {count > 0 && (
        <motion.span
          key="resources"
          className={s.seatResources}
          data-dense={dense || undefined}
          initial={reduced ? false : tucked}
          animate={reveal}
          exit={{
            opacity: 0,
            clipPath: [reveal.clipPath, tucked.clipPath],
            transition: reduced ? instant : retract,
          }}
          transition={transition}
        >
          <motion.span
            className={s.resourceGlass}
            layout={!reduced}
            transition={transition}
          />
          {hasTop && (
            <span key="status" className={s.resourceRow}>
              {commanderDamage.length > 0 && (
                <span key="commander" className={s.resourceGroup}>
                  {commanderDamage.map((entry) => (
                    <motion.span
                      {...movement}
                      key={entry.key}
                      className={s.seatMicroChip}
                    >
                      <Tooltip placement="bottom" className={s.seatResourceButton}
                        text={entry.detail ?? `${entry.count} ${entry.label}`}
                        aria-label={entry.detail ?? entry.label}>
                        <span className={s.seatMicroIcon} data-tone={entry.tone}>
                          <SeatCounterIcon counter={entry} />
                        </span>
                        {entry.count}
                      </Tooltip>
                    </motion.span>
                  ))}
                </span>
              )}
              {commanderDamage.length > 0 && (counters.length > 0 || reveals.length > 0) && (
                <motion.span
                  key="cmd-divider"
                  className={s.resourceSlitDivider}
                  initial={reduced ? false : { opacity: 0 }}
                  animate={{ opacity: 1 }}
                  transition={reduced ? instant : revealItem}
                />
              )}
              {(counters.length > 0 || reveals.length > 0) && (
                <span key="counters" className={s.resourceGroup}>
                  {counters.map((counter) => (
                    <motion.span {...movement} key={counter.key} className={s.seatMicroChip}>
                      <Tooltip
                        placement="bottom"
                        className={s.seatResourceButton}
                        text={counter.detail ?? `${counter.count} ${counter.label}`}
                        aria-label={counter.label}
                      >
                        <span className={s.seatMicroIcon} data-tone={counter.tone}>
                          <SeatCounterIcon counter={counter} />
                        </span>
                        {counter.count}
                      </Tooltip>
                    </motion.span>
                  ))}
                  {reveals.map((pile) => (
                    <motion.span {...movement} key={pile.title} className={s.seatMicroChip}>
                      <Tooltip
                        placement="bottom"
                        className={s.seatResourceButton}
                        text={pile.title}
                        data-reveal={true}
                        aria-label={`${pile.title} · Show ${pile.cards.length} revealed ${pile.cards.length === 1 ? "card" : "cards"}`}
                        onClick={() => onOpenPile(pile)}
                      >
                        <Eye size={14} aria-hidden="true" />
                        {pile.cards.length}
                      </Tooltip>
                    </motion.span>
                  ))}
                </span>
              )}
            </span>
          )}
          {hasTop && mana.length > 0 && (
            <motion.span
              key={dense ? "horizontal" : "vertical"}
              className={s.resourceDivider}
              initial={reduced ? false : { opacity: 0 }}
              animate={{ opacity: 1 }}
              transition={reduced ? instant : revealItem}
            />
          )}
          {mana.length > 0 && (
            <span key="mana" className={s.resourceGroup}>
              {mana.map(({ symbol, count, label, detail, restricted }) => (
                <motion.span
                  {...movement}
                  key={symbol}
                  data-bar-mana={seatId}
                  data-mana-symbol={symbol}
                  className={s.seatMicroChip}
                  title={detail ? undefined : `${count} ${label}`}
                  aria-hidden={detail ? undefined : true}
                >
                  {detail ? (
                    <Tooltip text={detail} placement="bottom" className={s.seatResourceButton}
                      aria-label={`${count} ${label}`}>
                      <img className={s.seatManaImg} src={`/mana-symbols/${symbol}.svg`} alt="" />
                      {count}
                      {restricted ? <Lock size={11} aria-hidden="true" /> : <Sparkles size={11} aria-hidden="true" />}
                    </Tooltip>
                  ) : (
                    <>
                      <img className={s.seatManaImg} src={`/mana-symbols/${symbol}.svg`} alt="" />
                      {count}
                    </>
                  )}
                </motion.span>
              ))}
            </span>
          )}
        </motion.span>
      )}
    </AnimatePresence>
  );
}

export interface MatchSeatBarProps {
  onOpenPile: (pile: BrowsedPile) => void;
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  tableView: TableView;
  onPreview: (view: TableView | null) => void;
  previewDisabled: boolean;
  landing: string | null;
  seatMarks?: ReadonlyMap<string, SeatMark> | undefined;
  gameEnded?: boolean;
  spectating?: boolean;
  onToggleOverview: () => void;
  onActivateSeat: (seatId: string) => void;
}

/** Keep seats centered independently of Overview and their transient resources. */
export function MatchSeatBar({
  onOpenPile,
  snapshot,
  seatNames,
  seatBadges,
  tableView,
  onPreview,
  previewDisabled,
  landing,
  seatMarks,
  gameEnded = false,
  spectating = false,
  onToggleOverview,
  onActivateSeat,
}: MatchSeatBarProps): ReactElement {
  const seatPress = useSeatPreview(onPreview, previewDisabled);
  const podSize = snapshot.players.length;
  const overviewActive = tableView.kind === "overview";
  const dayNight = snapshot.turn?.dayNight;
  const cycle = dayNight === "day" ? "Day" : dayNight === "night" ? "Night" : undefined;
  const portraitDiameter = 54;
  const strip = useRef<HTMLDivElement>(null);
  const focusedSeat = tableView.kind === "seat" ? tableView.seatId : snapshot.turn?.activeSeatIds[0];
  const relativeSeatId =
    tableView.kind === "seat" ? tableView.seatId : snapshot.viewerSeatId;
  useLayoutEffect(() => {
    const row = strip.current;
    if (!row || !focusedSeat) return;
    const reveal = () => {
      if (row.scrollWidth <= row.clientWidth) return;
      const seat = Array.from(row.querySelectorAll<HTMLElement>("[data-camera-seat]"))
        .find(button => button.dataset.cameraSeat === focusedSeat);
      seat?.scrollIntoView({ block: "nearest", inline: "nearest" });
    };
    const resize = new ResizeObserver(reveal);
    resize.observe(row);
    reveal();
    return () => resize.disconnect();
  }, [focusedSeat, podSize]);

  return (
    <div className={s.seatBarAnchor}>
      <button
        type="button"
        className={s.overviewBtn}
        aria-label={overviewActive ? "Return to previous seat" : "View the whole table"}
        aria-description={cycle}
        title={cycle}
        aria-pressed={overviewActive}
        {...seatPress({ kind: "overview" }, onToggleOverview)}
      >
        <OverviewGridIcon seatCount={podSize} />
        {dayNight && (
          <span className={s.dayNight} data-cycle={dayNight} aria-hidden="true">
            {dayNight === "day" ? <Sun size={16} /> : <MoonStars size={16} />}
          </span>
        )}
      </button>

      <div className={s.seatScroller} ref={strip}>
        <div className={s.seatRow} data-pod-size={podSize}>
          {snapshot.players.map((player, seatIndex) => {
            const name = seatNames.get(player.seatId) ?? "";
            const role = publicSeatRole(player, snapshot.archenemy);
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
            const resources = collectSeatResources(
              player,
              snapshot.visibleObjects,
              relativeSeatId,
              seatNames,
              snapshot.players,
            );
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
                : isViewer && !spectating
                  ? "View your board"
                  : name
                    ? `View ${name}’s board`
                    : "View board";

            const summaryParts = [
              ...resources.commanderDamage.map(
                (entry) => entry.detail ?? `${entry.count} ${entry.label}`,
              ),
              ...resources.counters.map(
                (entry) => entry.detail ?? `${entry.count} ${entry.label}`,
              ),
              ...resources.mana.map(({ count, label, detail }) => detail ?? `${count} ${label}`),
            ];
            const resourceSummary =
              summaryParts.length > 0 ? `, ${summaryParts.join(", ")}` : "";

            return (
              <span
                key={player.seatId}
                className={s.seatAnchor}
                data-anchor={`seat:${player.seatId}`}
                data-out={out || undefined}
                data-recipient={recipient}
              >
                <button
                  type="button"
                  className={s.seatCard}
                  data-active-turn={takingTurn ? "true" : undefined}
                  data-camera-seat={player.seatId}
                  data-viewing={
                    (landing ? landing === player.seatId : viewingOpponent)
                      ? "true"
                      : undefined
                  }
                  data-out={out ? "true" : undefined}
                  data-recipient={recipient}
                  disabled={out && !isTargetCandidate && !isTargetLocked}
                  aria-label={
                    out
                      ? `${name || "Player"}${role ? ", " + role : ""}, eliminated`
                      : `${actionLabel}${role ? ", " + role : ""}, ${player.life} life${takingTurn ? ", active turn" : ""}${resourceSummary}`
                  }
                  aria-current={takingTurn ? "true" : undefined}
                  {...seatPress({ kind: "seat", seatId: player.seatId }, () =>
                    onActivateSeat(player.seatId),
                  )}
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

                  {role ? (
                    <span className={s.seatIdentity} title={`${name} · ${role}`}>
                      <span className={s.seatRole}>{role}</span>
                      <span className={s.roleName}>{name || "Player"}</span>
                    </span>
                  ) : (
                    <span className={s.seatName} title={name || "Player"}>{name || "Player"}</span>
                  )}

                  <span className={s.seatLife}>
                    {out ? "Out" : player.life}
                  </span>
                </button>

                <ResourceStrip
                  {...resources}
                  seatId={player.seatId}
                  reveals={revealedPiles(player, name || "Player")}
                  onOpenPile={onOpenPile}
                />
              </span>
            );
          })}
        </div>
      </div>
    </div>
  );
}
