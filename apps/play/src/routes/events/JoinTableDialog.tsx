import { PoolDetails, useEligibleDecks } from "../pools/CardPools";
import { useEffect, useMemo, useState, type ReactElement } from "react";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
} from "@spellwake/sealed-products";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  QuantityStepper,
} from "@spellwake/ui";
import { ArrowRight, CircleAlert, X } from "@spellwake/ui/icons";
import { SetBadge } from "../../components/SetBadge";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { SealedProductStill } from "../packs/SealedProductStill";
import type { LimitedPackOption } from "./HostTableDialog";
import { PrizeSummaryInline } from "./PrizeBreakdown";
import type { LobbyDeckOption } from "./TableLobbyView";
import { TableDeckPicker } from "./TableDeckPicker";
import {
  cardSourceLabel,
  limitedOwnershipLabel,
  totalEntryCoins,
  totalPrizePoolCoins,
  type TableSummary,
} from "./tables-types";
import * as tl from "./table-lobby.css";
import * as s from "./join-table-dialog.css";

export interface JoinTableConfirmPayload {
  ownedPacksToUse: number;
  ownedPackMix?: Record<string, number>;
  deckRevisionId: string | null;
  poolId: string | null;
}

/** Open Play guests may take a seat without a deck and borrow one from the host. */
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
    table !== null && (table.cardSource === "booster_draft" || isSealed);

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

  const multiPackLines = useMemo(() => {
    if (
      !table ||
      !isPackLimited ||
      table.packFundingMode === "host_funded" ||
      !table.packMix ||
      table.packMix.length <= 1
    ) {
      return [];
    }
    return table.packMix.map((entry) => {
      const matched =
        packs.find((p) => p.id === entry.sealedProductId) ??
        packs.find(
          (p) => p.setCode.toUpperCase() === entry.setCode.toUpperCase(),
        );
      const reqQty = Math.max(
        1,
        entry.perPlayerQuantity ??
          Math.max(
            1,
            Math.round(entry.quantity / Math.max(1, table.targetSeats)),
          ),
      );
      const unitCoins =
        matched?.unitCoins ??
        entry.unitCoins ??
        table.entryProductUnitCoins ??
        0;
      const ownedQty = matched?.ownedQuantity ?? 0;
      const title = matched?.title ?? entry.title;
      const line = classifyMtgjsonProductLine(
        entry.productLine ?? undefined,
        undefined,
        title,
      );
      const model = resolveSealedModelKind(line, title);
      return {
        sealedProductId: entry.sealedProductId || matched?.id || entry.setCode,
        setCode: entry.setCode.toUpperCase(),
        setName: matched?.setName ?? entry.setName ?? entry.setCode,
        title,
        requiredQty: reqQty,
        unitCoins,
        ownedQuantity: ownedQty,
        maxSubsidizable:
          table.playMode === "collection" ? Math.min(reqQty, ownedQty) : 0,
        productLine: line,
        modelKind: model,
      };
    });
  }, [isPackLimited, packs, table]);

  const isMultiPack = multiPackLines.length > 1;

  const requiredQty =
    table && isPackLimited && table.packFundingMode !== "host_funded"
      ? isMultiPack
        ? multiPackLines.reduce((sum, l) => sum + l.requiredQty, 0)
        : Math.max(0, table.requiredProductQty)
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
  const guaranteedPackCoins = showPackSubsidy
    ? isMultiPack
      ? multiPackLines.reduce((sum, l) => sum + l.requiredQty * l.unitCoins, 0)
      : requiredQty * unitPackCoins
    : 0;
  const nonPackCoins = Math.max(0, baseTotalCoins - guaranteedPackCoins);

  const compatible = useEligibleDecks(table?.cardPoolId, ownDecks);
  const validEligibleDecks = useMemo(() => {
    if (!table || !isConstructed) return [];
    const byFormat = table.formatId
      ? compatible.filter((d) => d.formatId === table.formatId)
      : compatible;
    return byFormat.filter((d) => !d.hasIssues);
  }, [isConstructed, compatible, table]);

  const [chosenDeck, setChosenDeck] = useState<string | null>(null);
  const deckRevisionId =
    validEligibleDecks.find((d) => d.revisionId === chosenDeck)?.revisionId ??
    validEligibleDecks[0]?.revisionId ??
    null;
  const [ownedPacksToUse, setOwnedPacksToUse] = useState(0);
  const [ownedMixMap, setOwnedMixMap] = useState<Record<string, number>>({});

  // Reset to 0 whenever the target table changes so players opt in to bringing owned packs.
  useEffect(() => {
    if (!table) return;
    setOwnedPacksToUse(0);
    setOwnedMixMap({});
    setChosenDeck(null);
  }, [table?.id]);

  const clampedOwnedMix = useMemo(() => {
    if (!isMultiPack) return undefined;
    const out: Record<string, number> = {};
    for (const line of multiPackLines) {
      const val = Math.max(
        0,
        Math.min(line.maxSubsidizable, ownedMixMap[line.sealedProductId] ?? 0),
      );
      if (val > 0) out[line.sealedProductId] = val;
    }
    return out;
  }, [isMultiPack, multiPackLines, ownedMixMap]);

  const clampedOwnedPacks = isMultiPack
    ? Object.values(clampedOwnedMix ?? {}).reduce((sum, n) => sum + n, 0)
    : Math.max(0, Math.min(maxSubsidizablePacks, ownedPacksToUse));
  const packSubsidyCoins = isMultiPack
    ? multiPackLines.reduce(
        (sum, line) =>
          sum + (clampedOwnedMix?.[line.sealedProductId] ?? 0) * line.unitCoins,
        0,
      )
    : clampedOwnedPacks * unitPackCoins;
  const netCoinsDue = Math.max(0, baseTotalCoins - packSubsidyCoins);

  const missingValidDeck =
    table?.playMode === "collection" && isConstructed && !deckRevisionId;
  const isFull = Boolean(table && table.filledSeats >= table.targetSeats);
  const insufficientCoins =
    typeof coinBalance === "number" &&
    netCoinsDue > 0 &&
    coinBalance < netCoinsDue;
  const canConfirm = !missingValidDeck && !insufficientCoins && !isFull;

  const ownership =
    table && !isConstructed
      ? limitedOwnershipLabel(table.limitedOwnership)
      : null;

  const metaParts: string[] = [];
  if (table) {
    metaParts.push(table.title);
    const kindLabel = isConstructed
      ? (formatName ?? "Constructed")
      : cardSourceLabel(table.cardSource);
    if (!table.cardPoolId && kindLabel.toLowerCase() !== table.title.toLowerCase()) {
      metaParts.push(kindLabel);
    }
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
    matchedPack?.title ?? table?.requiredProductTitle ?? table?.setName ?? "";
  const productLine = classifyMtgjsonProductLine(
    undefined,
    undefined,
    resolvedPackName,
  );
  const modelKind = resolveSealedModelKind(productLine, resolvedPackName);

  const hasPrizes =
    table !== null &&
    (totalPrizePoolCoins(table) > 0 || (table.prizeSlotCount ?? 0) > 0);
  const showEntry = !table?.cardPoolId && (showPackSubsidy || baseTotalCoins === 0);

  function handleConfirm() {
    if (!table || !canConfirm) return;
    onConfirm(table, {
      ownedPacksToUse: clampedOwnedPacks,
      ...(clampedOwnedMix && Object.keys(clampedOwnedMix).length > 0
        ? { ownedPackMix: clampedOwnedMix }
        : {}),
      deckRevisionId,
      poolId: isMultiPack ? null : (matchedPack?.poolId ?? null),
    });
  }

  return (
    <Dialog
      open={table !== null}
      onClose={onClose}
      busy={joining}
      title="Join Table"
      className={s.dialog}
      actions={
        <div className={s.footerBar}>
          <div className={s.dueGroup}>
            {baseTotalCoins > 0 && (
              <>
                <span className={s.dueLabel}>Entry cost</span>
                <div className={s.dueValueRow}>
                  {netCoinsDue > 0 ? (
                    <CoinAmount
                      amount={netCoinsDue}
                      iconSrc={COIN_ICON_SRC}
                      className={tl.entryEstimateCoin}
                    />
                  ) : (
                    <span className={s.freeLabel}>Free</span>
                  )}
                </div>
                {insufficientCoins && coinBalance !== null && (
                  <span className={s.dueLabel}>
                    Not enough coins · {coinBalance.toLocaleString()} available
                  </span>
                )}
              </>
            )}
          </div>
          <div className={s.footerActions}>
            {missingValidDeck && table ? (
              <ActionButton
                treatment="form"
                emphasis="primary"
                onClick={() => {
                  onClose();
                  onOpenDecks(table.playMode);
                }}
              >
                Open Decks
              </ActionButton>
            ) : (
              <ActionButton
                treatment="compact-form"
                disabled={joining}
                onClick={onClose}
              >
                Cancel
              </ActionButton>
            )}
            {!missingValidDeck && (
              <ActionButton
                emphasis="primary"
                treatment="form"
                pending={joining}
                pendingPlacement="center"
                disabled={!canConfirm}
                onClick={handleConfirm}
              >
                <span>
                  {isFull
                    ? "Table full"
                    : netCoinsDue > 0
                      ? "Pay & Join"
                      : "Join table"}
                </span>
                {canConfirm && <ArrowRight size={15} aria-hidden="true" />}
              </ActionButton>
            )}
          </div>
        </div>
      }
    >
      {table && (
        <div className={s.body}>
          <p className={s.subtitle}>{metaParts.join(" · ")}</p>
          {table.cardPoolId && (
            <div className={s.formatRow}>
              <span className={s.fieldLabel}>Format</span>
              <PoolDetails id={table.cardPoolId} />
            </div>
          )}
          {table.cardPoolId && deckRevisionId && <span className={s.fieldLabel}>Deck</span>}
          {table.cardPoolId && !deckRevisionId && (
            <p className={s.subtitle}>
              No eligible decks. Join to borrow one.
            </p>
          )}
          {deckRevisionId && (
            <TableDeckPicker
              decks={validEligibleDecks}
              value={deckRevisionId}
              disabled={joining}
              onChange={setChosenDeck}
            />
          )}

          {(showEntry || hasPrizes) && (
            <div className={s.summaryGroup}>
              {showEntry && (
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
                        {isMultiPack ? (
                          multiPackLines.map((line, idx) => (
                            <span
                              key={line.sealedProductId}
                              className={tl.entryBreakdownPart}
                            >
                              {idx > 0 && (
                                <span className={tl.entryBreakdownOp}>+</span>
                              )}
                              <span>{line.requiredQty}</span>
                              <X size={9} aria-hidden="true" />
                              <span className={tl.entryBreakdownSetWrap}>
                                <SetBadge
                                  setCode={line.setCode}
                                  setName={line.setName}
                                  size="md"
                                />
                              </span>
                            </span>
                          ))
                        ) : (
                          <span className={tl.entryBreakdownPart}>
                            <span>{requiredQty}</span>
                            <X size={9} aria-hidden="true" />
                            {resolvedSetCode ? (
                              <span className={tl.entryBreakdownSetWrap}>
                                <SetBadge
                                  setCode={resolvedSetCode}
                                  setName={
                                    matchedPack?.setName ?? resolvedPackName
                                  }
                                  size="md"
                                />
                              </span>
                            ) : (
                              <span>packs</span>
                            )}
                          </span>
                        )}
                        {nonPackCoins > 0 && (
                          <span className={tl.entryBreakdownPart}>
                            <span className={tl.entryBreakdownOp}>+</span>
                            <img
                              src={COIN_ICON_SRC}
                              alt="Spellwake coins"
                              className={tl.entryBreakdownCoinIcon}
                            />
                            <span>{nonPackCoins.toLocaleString()}</span>
                          </span>
                        )}
                        <span>)</span>
                      </span>
                    )}
                  </span>
                </div>
              )}
              {hasPrizes && (
                <div className={s.entrySummaryRow}>
                  <span>Prizes</span>
                  <PrizeSummaryInline table={table} />
                </div>
              )}
            </div>
          )}

          {showPackSubsidy && (
            <>
              <div className={tl.packTrayWell}>
                <div className={tl.packTrayHeader}>
                  <span className={tl.packTrayTitle}>Bring your own packs</span>
                </div>
                {isMultiPack ? (
                  multiPackLines.map((line) => (
                    <div key={line.sealedProductId} className={s.packRowCard}>
                      <div className={s.rowLeft}>
                        <div className={s.packStillWrap}>
                          <SealedProductStill
                            eager
                            fillHeight={line.modelKind === "booster_pack"}
                            className={tl.packStillBox}
                            setCode={line.setCode}
                            setName={line.setName}
                            title={line.title}
                            productLine={line.productLine}
                            modelKind={line.modelKind}
                          />
                        </div>
                        <div className={s.packTextGroup}>
                          <div className={s.rowName}>{line.title}</div>
                          <div className={s.rowMeta}>
                            <span>{`Up to ${line.requiredQty}`}</span>
                            {line.unitCoins > 0 && (
                              <>
                                <span>·</span>
                                <img
                                  src={COIN_ICON_SRC}
                                  alt="Spellwake coins"
                                  className={s.inlineCoinIcon}
                                />
                                <span>{line.unitCoins.toLocaleString()}</span>
                                <span>each</span>
                              </>
                            )}
                          </div>
                        </div>
                      </div>
                      <div className={s.rowRight}>
                        <QuantityStepper
                          treatment="pill"
                          value={clampedOwnedMix?.[line.sealedProductId] ?? 0}
                          min={0}
                          max={line.maxSubsidizable}
                          disabled={joining || line.maxSubsidizable === 0}
                          ariaLabel={`Use owned ${line.title}`}
                          onChange={(nextVal) =>
                            setOwnedMixMap((prev) => ({
                              ...prev,
                              [line.sealedProductId]: nextVal,
                            }))
                          }
                        />
                      </div>
                    </div>
                  ))
                ) : (
                  <div className={s.packRowCard}>
                    <div className={s.rowLeft}>
                      {resolvedSetCode && (
                        <div className={s.packStillWrap}>
                          <SealedProductStill
                            eager
                            fillHeight={modelKind === "booster_pack"}
                            className={tl.packStillBox}
                            setCode={resolvedSetCode}
                            setName={
                              matchedPack?.setName ??
                              table.setName ??
                              resolvedPackName
                            }
                            title={resolvedPackName}
                            productLine={productLine}
                            modelKind={modelKind}
                          />
                        </div>
                      )}
                      <div className={s.packTextGroup}>
                        <div className={s.rowName}>{resolvedPackName}</div>
                        <div className={s.rowMeta}>
                          <span>{`Up to ${requiredQty}`}</span>
                          {unitPackCoins > 0 && (
                            <>
                              <span>·</span>
                              <img
                                src={COIN_ICON_SRC}
                                alt="Spellwake coins"
                                className={s.inlineCoinIcon}
                              />
                              <span>{unitPackCoins.toLocaleString()}</span>
                              <span>each</span>
                            </>
                          )}
                        </div>
                      </div>
                    </div>
                    <div className={s.rowRight}>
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
                )}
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

          {missingValidDeck && (
            <div className={s.deckError} role="alert">
              <CircleAlert
                size={16}
                className={s.deckErrorIcon}
                aria-hidden="true"
              />
              <p className={s.deckErrorTitle}>
                {formatName
                  ? `No eligible ${formatName} deck`
                  : "No eligible deck"}
              </p>
            </div>
          )}
        </div>
      )}
    </Dialog>
  );
}
