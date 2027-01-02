import { formatOptions as customFormatOptions } from "../pools/pool-data";
import { formatOption } from "../../data/formats";
import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useState,
  type ReactElement,
} from "react";
import { parseAsString, useQueryStates } from "nuqs";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import { ArrowRight, Plus } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  EmptyState,
  SelectMenu,
  isLongOptionList,
  TextField,
  type SelectOption,
} from "@spellwake/ui";
import type { EventPlayMode } from "@spellwake/application-contracts";
import { StageEmpty } from "../../components/StageEmpty";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { InspectorStage, stageStyles } from "../../components/stage";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useShellLayout } from "../../lib/display-scale";
import { TableHostAvatar, TableSeatAvatar } from "./TableAvatar";
import { PrizeSummaryInline } from "./PrizeBreakdown";
import { useTableBackdropArt } from "./table-backdrop";
import {
  cardSourceLabel,
  limitedOwnershipLabel,
  lobbyExpiryMs,
  structureLabel,
  tableProfileLabel,
  totalEntryCoins,
  totalPrizePoolCoins,
  type TableSummary,
} from "./tables-types";
import * as eventDialog from "./event-dialog.css";
import * as s from "./tables.css";

const TYPE_OPTIONS: readonly SelectOption[] = [
  { value: "all", label: "All types" },
  { value: "constructed", label: "Constructed" },
  { value: "booster_draft", label: "Booster Draft" },
  { value: "sealed_deck", label: "Sealed" },
  { value: "cube_draft", label: "Cube Draft" },
];

const TABLE_QUERY_PARSERS = {
  q: parseAsString.withDefault(""),
  format: parseAsString.withDefault("all"),
  type: parseAsString.withDefault("all"),
};

function InlineCoin({ amount }: { amount: number }): ReactElement {
  return (
    <span
      className={s.inlineCoin}
      aria-label={`${amount.toLocaleString()} Spellwake ${amount === 1 ? "coin" : "coins"}`}
    >
      <img
        src={COIN_ICON_SRC}
        alt=""
        className={s.inlineCoinImg}
        aria-hidden="true"
      />
      <span>{amount.toLocaleString()}</span>
    </span>
  );
}

const TableRowItem = memo(function TableRowItem({
  table,
  formatName,
  selected,
  isActive,
  leaving,
  onSelect,
  onLeaveLobby,
}: {
  table: TableSummary;
  formatName: string | null;
  selected: boolean;
  isActive: boolean;
  leaving?: boolean;
  onSelect: (table: TableSummary) => void;
  onLeaveLobby?: (table: TableSummary) => void;
}): ReactElement {
  const entryCoins = totalEntryCoins(table);
  const showPips = table.targetSeats <= 8;
  const isScheduled = table.origin !== "player";

  return (
    <div
      role="row"
      tabIndex={0}
      className={s.tableRow}
      aria-selected={selected}
      data-active={isActive ? "true" : undefined}
      onClick={() => onSelect(table)}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onSelect(table);
        }
      }}
    >
      <div className={s.tableCellMain} role="cell">
        <TableHostAvatar
          accountId={table.hostAccountId}
          isScheduledEvent={isScheduled}
          diameter={50}
        />
        <div className={s.rowMain}>
          <div className={s.rowTitleLine}>
            {isActive && <span className={s.liveDot} aria-hidden="true" />}
            <span className={s.rowTitle}>{table.title}</span>
          </div>
          <div className={s.rowMeta}>
            <span>{table.cardPoolName ?? formatName ?? cardSourceLabel(table.cardSource)}</span>
            <span className={s.metaDot} aria-hidden="true">·</span>
            <span>{structureLabel(table.tournamentStructure, table.totalRounds)}</span>
          </div>
        </div>
      </div>

      <div className={s.seatsCell} role="cell">
        {showPips && !isActive && (
          <span className={s.seatPips} aria-hidden="true">
            {Array.from({ length: table.targetSeats }, (_, idx) => (
              <span
                key={idx}
                className={s.seatPip}
                data-filled={idx < table.filledSeats ? "true" : "false"}
              />
            ))}
          </span>
        )}
        <span className={s.seatCount}>
          {table.filledSeats}/{table.targetSeats}
        </span>
      </div>

      <div className={s.trailCell} role="cell">
        {isActive && onLeaveLobby ? (
          <ActionButton
            treatment="compact-form"
            pending={Boolean(leaving)}
            onClick={(e) => {
              e.stopPropagation();
              onLeaveLobby(table);
            }}
          >
            {table.isHost ? "Cancel" : "Leave"}
          </ActionButton>
        ) : table.playMode === "collection" ? (
          <span className={s.entryText} data-paid={entryCoins > 0 ? "true" : "false"}>
            {entryCoins > 0 ? <InlineCoin amount={entryCoins} /> : "Free"}
          </span>
        ) : (
          <span className={s.entryText} data-paid="false">
            {table.hostUsername}
          </span>
        )}
      </div>
    </div>
  );
});

