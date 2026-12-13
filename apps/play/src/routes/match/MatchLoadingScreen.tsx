import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useSetAtom } from "jotai";
import type { PlayerSnapshot, TableOpening } from "@spellwake/application-contracts";
import { OpeningChoice } from "./OpeningRoll";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import type { Portrait as AccountPortrait } from "../../account/account-sources";
import { TableSeatAvatar } from "../events/TableAvatar";
import { tableLineup, useTableLineup, type LaunchLineup, type LaunchSeat } from "../../match/table-lineup";
import { Portrait } from "../../account/Portrait";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { FireflySwarmCanvas } from "./FireflySwarmCanvas";
import * as s from "./match-loading.css";

export interface MatchSeatBadge {
  portrait: AccountPortrait | null;
  sealId: PortraitSealId;
}

function LoadingSeatCard({
  seatIndex,
  participant,
  name,
  isViewer,
  badge,
  commanderText,
  pct,
  isReady,
  isConnecting,
  render3D,
}: {
  seatIndex: number;
  participant: LaunchSeat | undefined;
  name: string;
  isViewer: boolean;
  badge: MatchSeatBadge | undefined;
  commanderText: string | null;
  pct: number | null;
  isReady: boolean;
  isConnecting: boolean;
  render3D: boolean;
}): ReactElement {
  const [hoverTilt, setHoverTilt] = useState<{
    readonly x: number;
    readonly y: number;
  } | null>(null);

  return (
    <div
      className={s.seatCard}
      style={participant ? { animation: "none" } : { animationDelay: `${seatIndex * 70}ms` }}
      data-viewer={isViewer ? "true" : undefined}
      data-seat-ready={isReady ? "true" : undefined}
      data-connecting={isConnecting ? "true" : undefined}
      onPointerMove={(event) => {
        const rect = event.currentTarget.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const x = ((event.clientX - rect.left) / rect.width) * 2 - 1;
        const y = ((event.clientY - rect.top) / rect.height) * 2 - 1;
        setHoverTilt({ x, y });
      }}
      onPointerLeave={() => {
        if (hoverTilt !== null) setHoverTilt(null);
      }}
    >
      <div className={s.seatTop}>
        <div className={s.avatarWrap}>
          {participant ? (
            <TableSeatAvatar accountId={participant.accountId} isBot={participant.controllerKind === "ai"}
              aiTier={participant.aiTier} diameter={76} interactive3D={render3D ? "preview" : false} />
          ) : <Portrait
            portrait={badge?.portrait ?? null}
            sealId={badge?.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
            diameter={76}
            interactive3D={render3D ? "preview" : false}
            hoverTilt={hoverTilt}
          />}
        </div>
        <div className={s.identity}>
          <p className={s.seatName}>{isViewer && name !== "You" ? `${name} (You)` : name}</p>
          {commanderText && (
            <p className={s.commanderLine} title={commanderText}>
              {commanderText}
            </p>
          )}
        </div>
      </div>

      {(isViewer || pct !== null) && <div className={s.progressRow}>
        <div
          className={s.barTrack}
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={pct ?? undefined}
          aria-label={
            isReady
              ? `${name} ready`
              : pct !== null
                ? `${name} loading ${pct}%`
                : `${name} connecting`
          }
        >
          {pct !== null ? (
            <span
              className={`${s.barFill} ${s.barFillAnimated}`}
              style={{ width: `${pct}%` }}
            />
          ) : (
            <span className={s.barIndeterminate} />
          )}
        </div>
      </div>}
    </div>
  );
}

/**
 * Full-screen Concept A obsidian match loading screen shown until the 3D
 * tabletop and initial card art are ready. Features the animated Spellwake
 * morph loader, nocturnal firefly swarm, serif table header, and a 2-column
 * grid of smoked-obsidian seat cards with live 3D metallic portrait seals,
 * live commander names, and animated gold-to-green load bars.
 */
export function MatchLoadingScreen({
  ready = false,
  opening,
  refreshOpening,
  viewerLoadProgress,
  lineup: launching,
  seatLoadProgress,
  snapshot,
  seatNames,
  seatBadges,
  title,
  subtitle,
  spectating = false,
}: {
  ready?: boolean;
  opening?: TableOpening;
  refreshOpening?: (() => void) | undefined;
  lineup?: LaunchLineup | undefined;
  /** Real 0..1 asset loading progress for the viewer's client (room + playmats). */
  viewerLoadProgress?: number;
  /** Optional server-reported per-seat load readiness (0..1) for live multiplayer. */
  seatLoadProgress?: ReadonlyMap<string, number> | undefined;
  snapshot?: PlayerSnapshot;
  seatNames?: ReadonlyMap<string, string>;
  seatBadges?: ReadonlyMap<string, MatchSeatBadge> | undefined;
  /** Table or format title shown in the serif lockup (e.g. "Friday Night Commander"). */
  title?: string | undefined;
  /** Quiet metadata subtitle beneath the title (e.g. "Preparing table"). */
  subtitle?: string | undefined;
  /** When true, no seat is highlighted or suffixed with "(You)". */
  spectating?: boolean | undefined;
}): ReactElement {
  const carried = useTableLineup();
  const setLineup = useSetAtom(tableLineup);
  // The opening belongs only to the initial connection. Let the current
  // overlay finish fading, but never replay dice on a later room reload.
  const overlay = useRef<HTMLDivElement>(null);
  const roll = opening ?? (!spectating && !launching ? carried?.roll : undefined);
  useEffect(() => {
    if (!ready || !carried?.roll || spectating) return;
    const retire = () => setLineup(current =>
      current === carried ? { ...current, roll: undefined } : current,
    );
    const fades = overlay.current?.getAnimations().map(animation => animation.finished) ?? [];
    void Promise.allSettled(fades).then(retire);
    return retire;
  }, [ready, carried, spectating, setLineup]);
  const lineup = launching ?? carried;
  const seats = lineup?.seats.map((player) => player.id) ?? snapshot?.players.map((player) => player.seatId) ?? [];
  const viewerId = lineup ? lineup.seats.find((p) => p.accountId === lineup.viewer)?.id : snapshot?.viewerSeatId;

  const commandersBySeat = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const obj of snapshot?.visibleObjects ?? []) {
      if (obj.zone !== "command" || obj.identity.kind !== "known") continue;
      const name = obj.identity.characteristics.name.trim();
      if (!name) continue;
      const list = map.get(obj.ownerSeatId) ?? [];
      if (!list.includes(name)) list.push(name);
      map.set(obj.ownerSeatId, list);
    }
    return map;
  }, [snapshot?.visibleObjects]);

  const isCommanderGame = commandersBySeat.size > 0;
  const heading = lineup?.title || title?.trim() || (isCommanderGame ? "Commander" : "Match");
  const subheading = subtitle?.trim() || "Preparing table";

  const progressFor = (seatId: string): number | null => {
    if (ready && seatId === viewerId) return 1;
    const explicit = seatLoadProgress?.get(seatId);
    if (explicit !== undefined) return Math.max(0, Math.min(1, explicit));
    if (viewerLoadProgress !== undefined && (spectating || seatId === viewerId)) {
      return Math.max(0, Math.min(1, viewerLoadProgress));
    }
    return null;
  };

  return (
    <div
      ref={overlay}
      className={s.overlay}
      data-ready={ready ? "true" : "false"}
      role={roll ? undefined : "status"}
      aria-live={roll ? undefined : "polite"}
      aria-label={ready || roll ? undefined : `${heading} · ${subheading}`}
      aria-hidden={ready}
    >
      <FireflySwarmCanvas active={!ready} className={s.firefliesCanvas} />
      {roll ? (
        <OpeningChoice key={roll.gameId} opening={roll} refresh={refreshOpening} />
      ) : <div className={s.inner}>
        <header className={s.header}>
          <div className={s.logoWrap} aria-hidden="true">
            <SpellwakeLogo active={!ready} mode="loader" className={s.logo} />
          </div>
          <h1 className={s.title}>{heading}</h1>
          <p className={s.subtitle}>{subheading}</p>
        </header>

        <div className={s.grid} aria-label="Players">
          {seats.map((seatId, seatIndex) => {
            const participant = lineup?.seats[seatIndex];
            const snapshotSeatId = snapshot?.players[seatIndex]?.seatId ?? seatId;
            const name =
              participant?.username ||
              seatNames?.get(snapshotSeatId) ||
              seatNames?.get(seatId) ||
              `Seat ${seatIndex + 1}`;
            const isViewer =
              !spectating &&
              (seatId === viewerId ||
                (snapshot?.viewerSeatId !== undefined &&
                  snapshotSeatId === snapshot.viewerSeatId));
            const badge = seatBadges?.get(snapshotSeatId) ?? seatBadges?.get(seatId);
            const commanders =
              commandersBySeat.get(snapshotSeatId) ?? commandersBySeat.get(seatId);
            const commanderText = commanders?.length
              ? commanders.join(" & ")
              : null;
            const progress = progressFor(snapshotSeatId) ?? progressFor(seatId);
            const pct = progress !== null ? Math.round(progress * 100) : null;
            const isReady = pct !== null && pct >= 100;
            const isConnecting = pct === null;

            return (
              <LoadingSeatCard
                key={seatId}
                participant={participant}
                seatIndex={seatIndex}
                name={name}
                isViewer={isViewer}
                badge={badge}
                commanderText={commanderText}
                pct={pct}
                isReady={isReady}
                isConnecting={isConnecting}
                render3D={!ready}
              />
            );
          })}
        </div>
      </div>}
    </div>
  );
}
