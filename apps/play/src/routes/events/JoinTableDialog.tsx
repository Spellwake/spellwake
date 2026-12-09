import { useEffect, useMemo, useState, type ReactElement } from "react";
import {
  classifyMtgjsonProductLine,
  productLineToModelKind,
} from "@spellwake/sealed-products";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  QuantityStepper,
  SelectMenu,
  type SelectOption,
} from "@spellwake/ui";
import { ArrowRight, CircleAlert, X } from "@spellwake/ui/icons";
import { SetBadge } from "../../components/SetBadge";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { SealedProductStill } from "../packs/SealedProductStill";
import type { LimitedPackOption } from "./HostTableDialog";
import type { LobbyDeckOption } from "./TableLobbyView";
import {
  cardSourceLabel,
  limitedOwnershipLabel,
  totalEntryCoins,
  type TableSummary,
} from "./tables-types";
import * as tl from "./table-lobby.css";
import * as s from "./join-table-dialog.css";

export interface JoinTableConfirmPayload {
  ownedPacksToUse: number;
  deckRevisionId: string | null;
  poolId: string | null;
}

/**
 * Compact confirmation dialog for joining a player-hosted table.
 * Matches HostTableDialog's entry breakdown and pack presentation, lets players
 * bring owned packs to reduce coin entry, and uses the same searchable deck
 * selector as TableLobbyView for Constructed tables.
 */