function InspectorCountdown({
  expiresMs,
}: {
  expiresMs: number;
}): ReactElement {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const diffSec = Math.max(0, Math.floor((expiresMs - nowMs) / 1000));
  const hours = Math.floor(diffSec / 3600);

  useEffect(() => {
    let timerId: number | null = null;
    const scheduleNext = () => {
      const now = Date.now();
      const remMs = expiresMs - now;
      if (remMs <= 0) {
        setNowMs(now);
        return;
      }
      const remSec = Math.floor(remMs / 1000);
      let delayMs: number;
      if (remSec >= 3600) {
        const msUntilNextMinute = (remMs % 60_000) || 60_000;
        const msUntilUnderOneHour = remMs - 3_599_000;
        delayMs = Math.max(250, Math.min(msUntilNextMinute, msUntilUnderOneHour));
      } else {
        delayMs = Math.max(200, (remMs % 1000) || 1000);
      }
      timerId = window.setTimeout(() => {
        setNowMs(Date.now());
        scheduleNext();
      }, delayMs);
    };
    setNowMs(Date.now());
    scheduleNext();
    return () => {
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }, [expiresMs]);

  const minutes = Math.floor((diffSec % 3600) / 60);
  const seconds = diffSec % 60;
  const urgent = diffSec <= 10 * 60;

  return (
    <span
      className={s.inspectorCountdown}
      data-urgent={urgent ? "true" : "false"}
      aria-label={
        diffSec === 0
          ? "Lobby closing"
          : `Closes in ${hours > 0 ? `${hours} hours ` : ""}${minutes} minutes ${seconds} seconds`
      }
    >
      {diffSec === 0 ? (
        <span>Expired</span>
      ) : (
        <NumberFlowGroup>
          <span className={s.inspectorCountdownNums}>
            {hours > 0 && (
              <>
                <NumberFlow value={hours} trend={-1} suffix="h" />
                <span aria-hidden="true">{"\u00A0"}</span>
              </>
            )}
            <NumberFlow
              value={minutes}
              trend={-1}
              format={{ minimumIntegerDigits: hours > 0 ? 2 : 1 }}
              suffix="m"
            />
            {hours === 0 && (
              <>
                <span aria-hidden="true">{"\u00A0"}</span>
                <NumberFlow
                  value={seconds}
                  trend={-1}
                  format={{ minimumIntegerDigits: 2 }}
                  suffix="s"
                />
              </>
            )}
          </span>
        </NumberFlowGroup>
      )}
    </span>
  );
}

function TableInspectorContent({
  table,
  formatName,
  activeLobbyId,
  joiningId,
  leavingId,
  onJoin,
  onReturn,
  onLeave,
}: {
  table: TableSummary;
  formatName: string | null;
  activeLobbyId: string | null;
  joiningId: string | null;
  leavingId: string | null;
  onJoin: (table: TableSummary) => void;
  onReturn: (table: TableSummary) => void;
  onLeave: (table: TableSummary) => void;
}): ReactElement {
  const expiresMs = lobbyExpiryMs(table);
  const entryCoins = totalEntryCoins(table);
  const prizePoolCoins = totalPrizePoolCoins(table);
  const isOwnActiveLobby = activeLobbyId === table.id || table.isMember;
  const blockedByOtherLobby = Boolean(activeLobbyId && !isOwnActiveLobby);
  const isFull = table.filledSeats >= table.targetSeats;
  const isJoining = joiningId === table.id;
  const isLeaving = leavingId === table.id;

  const visibleSeatCount = Math.min(table.targetSeats, 8);
  const rosterSlots = Array.from(
    { length: visibleSeatCount },
    (_, index) => table.participantsPreview[index] ?? null,
  );

  const isLimited = table.cardSource !== "constructed";
  const ownershipText = isLimited
    ? limitedOwnershipLabel(table.limitedOwnership)
    : null;

  const formatParts: string[] = [];
  if (isLimited) {
    if (table.setName) formatParts.push(table.setName);
    formatParts.push(cardSourceLabel(table.cardSource));
    if (ownershipText) formatParts.push(ownershipText);
  } else {
    formatParts.push(table.cardPoolName ?? formatName ?? cardSourceLabel(table.cardSource));
    if (table.commanderBracket !== null) {
      formatParts.push(`B${table.commanderBracket}`);
    }
  }
  const formatText = formatParts.join(" · ");

  const structureText = structureLabel(
    table.tournamentStructure,
    table.totalRounds,
  );

  const variantParts: string[] = [tableProfileLabel(table.tableProfileKey)];
  if (table.planechaseEnabled) variantParts.push("Planechase");
  if (table.conspiracyEnabled) variantParts.push("Conspiracy");
  if (table.isTwoHeadedGiant && table.tableProfileKey !== "two_headed_giant") {
    variantParts.push("Two-Headed Giant");
  }
  if (table.rangeOfInfluence !== null) {
    variantParts.push(`Range ${table.rangeOfInfluence}`);
  }
  const variantText = variantParts.join(" · ");

  const optionTags: string[] = [];
  if (table.isRanked) optionTags.push("Ranked");
  if (table.allowCustomCards) optionTags.push("Custom Cards");
  if (table.shareHostDecks) optionTags.push("Shared Decks");

  const packRequirement =
    isLimited && table.packMixLabel
      ? table.packFundingMode === "host_funded"
        ? `${table.packMixLabel} (Host funded)`
        : table.packMixLabel
      : isLimited && table.requiredProductQty > 0
        ? table.packFundingMode === "host_funded"
          ? `${table.requiredProductQty} ${table.requiredProductQty === 1 ? "pack" : "packs"} (Host funded)`
          : `${table.requiredProductQty} ${table.requiredProductQty === 1 ? "pack" : "packs"}`
        : null;

  const showEntryRow =
    table.playMode === "collection" || entryCoins > 0 || packRequirement !== null;
  const hasPrizeSlots = (table.prizeSlotCount ?? 0) > 0;
  const showPrizeRow =
    table.playMode === "collection" || prizePoolCoins > 0 || hasPrizeSlots;

  const eyebrow = isOwnActiveLobby
    ? "Active Lobby"
    : table.visibility === "invite_only"
      ? "Invited"
      : table.origin !== "player"
        ? "Scheduled Event"
        : table.visibility === "friends_only" || table.hasFriendInLobby
          ? "With Friends"
          : table.playMode === "open"
            ? "Open Play"
            : "Collection Play";

  const canJoin = !blockedByOtherLobby && !isFull && table.state === "lobby";

  return (
    <div className={s.inspectorBody}>
      <div className={stageStyles.inspectorHeader}>
        <div className={s.inspectorTopRow}>
          <p className={stageStyles.inspectorEyebrow}>{eyebrow}</p>
          {table.state === "lobby" && expiresMs !== null && (
            <InspectorCountdown expiresMs={expiresMs} />
          )}
        </div>
        <h2 className={stageStyles.inspectorTitle}>{table.title}</h2>
      </div>

      <div className={s.inspectorDivider} aria-hidden="true" />

      <div className={s.inspectorSection}>
        <div className={s.sectionLabelRow}>
          <span>Seats</span>
          <span className={s.sectionLabelValue}>
            {table.filledSeats} of {table.targetSeats}
          </span>
        </div>
        <div className={s.rosterList}>
          {rosterSlots.map((slot, idx) => (
            <div key={slot?.id ?? `open-${idx}`} className={s.rosterItem}>
              {slot ? (
                <>
                  <TableSeatAvatar
                    accountId={slot.accountId}
                    isBot={slot.controllerKind === "ai"}
                    aiTier={slot.aiTier}
                    diameter={34}
                  />
                  <span
                    className={s.seatName}
                    data-self={slot.isSelf ? "true" : undefined}
                  >
                    {slot.isSelf ? "You" : slot.username}
                  </span>
                </>
              ) : (
                <>
                  <span className={s.seatOpenCircle} aria-hidden="true">+</span>
                  <span className={s.seatName} data-open="true">
                    Open
                  </span>
                </>
              )}
            </div>
          ))}
        </div>
      </div>

      <div className={s.inspectorDivider} aria-hidden="true" />

      <dl className={s.ledger}>
        <div className={s.ledgerRow}>
          <dt className={s.ledgerKey}>Format</dt>
          <dd className={s.ledgerVal}>{formatText}</dd>
        </div>
        <div className={s.ledgerRow}>
          <dt className={s.ledgerKey}>Structure</dt>
          <dd className={s.ledgerVal}>{structureText}</dd>
        </div>
        <div className={s.ledgerRow}>
          <dt className={s.ledgerKey}>Game Mode</dt>
          <dd className={s.ledgerVal}>{variantText}</dd>
        </div>
        {showEntryRow && (
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Entry</dt>
            <dd className={s.ledgerVal}>
              {packRequirement && entryCoins > 0 ? (
                <>
                  <span>{packRequirement}</span>
                  <span aria-hidden="true">·</span>
                  <InlineCoin amount={entryCoins} />
                </>
              ) : packRequirement ? (
                packRequirement
              ) : entryCoins > 0 ? (
                <InlineCoin amount={entryCoins} />
              ) : (
                "Free"
              )}
            </dd>
          </div>
        )}
        {showPrizeRow && (
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Prizes</dt>
            <dd className={s.ledgerVal}>
              {prizePoolCoins > 0 || hasPrizeSlots ? (
                <PrizeSummaryInline table={table} />
              ) : (
                "None"
              )}
            </dd>
          </div>
        )}
        {optionTags.length > 0 && (
          <div className={s.ledgerRow}>
            <dt className={s.ledgerKey}>Rules</dt>
            <dd className={s.ledgerVal}>{optionTags.join(" · ")}</dd>
          </div>
        )}
      </dl>

      <div className={s.inspectorActions}>
        {isOwnActiveLobby ? (
          <>
            <button
              type="button"
              className={`${stageStyles.primaryPillAction} ${s.ctaButton}`}
              onClick={() => onReturn(table)}
            >
              <span>Return to lobby</span>
              <ArrowRight className={s.ctaArrow} aria-hidden="true" />
            </button>
            <ActionButton
              treatment="form"
              className={s.fullWidthAction}
              pending={isLeaving}
              onClick={() => onLeave(table)}
            >
              {table.isHost ? "Cancel lobby" : "Leave lobby"}
            </ActionButton>
          </>
        ) : (
          <ActionButton
            emphasis="primary"
            treatment="form"
            className={`${stageStyles.primaryPillAction} ${s.ctaButton}`}
            pending={isJoining}
            disabled={!canJoin}
            onClick={() => onJoin(table)}
          >
            <span>
              {blockedByOtherLobby
                ? "Already in a lobby"
                : isFull
                  ? "Table full"
                  : table.visibility === "friends_only" || table.visibility === "invite_only"
                    ? "Join invited table"
                    : "Join table"}
            </span>
            {canJoin && <ArrowRight className={s.ctaArrow} aria-hidden="true" />}
          </ActionButton>
        )}
      </div>
    </div>
  );
}

export function TablesBrowserPage({
  mode,
  tables,
  selectedId,
  onSelectTable,
  formatNameById,
  activeLobbyId,
  loading,
  loadError = false,
  joiningId,
  leavingId,
  onRetryLoad,
  onOpenHostDialog,
  onJoinTable,
  onReturnToLobby,
  onLeaveLobby,
}: {
  mode: EventPlayMode;
  tables: readonly TableSummary[];
  selectedId: string | null;
  onSelectTable: (id: string) => void;
  formatNameById: ReadonlyMap<string, string>;
  activeLobbyId: string | null;
  loading: boolean;
  loadError?: boolean;
  joiningId: string | null;
  leavingId: string | null;
  onRetryLoad?: () => void;
  onOpenHostDialog: () => void;
  onJoinTable: (table: TableSummary) => void;
  onReturnToLobby: (table: TableSummary) => void;
  onLeaveLobby: (table: TableSummary) => void;
}): ReactElement {
  const layout = useShellLayout();
  const [query, setQuery] = useQueryStates(TABLE_QUERY_PARSERS, {
    history: "replace",
  });
  const deferredSearch = useDeferredValue(query.q);
  const [mobileInspectId, setMobileInspectId] = useState<string | null>(null);
  const [pinnedTableId, setPinnedTableId] = useState<string | null>(null);

  const formatOptions = useMemo<SelectOption[]>(() => {
    const seen = new Map<string, string>();
    const custom = new Map<
      string,
      { id: string; name: string; baseName?: string }
    >();
    for (const table of tables) {
      if (table.cardPoolId && table.cardPoolName) {
        const baseName = table.formatId && formatNameById.get(table.formatId);
        custom.set(table.cardPoolId, {
          id: table.cardPoolId,
          name: table.cardPoolName,
          ...(baseName ? { baseName } : {}),
        });
        continue;
      }
      if (table.formatId) {
        const name = formatNameById.get(table.formatId);
        if (name) seen.set(table.formatId, name);
      }
    }
    return [
      { value: "all", label: "All formats" },
      ...Array.from(seen.entries())
        .sort((a, b) => a[1].localeCompare(b[1]))
        .map(([value, label]) => formatOption(label, value)),
      ...customFormatOptions(
        Array.from(custom.values()),
        Array.from(seen.values(), (name) => ({ name })),
      ).map((choice, index) => ({ ...choice, dividerBefore: index === 0 })),
    ];
  }, [tables, formatNameById]);

  const hasActiveFilter =
    deferredSearch.trim().length > 0 ||
    query.format !== "all" ||
    query.type !== "all";

  const filtered = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    return tables.filter((table) => {
      if (query.format !== "all" && (table.cardPoolName ? table.cardPoolId : table.formatId) !== query.format) return false;
      if (query.type !== "all" && table.cardSource !== query.type) return false;
      if (q) {
        const fmt =
          table.cardPoolName ??
          (table.formatId ? formatNameById.get(table.formatId) : "") ??
          "";
        const hay =
          `${table.title} ${table.hostUsername} ${fmt} ${cardSourceLabel(table.cardSource)}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [tables, deferredSearch, query.format, query.type, formatNameById]);

  const activeLobby = useMemo(() => {
    const matchInFiltered = filtered.find(
      (t) => t.id === activeLobbyId || t.isMember,
    );
    if (matchInFiltered) return matchInFiltered;
    if (hasActiveFilter) return null;
    return tables.find((t) => t.id === activeLobbyId || t.isMember) ?? null;
  }, [filtered, tables, activeLobbyId, hasActiveFilter]);

  const invitedTables = useMemo(
    () =>
      filtered.filter(
        (t) => t.id !== activeLobby?.id && t.visibility === "invite_only",
      ),
    [filtered, activeLobby],
  );

  const friendsTables = useMemo(
    () =>
      filtered.filter(
        (t) =>
          t.id !== activeLobby?.id &&
          t.origin === "player" &&
          t.visibility !== "invite_only" &&
          (t.visibility === "friends_only" ||
            (t.visibility === "open" && t.hasFriendInLobby)),
      ),
    [filtered, activeLobby],
  );

  const scheduledTables = useMemo(
    () =>
      filtered.filter(
        (t) =>
          t.id !== activeLobby?.id &&
          t.origin !== "player" &&
          t.visibility !== "invite_only",
      ),
    [filtered, activeLobby],
  );

  const openTables = useMemo(
    () =>
      filtered.filter(
        (t) =>
          t.id !== activeLobby?.id &&
          t.origin === "player" &&
          t.visibility === "open" &&
          !t.hasFriendInLobby,
      ),
    [filtered, activeLobby],
  );

  const orderedTables = useMemo(
    () => [
      ...(activeLobby ? [activeLobby] : []),
      ...invitedTables,
      ...friendsTables,
      ...scheduledTables,
      ...openTables,
    ],
    [activeLobby, invitedTables, friendsTables, scheduledTables, openTables],
  );

  const selectedTable = useMemo(() => {
    if (selectedId) {
      const match = orderedTables.find((t) => t.id === selectedId);
      if (match) return match;
    }
    if (pinnedTableId) {
      const pinned = orderedTables.find((t) => t.id === pinnedTableId);
      if (pinned) return pinned;
    }
    return orderedTables[0] ?? null;
  }, [orderedTables, selectedId, pinnedTableId]);

  useEffect(() => {
    if (selectedTable && pinnedTableId !== selectedTable.id) {
      setPinnedTableId(selectedTable.id);
    }
  }, [selectedTable, pinnedTableId]);

  const selectedFormatName =
    selectedTable?.formatId
      ? (formatNameById.get(selectedTable.formatId) ?? null)
      : null;
  const selectedBackdropArtUrl = useTableBackdropArt(
    selectedTable,
    selectedFormatName,
  );

  const handleSelect = useCallback(
    (table: TableSummary) => {
      setPinnedTableId(table.id);
      onSelectTable(table.id);
      if (layout === "compact") {
        setMobileInspectId(table.id);
      }
    },
    [onSelectTable, layout],
  );

  const hasTables = orderedTables.length > 0;
  const hostDisabled = Boolean(activeLobbyId);
  const groupCount =
    (activeLobby ? 1 : 0) +
    (invitedTables.length > 0 ? 1 : 0) +
    (friendsTables.length > 0 ? 1 : 0) +
    (scheduledTables.length > 0 ? 1 : 0) +
    (openTables.length > 0 ? 1 : 0);
  const showOpenGroupHeader = groupCount > 1;

  return (
    <div className={stageStyles.page}>
      <div className={s.toolbar}>
        <div className={s.searchField}>
          <TextField
            label="Search tables"
            hideLabel
            type="search"
            treatment="toolbar"
            placeholder="Search tables, hosts, formats…"
            value={query.q}
            onValueChange={(value) => void setQuery({ q: value })}
          />
        </div>

        <div className={mode === "open" ? s.formatSelect : s.filterSelect}>
          <SelectMenu
            label="Format"
            variant="toolbar"
            searchable={isLongOptionList(formatOptions.length - 1)}
            value={query.format}
            options={formatOptions}
            onValueChange={(value) => void setQuery({ format: value })}
          />
        </div>

        <div className={s.filterSelect}>
          <SelectMenu
            label="Type"
            variant="toolbar"
            value={query.type}
            options={TYPE_OPTIONS}
            onValueChange={(value) => void setQuery({ type: value })}
          />
        </div>

        <div className={s.toolbarSpacer} />

        <ActionButton
          emphasis="primary"
          treatment="toolbar"
          className={s.toolbarAction}
          icon={hostDisabled ? undefined : <Plus size={16} />}
          disabled={hostDisabled}
          title={
            hostDisabled
              ? "Leave your active lobby before creating another table"
              : undefined
          }
          data-ui-sound="menu"
          onClick={onOpenHostDialog}
        >
          {hostDisabled ? "In active lobby" : "Create table"}
        </ActionButton>
      </div>

      <div className={hasTables ? stageStyles.splitGrid : stageStyles.splitGridSolo}>
        {hasTables ? (
          <>
            <section className={s.boardCard} aria-label="Tables directory" role="table">
              <div className={s.boardHead} role="row">
                <span role="columnheader">Table</span>
                <span className={s.boardHeadEnd} role="columnheader">Seats</span>
                <span className={s.boardHeadDesktopOnly} role="columnheader">
                  {mode === "collection" ? "Entry" : "Host"}
                </span>
              </div>

              <div className={s.boardBody} role="rowgroup" tabIndex={0}>
                {activeLobby && (
                  <>
                    <div className={s.groupDivider} role="presentation">
                      Active
                    </div>
                    <TableRowItem
                      table={activeLobby}
                      formatName={
                        activeLobby.formatId
                          ? (formatNameById.get(activeLobby.formatId) ?? null)
                          : null
                      }
                      selected={selectedTable?.id === activeLobby.id}
                      isActive
                      leaving={leavingId === activeLobby.id}
                      onSelect={onReturnToLobby}
                      onLeaveLobby={onLeaveLobby}
                    />
                  </>
                )}

                {invitedTables.length > 0 && (
                  <>
                    <div className={s.groupDivider} role="presentation">
                      Invited · {invitedTables.length}
                    </div>
                    {invitedTables.map((table) => (
                      <TableRowItem
                        key={table.id}
                        table={table}
                        formatName={
                          table.formatId
                            ? (formatNameById.get(table.formatId) ?? null)
                            : null
                        }
                        selected={selectedTable?.id === table.id}
                        isActive={false}
                        onSelect={handleSelect}
                      />
                    ))}
                  </>
                )}

                {friendsTables.length > 0 && (
                  <>
                    <div className={s.groupDivider} role="presentation">
                      With Friends · {friendsTables.length}
                    </div>
                    {friendsTables.map((table) => (
                      <TableRowItem
                        key={table.id}
                        table={table}
                        formatName={
                          table.formatId
                            ? (formatNameById.get(table.formatId) ?? null)
                            : null
                        }
                        selected={selectedTable?.id === table.id}
                        isActive={false}
                        onSelect={handleSelect}
                      />
                    ))}
                  </>
                )}

                {scheduledTables.length > 0 && (
                  <>
                    <div className={s.groupDivider} role="presentation">
                      Scheduled Event · {scheduledTables.length}
                    </div>
                    {scheduledTables.map((table) => (
                      <TableRowItem
                        key={table.id}
                        table={table}
                        formatName={
                          table.formatId
                            ? (formatNameById.get(table.formatId) ?? null)
                            : null
                        }
                        selected={selectedTable?.id === table.id}
                        isActive={false}
                        onSelect={handleSelect}
                      />
                    ))}
                  </>
                )}

                {openTables.length > 0 && (
                  <>
                    {showOpenGroupHeader && (
                      <div className={s.groupDivider} role="presentation">
                        Open Tables · {openTables.length}
                      </div>
                    )}
                    {openTables.map((table) => (
                      <TableRowItem
                        key={table.id}
                        table={table}
                        formatName={
                          table.formatId
                            ? (formatNameById.get(table.formatId) ?? null)
                            : null
                        }
                        selected={selectedTable?.id === table.id}
                        isActive={false}
                        onSelect={handleSelect}
                      />
                    ))}
                  </>
                )}
              </div>
            </section>

            {selectedTable && (
              <InspectorStage
                label="Selected table details"
                backdropArtUrl={selectedBackdropArtUrl}
                selectionKey={selectedTable.id}
              >
                <TableInspectorContent
                  table={selectedTable}
                  formatName={selectedFormatName}
                  activeLobbyId={activeLobbyId}
                  joiningId={joiningId}
                  leavingId={leavingId}
                  onJoin={onJoinTable}
                  onReturn={onReturnToLobby}
                  onLeave={onLeaveLobby}
                />
              </InspectorStage>
            )}
          </>
        ) : loading ? (
          <StageEmpty>
            <EmblemLoader label="Loading tables" />
          </StageEmpty>
        ) : (
          <StageEmpty>
            <EmptyState
              illustration="tables"
              title={
                loadError
                  ? "Couldn’t load tables"
                  : hasActiveFilter
                    ? "No matching tables"
                    : "No open tables yet"
              }
              {...(loadError && onRetryLoad
                ? {
                    action: (
                      <ActionButton
                        treatment="compact-form"
                        onClick={onRetryLoad}
                      >
                        Retry
                      </ActionButton>
                    ),
                  }
                : !loadError && !hostDisabled
                  ? {
                      action: (
                        <ActionButton
                          treatment="compact-form"
                          data-ui-sound="menu"
                          onClick={onOpenHostDialog}
                        >
                          Create table
                        </ActionButton>
                      ),
                    }
                  : {})}
            />
          </StageEmpty>
        )}
      </div>

      {layout === "compact" && selectedTable && (
        <Dialog
          open={mobileInspectId === selectedTable.id && selectedId === selectedTable.id}
          chrome="bare"
          title={selectedTable.title}
          className={`${eventDialog.shell} ${s.inspectDialog}`}
          onClose={() => setMobileInspectId(null)}
        >
          <TableInspectorContent
            table={selectedTable}
            formatName={
              selectedTable.formatId
                ? (formatNameById.get(selectedTable.formatId) ?? null)
                : null
            }
            activeLobbyId={activeLobbyId}
            joiningId={joiningId}
            leavingId={leavingId}
            onJoin={(t) => {
              setMobileInspectId(null);
              onJoinTable(t);
            }}
            onReturn={(t) => {
              setMobileInspectId(null);
              onReturnToLobby(t);
            }}
            onLeave={(t) => {
              setMobileInspectId(null);
              onLeaveLobby(t);
            }}
          />
        </Dialog>
      )}
    </div>
  );
}
