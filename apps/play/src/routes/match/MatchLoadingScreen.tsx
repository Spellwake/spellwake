import { useEffect, useRef, useState } from "react";
import type {
  PlayerSnapshot,
  TableOpening,
} from "@spellwake/application-contracts";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { ActionButton } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
import { Portrait } from "../../account/Portrait";
import { Backdrop } from "../../components/shell/Backdrop";
import type { OpeningLoad } from "../../data/opening-load";
import { backdropArt } from "../../lib/backdrop-art";
import { formatBotName } from "../../lib/bot-names";
import { useRandomNonbasicBackdrop } from "../../lib/random-backdrop-art";
import type { SeatBadgeDisplay } from "../../match/match-sources";
import { loadingRows } from "../../match/opening-load";
import { useTableIntro } from "../../match/table-intro";
import { useTableLineup, type LaunchLineup } from "../../match/table-lineup";
import { LENGTH_LABEL } from "../../play/find-match";
import {
  SearchHeader,
  SearchFooter,
  type SearchDeck,
} from "../collection/SearchFrame";
import { useRankedMotion } from "../collection/ranked-motion";
import { TableSeatAvatar } from "../events/TableAvatar";
import * as s from "./match-loading.css";

export type MatchSeatBadge = SeatBadgeDisplay;

function LoadStatus({
  name,
  value,
}: {
  name: string;
  value: number | undefined;
}) {
  const ready = value === 100;
  return (
    <div className={s.status} data-complete={ready}>
      <div
        className={s.track}
        role="progressbar"
        aria-label={`${name} loading`}
        aria-valuenow={value}
        aria-hidden={ready}
      >
        {value === undefined ? (
          <span className={s.pending} />
        ) : (
          <span
            className={s.fill}
            style={{ transform: `scaleX(${value / 100})` }}
          />
        )}
      </div>
      <span className={s.check} aria-hidden={!ready}>
        <Check aria-hidden="true" />
        <span>Ready</span>
      </span>
    </div>
  );
}

function TableBackdrop() {
  const random = useRandomNonbasicBackdrop(backdropArt === null);
  return <Backdrop art={backdropArt ?? random} still />;
}

type Props = {
  ready?: boolean;
  lineup?: LaunchLineup;
  opening?: TableOpening | undefined;
  viewerSeatId?: string | undefined;
  viewerProgress?: number;
  seatLoadProgress?: OpeningLoad["progress"] | undefined;
  snapshot?: PlayerSnapshot | undefined;
  seatNames?: ReadonlyMap<string, string>;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  deck?: SearchDeck | null;
  title?: string | undefined;
  structure?: string | undefined;
  subtitle?: string;
  spectating?: boolean | undefined;
  statusLabel?: string | undefined;
  onLeave?: (() => void) | undefined;
  /** Matches the table's own exit, so the button never renames itself on arrival. */
  leaveLabel?: string | undefined;
};

export function MatchLoadingScreen({
  ready = false,
  lineup: launching,
  opening,
  viewerSeatId,
  viewerProgress,
  seatLoadProgress,
  snapshot,
  seatNames,
  seatBadges,
  deck,
  title,
  structure,
  subtitle,
  spectating = false,
  statusLabel = "Preparing table",
  onLeave,
  leaveLabel = "Leave table",
}: Props) {
  const overlay = useRef<HTMLDivElement>(null);
  const [faded, setFaded] = useState(false);
  const motion = useRankedMotion();
  const carried = useTableLineup();
  const intro = useTableIntro();
  useEffect(() => {
    if (!ready) {
      setFaded(false);
      return;
    }
    let active = true;
    const transitions = overlay.current?.getAnimations() ?? [];
    void Promise.allSettled(
      transitions.map((animation) => animation.finished),
    ).then(() => {
      if (active) setFaded(true);
    });
    return () => {
      active = false;
    };
  }, [ready]);
  if (ready && faded) return null;

  const lineup = spectating ? null : (launching ?? carried);
  const ranked = !spectating && intro?.mode === "ranked" ? intro : null;
  const seats = opening?.seats ?? snapshot?.players;
  const ids =
    seats?.map((seat) => seat.seatId) ??
    lineup?.seats.map((seat) => seat.id) ??
    [];
  const participants =
    lineup?.seats.length === ids.length ? lineup.seats : undefined;
  const localIndex =
    participants?.findIndex((p) => p.accountId === lineup?.viewer) ?? -1;
  const viewer = spectating
    ? undefined
    : (viewerSeatId ?? snapshot?.viewerSeatId ?? ids[localIndex]);
  const { far, near } = loadingRows(ids, viewer);
  const heading = ranked ? "Ranked" : lineup?.title || title?.trim() || "Match";
  const length =
    structure === "bo1"
      ? LENGTH_LABEL.single
      : structure === "bo3"
        ? LENGTH_LABEL.three
        : ranked?.length;
  const details = [
    ranked?.deck?.format ?? (ids.length ? `${ids.length} players` : null),
    subtitle || length,
  ]
    .filter(Boolean)
    .join(" · ");

  function seat(id: string) {
    const index = ids.indexOf(id);
    const participant = participants?.[index];
    const player = opening?.seats[index];
    const own = id === viewer;
    const tier = player?.aiTier ?? participant?.aiTier;
    const bot = !!tier || participant?.controllerKind === "ai";
    const name = own
      ? "You"
      : participant?.username ||
        seatNames?.get(id) ||
        player?.name ||
        (bot ? formatBotName(id, tier) : `Seat ${index + 1}`);
    const badge = (own ? ranked?.badge : undefined) ?? seatBadges?.get(id);
    // The session can deliver the roll before the last progress poll returns.
    const peerReady = bot || (opening && !opening.preparing);
    const value = own ? viewerProgress : peerReady ? 100 : seatLoadProgress?.[id];
    return (
      <div className={s.seat} key={id} data-viewer={own}>
        <div className={s.portrait} aria-hidden="true">
          {bot || (participant && !badge?.portrait) ? (
            <TableSeatAvatar
              accountId={participant?.accountId ?? null}
              isBot={bot}
              aiTier={tier ?? null}
              diameter={220}
            />
          ) : (
            <Portrait
              portrait={badge?.portrait ?? null}
              sealId={badge?.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
              diameter={220}
            />
          )}
        </div>
        <span className={s.name}>
          {name}
        </span>
        {!spectating && (own || !snapshot) && (
          <LoadStatus name={name} value={value} />
        )}
      </div>
    );
  }

  return (
    <div
      ref={overlay}
      className={s.stage}
      data-ready={ready}
      data-motion={motion}
      data-count={ids.length}
      role="status"
      aria-hidden={ready}
      aria-live="polite"
    >
      <TableBackdrop />
      <SearchHeader title={heading} details={details}>
        {onLeave && !ready && (
          <ActionButton
            treatment="compact-form"
            emphasis="neutral"
            onClick={onLeave}
          >
            {leaveLabel}
          </ActionButton>
        )}
      </SearchHeader>
      <div className={s.table}>
        <div className={s.row}>{far.map(seat)}</div>
        <h2 className={s.title}>{statusLabel}</h2>
        <div className={s.row}>
          {near.map(seat)}
          {!ids.length && <LoadStatus name="Table" value={viewerProgress} />}
        </div>
      </div>
      <SearchFooter deck={spectating ? null : (deck ?? intro?.deck ?? null)} />
    </div>
  );
}