export function JoinTableDialog({
  table,
  formatName,
  packs,
  ownDecks,
  coinBalance = null,
  joining,
  onClose,
  onOpenDecks,
  onConfirm,
}: {
  table: TableSummary | null;
  formatName: string | null;
  packs: readonly LimitedPackOption[];
  ownDecks: readonly LobbyDeckOption[];
  coinBalance?: number | null;
  joining: boolean;
  onClose: () => void;
  onOpenDecks: (playMode: "open" | "collection") => void;
  onConfirm: (table: TableSummary, payload: JoinTableConfirmPayload) => void;
}): ReactElement {
  const isConstructed = table?.cardSource === "constructed";
  const isSealed =
    table?.cardSource === "sealed_deck" ||
    table?.cardSource === "prerelease_sealed";
  const isPackLimited =
    table !== null &&
    (table.cardSource === "booster_draft" || isSealed);

  const matchedPack = useMemo(() => {
    if (!table || !isPackLimited) return null;
    if (table.requiredSealedProductId) {
      const exact = packs.find((p) => p.id === table.requiredSealedProductId);
      if (exact) return exact;
    }
    if (table.setName) {
      const bySet = packs.find(
        (p) =>
          p.setName?.toLowerCase() === table.setName?.toLowerCase() ||
          p.setCode.toLowerCase() === table.setName?.toLowerCase(),
      );
      if (bySet) return bySet;
    }
    return null;
  }, [isPackLimited, packs, table]);

  const requiredQty =
    table && isPackLimited && table.packFundingMode !== "host_funded"
      ? Math.max(0, table.requiredProductQty)
      : 0;
  const unitPackCoins =
    matchedPack?.unitCoins ?? table?.entryProductUnitCoins ?? 0;
  const ownedPackCount = matchedPack?.ownedQuantity ?? 0;
  const maxSubsidizablePacks =
    table?.playMode === "collection" && requiredQty > 0
      ? Math.min(requiredQty, ownedPackCount)
      : 0;
  const showPackSubsidy =
    table?.playMode === "collection" &&
    isPackLimited &&
    table.packFundingMode !== "host_funded" &&
    requiredQty > 0;

  const baseTotalCoins = table ? totalEntryCoins(table) : 0;
  const guaranteedPackCoins = showPackSubsidy ? requiredQty * unitPackCoins : 0;
  const nonPackCoins = Math.max(0, baseTotalCoins - guaranteedPackCoins);

  const eligibleDecks = useMemo(() => {
    if (!table || !isConstructed) return [];
    if (!table.formatId) return ownDecks;
    return ownDecks.filter((d) => d.formatId === table.formatId);
  }, [isConstructed, ownDecks, table]);

  const [ownedPacksToUse, setOwnedPacksToUse] = useState(0);
  const [selectedDeckRevId, setSelectedDeckRevId] = useState<string>("");

  // Reset defaults whenever the target table or owned pack count loads.
  useEffect(() => {
    if (!table) return;
    setOwnedPacksToUse(maxSubsidizablePacks);
  }, [table?.id, maxSubsidizablePacks]);

  useEffect(() => {
    if (!table || !isConstructed) {
      setSelectedDeckRevId("");
      return;
    }
    setSelectedDeckRevId((prev) =>
      eligibleDecks.some((d) => d.revisionId === prev)
        ? prev
        : (eligibleDecks[0]?.revisionId ?? ""),
    );
  }, [eligibleDecks, isConstructed, table?.id]);

  const clampedOwnedPacks = Math.max(
    0,
    Math.min(maxSubsidizablePacks, ownedPacksToUse),
  );
  const packSubsidyCoins = clampedOwnedPacks * unitPackCoins;
  const netCoinsDue = Math.max(0, baseTotalCoins - packSubsidyCoins);

  const missingValidDeck =
    Boolean(table) && isConstructed && eligibleDecks.length === 0;
  const insufficientCoins =
    typeof coinBalance === "number" &&
    netCoinsDue > 0 &&
    coinBalance < netCoinsDue;
  const canConfirm = !missingValidDeck && !insufficientCoins;

  const deckOptions = useMemo<SelectOption[]>(
    () =>
      eligibleDecks.map((d) => ({
        value: d.revisionId,
        label: d.name,
        ...(d.formatName ? { secondary: d.formatName } : {}),
        ...(d.showcaseArtUrl
          ? {
              leading: (
                <img
                  src={d.showcaseArtUrl}
                  alt=""
                  aria-hidden="true"
                  className={tl.deckOptionArt}
                />
              ),
            }
          : {}),
      })),
    [eligibleDecks],
  );

  const ownership =
    table && !isConstructed
      ? limitedOwnershipLabel(table.limitedOwnership)
      : null;

  const metaParts: string[] = [];
  if (table) {
    metaParts.push(table.title);
    metaParts.push(
      isConstructed
        ? (formatName ?? "Constructed")
        : cardSourceLabel(table.cardSource),
    );
    metaParts.push(`${table.filledSeats}/${table.targetSeats} seats`);
    if (ownership) metaParts.push(ownership);
  }

  const resolvedSetCode =
    matchedPack?.setCode ??
    table?.setCode ??
    (table?.packMixLabel && !table.packMixLabel.includes("/")
      ? table.packMixLabel
      : null);
  const resolvedPackName =
    matchedPack?.title ??
    (table?.setName ? `${table.setName} Play Booster` : "Event Booster");
  const productLine = classifyMtgjsonProductLine(
    undefined,
    undefined,
    resolvedPackName,
  );
  const modelKind = productLineToModelKind(productLine);
  const requiredFormatLabel = formatName ?? "eligible";

  function handleConfirm() {
    if (!table || !canConfirm) return;
    onConfirm(table, {
      ownedPacksToUse: clampedOwnedPacks,
      deckRevisionId: isConstructed && selectedDeckRevId ? selectedDeckRevId : null,
      poolId: matchedPack?.poolId ?? null,
    });
  }

  return (
    <Dialog
      open={table !== null}
      onClose={onClose}
      title="Join Table"
      className={s.dialog}
      actions={
        <div className={s.footerBar}>
          <div className={s.dueGroup}>
            {netCoinsDue > 0 && (
              <>
                <span className={s.dueLabel}>Due now</span>
                <div className={s.dueValueRow}>
                  <CoinAmount
                    amount={netCoinsDue}
                    iconSrc={COIN_ICON_SRC}
                    className={
                      insufficientCoins
                        ? `${tl.entryEstimateCoin} ${s.dueCoinInsufficient}`
                        : tl.entryEstimateCoin
                    }
                  />
                  {packSubsidyCoins > 0 && baseTotalCoins > 0 && (
                    <span className={s.dueStrike}>
                      {baseTotalCoins.toLocaleString()}
                    </span>
                  )}
                </div>
              </>
            )}
          </div>
          <div className={s.footerActions}>
            {missingValidDeck && table ? (
              <ActionButton
                treatment="compact-form"
                onClick={() => {
                  onClose();
                  onOpenDecks(table.playMode);
                }}
              >
                Open Decks
              </ActionButton>
            ) : (
              <ActionButton treatment="compact-form" onClick={onClose}>
                Cancel
              </ActionButton>
            )}
            <ActionButton
              emphasis="primary"
              treatment="form"
              pending={joining}
              disabled={!canConfirm}
              onClick={handleConfirm}
            >
              <span>{netCoinsDue > 0 ? "Pay & Join" : "Join table"}</span>
              {canConfirm && <ArrowRight size={15} aria-hidden="true" />}
            </ActionButton>
          </div>
        </div>
      }
    >
      {table && (
        <div className={s.body}>
          <p className={s.subtitle}>{metaParts.join(" · ")}</p>

          <div className={s.entrySummaryRow}>
            <span>Entry fee</span>
            <span className={tl.entryFeeValueGroup}>
              {baseTotalCoins > 0 ? (
                <CoinAmount
                  amount={baseTotalCoins}
                  iconSrc={COIN_ICON_SRC}
                  className={tl.entryEstimateCoin}
                />
              ) : (
                <span className={s.freeLabel}>Free</span>
              )}
              {showPackSubsidy && (
                <span className={tl.entryBreakdownInline}>
                  <span>(</span>
                  <span className={tl.entryBreakdownPart}>
                    <span>{requiredQty}</span>
                    <X size={9} aria-hidden="true" />
                    {resolvedSetCode ? (
                      <span className={tl.entryBreakdownSetWrap}>
                        <SetBadge
                          setCode={resolvedSetCode}
                          setName={matchedPack?.setName ?? resolvedPackName}
                          size="md"
                        />
                      </span>
                    ) : (
                      <span>packs</span>
                    )}
                  </span>
                  {nonPackCoins > 0 && (
                    <span className={tl.entryBreakdownPart}>
                      <span className={tl.entryBreakdownOp}>+</span>
                      <span>{nonPackCoins.toLocaleString()}</span>
                      <img
                        src={COIN_ICON_SRC}
                        alt="Spellwake coins"
                        className={tl.entryBreakdownCoinIcon}
                      />
                    </span>
                  )}
                  <span>)</span>
                </span>
              )}
            </span>
          </div>

          {showPackSubsidy && (
            <>
              <div className={tl.packTrayWell}>
                <div className={tl.packTrayHeader}>
                  <span className={tl.packTrayTitle}>Bring your own packs</span>
                </div>
                <div className={s.packRowCard}>
                  <div className={s.rowLeft}>
                    <div className={s.packStillWrap}>
                      <SealedProductStill
                        eager
                        fillHeight={modelKind === "booster_pack"}
                        className={tl.packStillBox}
                        setCode={resolvedSetCode ?? "MTG"}
                        setName={matchedPack?.setName ?? resolvedPackName}
                        title={resolvedPackName}
                        productLine={productLine}
                        modelKind={modelKind}
                      />
                    </div>
                    <div className={s.packTextGroup}>
                      <div className={s.rowName}>{resolvedPackName}</div>
                      <div className={s.rowMeta}>
                        <span>{`Up to ${requiredQty}`}</span>
                        {unitPackCoins > 0 && (
                          <>
                            <span>·</span>
                            <span>{unitPackCoins.toLocaleString()}</span>
                            <img
                              src={COIN_ICON_SRC}
                              alt="Spellwake coins"
                              className={s.inlineCoinIcon}
                            />
                            <span>each</span>
                          </>
                        )}
                      </div>
                    </div>
                  </div>
                  <div className={s.rowRight}>
                    <span
                      className={
                        packSubsidyCoins > 0 ? s.creditPositive : s.creditZero
                      }
                    >
                      <span>
                        {packSubsidyCoins > 0
                          ? `-${packSubsidyCoins.toLocaleString()}`
                          : "0"}
                      </span>
                      <img
                        src={COIN_ICON_SRC}
                        alt="Spellwake coins"
                        className={s.inlineCoinIcon}
                      />
                    </span>
                    <QuantityStepper
                      treatment="pill"
                      value={clampedOwnedPacks}
                      min={0}
                      max={maxSubsidizablePacks}
                      disabled={joining || maxSubsidizablePacks === 0}
                      ariaLabel={`Use owned ${resolvedPackName}`}
                      onChange={setOwnedPacksToUse}
                    />
                  </div>
                </div>
              </div>

              {nonPackCoins > 0 && (
                <div className={s.remainderRow}>
                  <span>Remainder fee</span>
                  <CoinAmount
                    amount={nonPackCoins}
                    iconSrc={COIN_ICON_SRC}
                    className={s.remainderCoin}
                  />
                </div>
              )}
            </>
          )}

          {isConstructed && (
            <div className={s.deckSection}>
              <div className={s.deckHeaderRow}>
                <span className={tl.packTrayTitle}>Deck</span>
                <span className={s.deckFormatTag}>
                  {formatName ?? "Constructed"}
                </span>
              </div>
              {missingValidDeck ? (
                <div className={s.deckError} role="alert">
                  <CircleAlert
                    size={16}
                    className={s.deckErrorIcon}
                    aria-hidden="true"
                  />
                  <div>
                    <p className={s.deckErrorTitle}>
                      No eligible {requiredFormatLabel} deck
                    </p>
                    <p className={s.deckErrorBody}>
                      Make sure you have a valid {requiredFormatLabel} deck
                      before joining this table.
                    </p>
                  </div>
                </div>
              ) : (
                <SelectMenu
                  label="Deck"
                  searchable
                  searchPlaceholder="Search decks…"
                  placeholder="Select a deck…"
                  options={deckOptions}
                  value={selectedDeckRevId}
                  onValueChange={setSelectedDeckRevId}
                />
              )}
            </div>
          )}
        </div>
      )}
    </Dialog>
  );
}
