// TODO(legacy-ui): Legacy UI — rework onto shared obsidian-glass stage/table primitives (remove raw HTML <table>, inline hex styles, and badge soup).
/**
 * UI_STATUS: NEEDS REWORK — POOR DESIGN (DO NOT USE AS A DESIGN REFERENCE).
 * User review: Very bad design — must be completely reworked from scratch to match Spellwake's
 * calm, atmospheric, card-and-tabletop visual craft.
 */
import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { ActionButton, ConfirmationDialog, toast } from "@spellwake/ui";
import {
  Bot,
  Check,
  ChevronLeft,
  ShieldAlert,
  Swords,
  Trophy,
} from "@spellwake/ui/icons";
import type { EventTournamentStructure } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import {
  DEMO_COMMANDER_STANDINGS,
  DEMO_HUB_PRIZES,
  DEMO_SWISS_STANDINGS,
  type HubStandingRow,
} from "./event-demo-data";
import * as s from "./event-surfaces.css";

type HubStructure = Exclude<EventTournamentStructure, "single_match">;

const STRUCTURE_LABELS: Record<HubStructure, string> = {
  swiss: "Swiss",
  single_elimination: "Single Elimination",
  round_robin: "Round Robin",
  multiplayer_pods: "Multiplayer Pods",
};

