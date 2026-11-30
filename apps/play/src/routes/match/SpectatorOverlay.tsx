import { useId, useState, type ReactElement } from "react";
import type { BroadcastOverlayModel } from "../../match/spectator-overlay";
import * as s from "./spectator-overlay.css";

function buildStableHandChips(
  seatId: string,
  names: readonly string[],
): readonly { readonly key: string; readonly name: string }[] {
  const counts = new Map<string, number>();
  return names.map((name) => {
    const occurrence = (counts.get(name) ?? 0) + 1;
    counts.set(name, occurrence);
    return { key: `${seatId}-${name}-${occurrence}`, name };
  });
}

/**
 * Broadcast / Caster HUD overlay for delayed Live Spectator streams and
 * tournament broadcasts. Displays anti-snipe delay badge, turn/phase/stack
 * counters, tabular life totals, and optional delayed hand strips.
 */
export function SpectatorOverlay({
  model,
  onToggleHands,
  canToggleHands = false,
}: {
  readonly model: BroadcastOverlayModel;
  readonly onToggleHands?: (show: boolean) => void;
  readonly canToggleHands?: boolean;
}): ReactElement | null {
  const [collapsed, setCollapsed] = useState(false);
  const seatsPanelId = useId();

  if (!model.enabled) {
    return null;
  }

  return (
    <section
      className={s.overlayRoot}
      aria-label="Broadcast match overlay"
    >
      <div className={s.headerRow}>
        <div className={s.eventMeta}>
          <span className={s.delayBadge}>{model.delayBadge}</span>
          <span>{model.eventTitle}</span>
          <span>{model.roundLabel}</span>
          <span>{model.formatLabel}</span>
          <span>
            Turn {model.turnNumber} | {model.phaseLabel}
            {model.stackCount > 0 ? ` | Stack ${model.stackCount}` : ""}
          </span>
        </div>
        <div className={s.eventMeta}>
          {canToggleHands && onToggleHands && (
            <button
              type="button"
              className={s.toggleButton}
              aria-label="Show delayed hands"
              aria-pressed={model.showHands}
              onClick={() => onToggleHands(!model.showHands)}
            >
              Hands
            </button>
          )}
          <button
            type="button"
            className={s.toggleButton}
            aria-expanded={!collapsed}
            aria-controls={seatsPanelId}
            onClick={() => setCollapsed((c) => !c)}
          >
            {collapsed ? "Expand HUD" : "Compact"}
          </button>
        </div>
      </div>

      {!collapsed && (
        <div id={seatsPanelId} className={s.seatsGrid}>
          {model.seats.map((seat) => {
            const handChips =
              model.showHands && seat.revealedHandNames
                ? buildStableHandChips(seat.seatId, seat.revealedHandNames)
                : [];
            return (
              <div
                key={seat.seatId}
                aria-current={seat.isActiveTurn ? "true" : undefined}
                className={
                  seat.isActiveTurn
                    ? `${s.seatCard} ${s.seatCardActive}`
                    : s.seatCard
                }
              >
                <div className={s.seatTopRow}>
                  <div className={s.seatNameGroup}>
                    <span className={s.seatName}>
                      {seat.playerName}
                      {seat.matchWins !== undefined ? ` (${seat.matchWins})` : ""}
                    </span>
                    {seat.isActiveTurn && (
                      <span className={s.activeTurnPill}>Active</span>
                    )}
                  </div>
                  <span
                    className={s.lifeTotal}
                    aria-label={`${seat.playerName} life ${seat.life}`}
                  >
                    {seat.life}
                  </span>
                </div>
                <div className={s.statRow}>
                  {seat.deckLabel && <span>{seat.deckLabel}</span>}
                  <span>Hand {seat.handCount}</span>
                  <span>Lib {seat.libraryCount}</span>
                  {seat.poison !== undefined && seat.poison > 0 && (
                    <span>Poison {seat.poison}</span>
                  )}
                </div>
                {handChips.length > 0 && (
                  <ul
                    className={s.handList}
                    aria-label={`${seat.playerName} revealed hand`}
                  >
                    {handChips.map((chip) => (
                      <li key={chip.key} className={s.handChip}>
                        {chip.name}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
