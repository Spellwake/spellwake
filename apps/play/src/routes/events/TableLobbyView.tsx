import { useEffect, useState, type ReactElement } from "react";
import { ChevronLeft, Plus } from "@spellwake/ui/icons";
import { ActionButton, ConfirmationDialog } from "@spellwake/ui";
import { InspectorStage, stageStyles } from "../../components/stage";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useShellLayout } from "../../lib/display-scale";
import { TableSeatAvatar } from "./TableAvatar";
import { useTableBackdropArt } from "./table-backdrop";
import {
  cardSourceLabel,
  limitedOwnershipLabel,
  lobbyExpiryMs,
  structureLabel,
  tableProfileLabel,
  totalEntryCoins,
  totalPrizePoolCoins,
  type TableParticipantPreview,
  type TablePrizeSlotSummary,
  type TableSummary,
} from "./tables-types";
import * as s from "./tables.css";

export function TableLobbyView({
  table,
  participants,
  prizeSlots,
  formatName,
  busyAction,
  onBack,
  onStart,
  onLeave,
  onCancel,
  onAddBot,
}: {
  table: TableSummary;
  participants: readonly TableParticipantPreview[];
  prizeSlots: readonly TablePrizeSlotSummary[];
  formatName: string | null;
  busyAction: "start" | "leave" | "cancel" | "bot" | null;
  onBack: () => void;
  onStart: () => void;
  onLeave: () => void;
  onCancel: () => void;
  onAddBot: () => void;
}): ReactElement {
  const layout = useShellLayout();
  const backdropArtUrl = useTableBackdropArt(table, formatName);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [confirmExit, setConfirmExit] = useState<"leave" | "cancel" | null>(null);

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const expiresMs = lobbyExpiryMs(table);
  const remainingSec =
    expiresMs !== null ? Math.max(0, Math.floor((expiresMs - nowMs) / 1000)) : null;
  const remainingText =
    remainingSec !== null
      ? `${Math.floor(remainingSec / 60)}m ${String(remainingSec % 60).padStart(2, "0")}s`
      : null;
  const remainingUrgent = remainingSec !== null && remainingSec <= 10 * 60;
  const entryCoins = totalEntryCoins(table);
  const prizePoolCoins = totalPrizePoolCoins(table);
  const isLimited = table.cardSource !== "constructed";
  const ownershipText = isLimited
    ? limitedOwnershipLabel(table.limitedOwnership)
    : null;
  const formatText = isLimited
    ? [table.setName, cardSourceLabel(table.cardSource), ownershipText]
        .filter(Boolean)
        .join(" · ")
    : [
        formatName ?? cardSourceLabel(table.cardSource),
        table.commanderBracket !== null
          ? `Bracket ${table.commanderBracket}`
          : null,
      ]
        .filter(Boolean)
        .join(" · ");
  const variantText = [
    tableProfileLabel(table.tableProfileKey),
    table.planechaseEnabled ? "Planechase" : null,
    table.isTwoHeadedGiant && table.tableProfileKey !== "two_headed_giant"
      ? "Two-Headed Giant"
      : null,
    table.rangeOfInfluence !== null ? `Range ${table.rangeOfInfluence}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const filledCount = participants.length;
  const openSeats = Math.max(0, table.targetSeats - filledCount);
  const canStart = table.isHost && filledCount >= table.minSeats && table.state === "lobby";
  const canAddBot = table.isHost && table.allowAiBots && openSeats > 0 && table.state === "lobby";

  const seats = Array.from({ length: table.targetSeats }, (_, index) => {
    const seated = participants[index] ?? null;
    return { seatNumber: index + 1, seated };
  });

  const rulesAndActions = (
    <div className={s.inspectorBody}>
      <div className={s.inspectorSection}>
        <div className={s.sectionLabelRow}>
          <span>Table rules</span>
        </div>
        <dl className={s.ledger}>
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Format</dt>
            <dd className={s.ledgerVal}>{formatText}</dd>
          </div>
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Structure</dt>
            <dd className={s.ledgerVal}>
              {structureLabel(table.tournamentStructure, table.totalRounds)}
            </dd>
          </div>
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Mode</dt>
            <dd className={s.ledgerVal}>{variantText}</dd>
          </div>
          {table.playMode === "collection" && (
            <div className={s.ledgerRow}>
              <dt className={s.ledgerKey}>Entry</dt>
              <dd className={s.ledgerVal}>
                {entryCoins > 0 ? (
                  <span className={s.inlineCoin}>
                    <img src={COIN_ICON_SRC} alt="" className={s.inlineCoinImg} aria-hidden="true" />
                    <span>{entryCoins.toLocaleString()}</span>
                  </span>
                ) : (
                  "Free"
                )}
              </dd>
            </div>
          )}
          {(table.playMode === "collection" || prizePoolCoins > 0 || prizeSlots.length > 0) && (
            <div className={s.ledgerRow}>
              <dt className={s.ledgerKey}>Prize pool</dt>
              <dd className={s.ledgerVal}>
                {prizePoolCoins > 0 ? (
                  <span className={s.inlineCoin}>
                    <img src={COIN_ICON_SRC} alt="" className={s.inlineCoinImg} aria-hidden="true" />
                    <span>{prizePoolCoins.toLocaleString()}</span>
                  </span>
                ) : prizeSlots.length > 0 ? (
                  `${prizeSlots.length} ${prizeSlots.length === 1 ? "slot" : "slots"} escrowed`
                ) : (
                  "None"
                )}
              </dd>
            </div>
          )}
        </dl>
      </div>

      <div className={s.inspectorDivider} aria-hidden="true" />

      <div className={s.inspectorActions}>
        {table.isHost ? (
          <>
            <ActionButton
              emphasis="primary"
              treatment="form"
              className={stageStyles.primaryPillAction}
              pending={busyAction === "start"}
              disabled={!canStart || (busyAction !== null && busyAction !== "start")}
              onClick={onStart}
            >
              {canStart
                ? "Start table"
                : `Need ${Math.max(0, table.minSeats - filledCount)} more ${table.minSeats - filledCount === 1 ? "player" : "players"}`}
            </ActionButton>
            {canAddBot && (
              <ActionButton
                treatment="form"
                className={s.fullWidthAction}
                icon={<Plus size={15} />}
                pending={busyAction === "bot"}
                disabled={busyAction !== null && busyAction !== "bot"}
                onClick={onAddBot}
              >
                Add AI bot seat
              </ActionButton>
            )}
            <ActionButton
              treatment="form"
              className={stageStyles.primaryPillAction}
              data-tone="danger"
              pending={busyAction === "cancel"}
              disabled={busyAction !== null && busyAction !== "cancel"}
              onClick={() => setConfirmExit("cancel")}
            >
              Cancel lobby
            </ActionButton>
          </>
        ) : (
          <ActionButton
            treatment="form"
            className={stageStyles.primaryPillAction}
            data-tone="danger"
            pending={busyAction === "leave"}
            disabled={busyAction !== null && busyAction !== "leave"}
            onClick={() => setConfirmExit("leave")}
          >
            Leave lobby
          </ActionButton>
        )}
      </div>
    </div>
  );

  return (
    <div className={stageStyles.page}>
      <header className={s.lobbyHeader}>
        <div className={s.lobbyHeaderLeft}>
          <ActionButton
            treatment="toolbar"
            icon={<ChevronLeft size={16} />}
            onClick={onBack}
          >
            Tables
          </ActionButton>
          <div className={s.lobbyTitleGroup}>
            <p className={stageStyles.inspectorEyebrow}>
              {table.playMode === "open" ? "Open Play Lobby" : "Collection Play Lobby"}
            </p>
            <h1 className={s.lobbyTitle}>{table.title}</h1>
          </div>
        </div>
        {remainingText !== null && table.state === "lobby" && (
          <span
            className={s.lobbyMetaRight}
            data-urgent={remainingUrgent ? "true" : "false"}
          >
            Closes in {remainingText}
          </span>
        )}
      </header>

      <div className={stageStyles.splitGrid}>
        <section className={s.boardCard} aria-label="Seated players">
          <div className={s.lobbySeatsHeader}>
            <span>
              Seats · {filledCount} of {table.targetSeats}
            </span>
            <span className={s.lobbySeatsHeaderRight}>
              Hosted by {table.hostUsername}
            </span>
          </div>

          <div className={s.boardBody}>
            <div className={s.lobbySeatsGrid}>
              {seats.map(({ seatNumber, seated }) => (
                <div
                  key={seatNumber}
                  className={s.lobbySeatCard}
                  data-open={seated ? "false" : "true"}
                  data-self={seated?.isSelf ? "true" : "false"}
                >
                  {seated ? (
                    <>
                      <TableSeatAvatar
                        accountId={seated.accountId}
                        isBot={seated.controllerKind === "ai"}
                        diameter={44}
                      />
                      <div className={s.lobbySeatInfo}>
                        <span className={s.lobbySeatName}>
                          {seated.username}
                          {seated.isSelf ? " (You)" : ""}
                        </span>
                        <span className={s.lobbySeatSub}>
                          Seat {seatNumber}
                          {seated.controllerKind === "ai"
                            ? ` · ${seated.aiTier === "advanced" ? "Advanced AI" : "AI Bot"}`
                            : seated.accountId === table.hostAccountId
                              ? " · Host"
                              : seated.deckSubmitted
                                ? " · Deck ready"
                                : " · Seated"}
                        </span>
                      </div>
                    </>
                  ) : (
                    <>
                      <span className={s.seatOpenCircle} aria-hidden="true">+</span>
                      <div className={s.lobbySeatInfo}>
                        <span className={s.lobbySeatName}>Open seat</span>
                        <span className={s.lobbySeatSub}>Seat {seatNumber} · Waiting for player</span>
                      </div>
                    </>
                  )}
                </div>
              ))}
            </div>
          </div>
        </section>

        <InspectorStage
          label="Lobby controls and chat"
          backdropArtUrl={backdropArtUrl}
          selectionKey={table.id}
        >
          {rulesAndActions}
          <div className={s.inspectorDivider} aria-hidden="true" />
          <section
            className={s.roomChatSlot}
            data-slot="room-chat"
            aria-label="Table room chat"
          >
            <div className={s.sectionLabelRow}>
              <span>Room chat</span>
            </div>
            <p className={s.roomChatPlaceholder}>No messages yet.</p>
          </section>
        </InspectorStage>
      </div>

      {layout === "compact" && (
        <section className={s.compactLobbyPanel} aria-label="Lobby controls and rules">
          {rulesAndActions}
        </section>
      )}

      <ConfirmationDialog
        open={confirmExit !== null}
        title={confirmExit === "cancel" ? "Cancel this lobby?" : "Leave this lobby?"}
        description={
          confirmExit === "cancel"
            ? "All seated players will be released and any escrowed entry holds will be refunded."
            : "Your seat will open for another player and any escrowed entry hold will be refunded."
        }
        confirmLabel={confirmExit === "cancel" ? "Cancel lobby" : "Leave lobby"}
        cancelLabel="Keep waiting"
        tone="danger"
        onCancel={() => setConfirmExit(null)}
        onConfirm={() => {
          const action = confirmExit;
          setConfirmExit(null);
          if (action === "cancel") onCancel();
          else if (action === "leave") onLeave();
        }}
      />
    </div>
  );
}
