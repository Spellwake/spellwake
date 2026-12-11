import type { ReactElement } from "react";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import type { PortraitSealId } from "@spellwake/rank-emblem/spec";
import type { Portrait as AccountPortrait } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { fixedTableSlots } from "../../match/table-model";
import { SeatPortrait } from "./SeatPortrait";
import * as s from "./match.css";

export interface MatchSeatBadge {
  portrait: AccountPortrait | null;
  sealId: PortraitSealId;
}

/**
 * Full-screen obsidian match loading screen shown until every player and the 3D
 * tabletop are ready. Features the Spellwake continuous-curve morph loader above
 * large 96px player portraits + 27-seal frames and per-player load bars arranged
 * proportionally around the physical table.
 */
export function MatchLoadingScreen({
  ready,
  viewerLoadProgress,
  seatLoadProgress,
  snapshot,
  seatNames,
  seatBadges,
}: {
  ready: boolean;
  /** Real 0..1 asset loading progress for the viewer's client (room + playmats). */
  viewerLoadProgress: number;
  /** Optional server-reported per-seat load readiness (0..1) for live multiplayer. */
  seatLoadProgress?: ReadonlyMap<string, number> | undefined;
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
}): ReactElement {
  const seats = snapshot.players.map((player) => player.seatId);
  const from = Math.max(0, seats.indexOf(snapshot.viewerSeatId));
  const around = [...seats.slice(from), ...seats.slice(0, from)];
  const slots = fixedTableSlots(around);

  const topSlots = slots
    .filter((slot) => slot.top)
    .sort((a, b) => a.colOffset - b.colOffset);
  const bottomSlots = slots
    .filter((slot) => !slot.top)
    .sort((a, b) => a.colOffset - b.colOffset);

  const progressFor = (seatId: string): number | null => {
    if (ready) return 1;
    const explicit = seatLoadProgress?.get(seatId);
    if (explicit !== undefined) return Math.max(0, Math.min(1, explicit));
    if (seatId === snapshot.viewerSeatId) {
      return Math.max(0, Math.min(1, viewerLoadProgress));
    }
    return null;
  };

  const renderSeat = (seatId: string): ReactElement => {
    const seatIndex = Math.max(0, seats.indexOf(seatId));
    const name = seatNames.get(seatId) ?? "";
    const isViewer = seatId === snapshot.viewerSeatId;
    const badge = seatBadges?.get(seatId);
    const progress = progressFor(seatId);
    const pct = progress !== null ? Math.round(progress * 100) : null;
    const isReady = pct !== null && pct >= 100;
    return (
      <div
        key={seatId}
        className={s.loadingSeat}
        data-viewer={isViewer ? "true" : undefined}
        data-seat-ready={isReady ? "true" : undefined}
      >
        <div className={s.loadingSeatAvatar}>
          {badge ? (
            <Portrait
              portrait={badge.portrait}
              sealId={badge.sealId}
              diameter={96}
            />
          ) : (
            <SeatPortrait name={name} index={seatIndex} />
          )}
        </div>
        <span className={s.loadingSeatName}>
          {isViewer ? (name ? `${name} (You)` : "You") : name}
        </span>
        {pct !== null ? (
          <div
            className={s.loadingBarTrack}
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={pct}
            aria-label={name ? `${name} loading ${pct}%` : `Loading ${pct}%`}
          >
            <span
              className={s.loadingBarFill}
              style={{ width: `${pct}%` }}
              data-complete={isReady ? "true" : undefined}
            />
          </div>
        ) : (
          <div
            className={s.loadingBarTrack}
            role="progressbar"
            aria-label={name ? `${name} connecting` : "Connecting"}
          />
        )}
        <span className={s.loadingSeatStatus}>
          {pct === null ? "Connecting…" : isReady ? "Ready" : `${pct}%`}
        </span>
      </div>
    );
  };

  return (
    <div
      className={s.matchLoadingOverlay}
      data-ready={ready ? "true" : "false"}
      role="status"
      aria-live="polite"
      aria-label={ready ? undefined : "Preparing match table"}
      aria-hidden={ready}
    >
      <div className={s.matchLoadingInner}>
        <div className={s.matchLoadingLogoWrap} aria-hidden="true">
          <SpellwakeLogo
            active={!ready}
            mode="loader"
            className={s.matchLoadingLogo}
          />
        </div>

        <div className={s.loadingTableMap} aria-label="Table seating">
          {topSlots.length > 0 && (
            <div className={s.loadingSeatRow}>
              {topSlots.map((slot, index) => (
                <div key={slot.seatId} className={s.loadingSeatCell}>
                  {index > 0 && (
                    <span className={s.loadingSeatCut} aria-hidden="true" />
                  )}
                  {renderSeat(slot.seatId)}
                </div>
              ))}
            </div>
          )}

          {topSlots.length > 0 && bottomSlots.length > 0 && (
            <div className={s.loadingRowHairline} aria-hidden="true" />
          )}

          {bottomSlots.length > 0 && (
            <div className={s.loadingSeatRow}>
              {bottomSlots.map((slot, index) => (
                <div key={slot.seatId} className={s.loadingSeatCell}>
                  {index > 0 && (
                    <span className={s.loadingSeatCut} aria-hidden="true" />
                  )}
                  {renderSeat(slot.seatId)}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