function formatClock(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const m = Math.floor(safe / 60);
  const sec = safe % 60;
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

export function TournamentHubPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const [searchParams] = useSearchParams();
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";
  const { state: accountState, services } = useAccount();

  const [structure, setStructure] = useState<HubStructure>("swiss");
  const [checkedIn, setCheckedIn] = useState(false);
  const [dropped, setDropped] = useState(false);
  const [confirmDropOpen, setConfirmDropOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [checkInSeconds, setCheckInSeconds] = useState(268);

  useEffect(() => {
    if (isDemo || checkedIn || dropped) return;
    const timer = window.setInterval(() => {
      setCheckInSeconds((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isDemo, checkedIn, dropped]);

  const isCommanderPods = structure === "multiplayer_pods";
  const isSingleElim = structure === "single_elimination";

  const standings: readonly HubStandingRow[] = useMemo(
    () => (isCommanderPods ? DEMO_COMMANDER_STANDINGS : DEMO_SWISS_STANDINGS),
    [isCommanderPods],
  );

  const prizeRanks = new Set(DEMO_HUB_PRIZES.map((p) => p.rank));
  const botInPrizeRank = standings.some(
    (row) => row.isBot && prizeRanks.has(row.rank),
  );

  const handleCheckIn = (): void => {
    setCheckedIn(true);
    toast.success(
      isCommanderPods
        ? "Checked in to Pod 1 — waiting for table start"
        : "Checked in to Table 1 vs Morgan — launching match",
    );
  };

  const handleConfirmDrop = async (): Promise<void> => {
    setIsDropping(true);
    try {
      if (
        !isDemo &&
        eventId &&
        services &&
        accountState.status === "ready" &&
        accountState.session.accountId
      ) {
        const bearer = await ownerBearer(services, {
          ...accountState.session,
          accountId: accountState.session.accountId,
        });
        const res = await services.api.dropFromEvent(bearer, eventId);
        if (res.status !== "success") {
          toast.error("Couldn’t drop from event.");
          return;
        }
      }
      setDropped(true);
      setConfirmDropOpen(false);
      toast.success("Dropped from event — remaining rounds forfeited");
    } finally {
      setIsDropping(false);
    }
  };

  const statusLabel = dropped
    ? "Dropped"
    : checkedIn
      ? "Checked In"
      : "Check-In Open";

  return (
    <section className={s.fullPage} aria-label="Persistent Tournament Hub">
      {/* Header Bar */}
      <header className={s.topBar}>
        <div className={s.topLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft />}
            onClick={() => void navigate("/collection/decks")}
          >
            Home
          </ActionButton>
          <div>
            <h1 className={s.pageTitle}>
              {isCommanderPods
                ? "Commander Bracket 4"
                : "Bloomburrow Keeper Draft"}
            </h1>
            <p className={s.pageSub}>
              {STRUCTURE_LABELS[structure]} · Round 2 of 3 ·{" "}
              {isCommanderPods ? "TopDeck 5-1-0 · 80m Round Timer" : "BO3 · 30m Overall Bank"}
            </p>
          </div>
          <span className={s.bronzeBadge}>{STRUCTURE_LABELS[structure]}</span>
          <span className={s.obsidianBadge}>Round 2 / 3</span>
          <span
            className={s.bronzeBadge}
            data-tone={dropped ? "danger" : checkedIn ? "ready" : "warn"}
          >
            {statusLabel}
          </span>
        </div>

        <div className={s.topRight}>
          {isDemo && (
            <div className={s.pillGroup} role="group" aria-label="Tournament structure">
              {(
                [
                  "swiss",
                  "single_elimination",
                  "round_robin",
                  "multiplayer_pods",
                ] as const
              ).map((kind) => (
                <button
                  key={kind}
                  type="button"
                  className={s.pill}
                  aria-pressed={structure === kind}
                  onClick={() => setStructure(kind)}
                >
                  {STRUCTURE_LABELS[kind]}
                </button>
              ))}
            </div>
          )}

          <ActionButton
            treatment="compact-form"
            onClick={() =>
              void navigate(
                `/events/${eventId ?? "demo-event"}/deckbuild?mode=sideboard${isDemo ? "&preview=demo" : ""}`,
              )
            }
          >
            Decklist
          </ActionButton>

          <ActionButton
            treatment="compact-form"
            disabled={dropped}
            onClick={() => setConfirmDropOpen(true)}
          >
            Drop from Event
          </ActionButton>
        </div>
      </header>

      {/* Main Content */}
      <div className={s.hubScroll}>
        <div className={s.hubGrid}>
          {/* Left Column: Active Pairing / Check-In + Standings Table */}
          <div className={s.hubStack}>
            {/* Active Pairing / Check-In Card */}
            <section className={s.pane} aria-label="Active pairing and check-in">
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>
                  <Swords size={16} aria-hidden="true" />
                  {isCommanderPods ? "Round 2 · Pod 1 Pairing" : "Round 2 · Table 1 Pairing"}
                </h2>
                {!dropped && (
                  <span
                    className={s.timerChip}
                    data-urgent={checkInSeconds <= 60 ? "true" : undefined}
                  >
                    {formatClock(checkInSeconds)} check-in
                  </span>
                )}
              </div>

              <div style={{ padding: "14px 16px 16px", display: "flex", flexDirection: "column", gap: "12px" }}>
                <div className={s.pairingBanner}>
                  <div>
                    <span className={s.pageSub} style={{ margin: 0, display: "block" }}>
                      {isCommanderPods ? "4-Player Commander Pod · 80m Clock" : "Opponent · 1–0–0"}
                    </span>
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: "8px",
                        flexWrap: "wrap",
                        marginTop: "4px",
                      }}
                    >
                      {isCommanderPods ? (
                        <>
                          <span className={s.obsidianBadge}>Seat 1 · Aaron</span>
                          <span className={s.bronzeBadge}>Seat 2 · Morgan</span>
                          <span className={s.bronzeBadge}>Seat 3 · Riley</span>
                          <span className={s.bronzeBadge} data-tone="info">
                            <Bot size={11} aria-hidden="true" />
                            Seat 4 · Archivist Bot
                          </span>
                        </>
                      ) : (
                        <>
                          <span className={s.pageTitle} style={{ fontSize: "20px" }}>
                            Aaron vs Morgan
                          </span>
                          <span className={s.bronzeBadge}>Seat 2 · Golgari</span>
                        </>
                      )}
                    </div>
                  </div>

                  <ActionButton
                    emphasis="primary"
                    icon={checkedIn ? <Check /> : <Swords />}
                    disabled={dropped || checkedIn}
                    onClick={handleCheckIn}
                  >
                    {dropped
                      ? "Dropped"
                      : checkedIn
                        ? "Checked In · Ready"
                        : "Check In & Enter Match"}
                  </ActionButton>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: "8px" }}>
                  <span className={s.pageSub} style={{ margin: 0 }}>
                    {isSingleElim
                      ? "Single Elimination: 1 missed check-in results in automatic drop."
                      : "5-minute check-in window · 2 consecutive no-shows trigger auto-drop."}
                  </span>
                  {isCommanderPods && (
                    <span className={s.bronzeBadge} data-tone="info">
                      TopDeck 5-1-0 Scoring
                    </span>
                  )}
                </div>
              </div>
            </section>

            {/* Standings Table */}
            <section className={s.pane} aria-label="Tournament standings">
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>
                  {isSingleElim
                    ? "Elimination Standings"
                    : isCommanderPods
                      ? "Pod Standings (5-1-0)"
                      : "Swiss Standings"}
                  <span className={s.obsidianBadge}>×{standings.length}</span>
                </h2>
                <span className={s.pageSub} style={{ margin: 0 }}>
                  Strict tiebreaks: OMW% → GW% → OGW%
                </span>
              </div>

              <div style={{ overflowX: "auto" }}>
                <table className={s.table}>
                  <thead>
                    <tr>
                      <th className={s.th}>Rank</th>
                      <th className={s.th}>Player</th>
                      <th className={s.th}>W-L-D</th>
                      <th className={s.th}>Match Pts</th>
                      <th className={s.th}>OMW%</th>
                    </tr>
                  </thead>
                  <tbody>
                    {standings.map((row) => (
                      <tr
                        key={row.rank}
                        className={row.isSelf ? s.selfTr : undefined}
                      >
                        <td className={s.td}>
                          <span className={s.bronzeBadge}>#{row.rank}</span>
                        </td>
                        <td className={s.td}>
                          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                            <span style={{ fontWeight: row.isSelf ? 600 : 400 }}>
                              {row.playerName}
                              {row.isSelf ? " (You)" : ""}
                            </span>
                            {row.isBot && (
                              <span className={s.bronzeBadge} data-tone="info">
                                <Bot size={11} aria-hidden="true" />
                                AI Bot
                              </span>
                            )}
                            {row.noShows > 0 && (
                              <span className={s.bronzeBadge} data-tone="warn">
                                {row.noShows} No-Show
                              </span>
                            )}
                          </div>
                        </td>
                        <td className={s.td}>
                          {row.wins}-{row.losses}-{row.draws}
                        </td>
                        <td className={s.td}>
                          <strong>{row.matchPoints}</strong>
                        </td>
                        <td className={s.td}>{row.omwPct.toFixed(1)}%</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </section>
          </div>

          {/* Right Column: Prize Ladder + Event Clock & Rules */}
          <aside className={s.hubStack} aria-label="Prize ladder and rules">
            <section className={s.pane}>
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>
                  <Trophy size={16} aria-hidden="true" />
                  Prize Ladder
                </h2>
                <span className={s.bronzeBadge}>Escrowed</span>
              </div>

              <div style={{ padding: "12px 14px 16px", display: "flex", flexDirection: "column", gap: "8px" }}>
                {DEMO_HUB_PRIZES.map((prize) => {
                  const holder = standings.find((r) => r.rank === prize.rank);
                  const isBotHolder = Boolean(holder?.isBot);
                  return (
                    <div
                      key={prize.rank}
                      style={{
                        display: "grid",
                        gridTemplateColumns: "54px minmax(0, 1fr) auto",
                        alignItems: "center",
                        gap: "10px",
                        padding: "9px 10px",
                        borderRadius: "8px",
                        border: isBotHolder
                          ? "1px solid rgba(231, 178, 92, 0.42)"
                          : "1px solid rgba(255, 255, 255, 0.08)",
                        background: isBotHolder
                          ? "rgba(68, 46, 18, 0.30)"
                          : "rgba(10, 13, 19, 0.50)",
                      }}
                    >
                      <span className={s.obsidianBadge}>#{prize.rank}</span>
                      <div style={{ minWidth: 0 }}>
                        <div className={s.deckRowName}>{prize.itemLabel}</div>
                        <div className={s.pageSub} style={{ margin: 0 }}>
                          {prize.sourceLabel}
                        </div>
                      </div>
                      {isBotHolder ? (
                        <span className={s.bronzeBadge} data-tone="warn">
                          Bot · Burns
                        </span>
                      ) : (
                        <span className={s.bronzeBadge}>
                          {holder?.playerName ?? "TBD"}
                        </span>
                      )}
                    </div>
                  );
                })}

                {botInPrizeRank && (
                  <div
                    style={{
                      marginTop: "4px",
                      padding: "9px 11px",
                      borderRadius: "8px",
                      border: "1px solid rgba(231, 178, 92, 0.36)",
                      background: "rgba(68, 46, 18, 0.28)",
                      display: "flex",
                      alignItems: "center",
                      gap: "8px",
                      fontSize: "12px",
                      color: "#f4cd84",
                    }}
                  >
                    <ShieldAlert size={14} aria-hidden="true" style={{ flexShrink: 0 }} />
                    <span>
                      Bot-held prize burns on completion — never rolled down or refunded.
                    </span>
                  </div>
                )}
              </div>
            </section>

            <section className={s.pane}>
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>Event Rules & Clocks</h2>
              </div>
              <div style={{ padding: "8px 14px 14px" }}>
                <div className={s.kvRow}>
                  <span>Match Clock</span>
                  <strong>
                    {isCommanderPods ? "80m Round + Active Turn" : "30m Overall Bank (BO3)"}
                  </strong>
                </div>
                <div className={s.kvRow}>
                  <span>Check-In Grace</span>
                  <strong>5:00 per round</strong>
                </div>
                <div className={s.kvRow}>
                  <span>Auto-Drop Policy</span>
                  <strong>{isSingleElim ? "1 no-show" : "2 consecutive no-shows"}</strong>
                </div>
                <div className={s.kvRow}>
                  <span>Scoring</span>
                  <strong>{isCommanderPods ? "5 Win / 1 Draw / 0 Loss" : "3 Win / 1 Draw / 0 Loss"}</strong>
                </div>
                <div className={s.kvRow} style={{ borderBottom: 0 }}>
                  <span>Spectators</span>
                  <strong>4m Anti-Snipe Delay</strong>
                </div>
              </div>
            </section>
          </aside>
        </div>
      </div>

      {/* Drop Confirmation Dialog */}
      <ConfirmationDialog
        open={confirmDropOpen}
        appearance="lobby"
        title="Drop from event?"
        description="You will forfeit remaining rounds. Entry packs and fees are non-refundable after Round 1 starts."
        cancelLabel="Stay in event"
        confirmLabel="Drop from event"
        tone="danger"
        pending={isDropping}
        onCancel={() => setConfirmDropOpen(false)}
        onConfirm={() => void handleConfirmDrop()}
      />
    </section>
  );
}
