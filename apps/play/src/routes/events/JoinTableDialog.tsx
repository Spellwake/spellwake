import { useEligibleDecks, useFormatName } from "../pools/pool-data";
import { useLobbyDeckReadiness } from "./lobby-deck-readiness";
import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useAtomValue } from "jotai";
import { CubeBoxStill } from "@spellwake/deck-box";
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
import { ArrowRight, X } from "@spellwake/ui/icons";
import { deckIssuesCacheAtom } from "../../atoms/deck-shelf";
import { SetBadge } from "../../components/SetBadge";
import { useDeckLibrary } from "../../data/account";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { SealedProductStill } from "../packs/SealedProductStill";
import type { LimitedPackOption } from "./HostTableDialog";
import { CoinPayoutRowsView } from "./PrizeBreakdown";
import { useTableBackdropArt } from "./table-backdrop";
import { TableShowcase } from "./TableShowcase";
import {
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  limitedOwnershipLabel,
  resolveTablePayoutModel,
  structureLabel,
  totalEntryCoins,
  totalPrizePoolCoins,
  type TableSummary,
} from "./tables-types";
import * as d from "./event-dialog.css";
import * as prizeCss from "./prize-breakdown.css";
import * as tl from "./table-lobby.css";
import * as s from "./join-table-dialog.css";

export interface JoinTableConfirmPayload {
  ownedPacksToUse: number;
  ownedPackMix?: Record<string, number>;
  poolId: string | null;
}

export function JoinTableDialog({
  table,
  formatName,
  packs,
  coinBalance = null,
  joining,
  onClose,
  onConfirm,
}: {
  table: TableSummary | null;
  formatName: string | null;
  packs: readonly LimitedPackOption[];
  coinBalance?: number | null;
  joining: boolean;
  onClose: () => void;
  onConfirm: (table: TableSummary, payload: JoinTableConfirmPayload) => void;
}): ReactElement {
  const displayFormat = useFormatName(table, formatName);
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

  const [ownedPacksToUse, setOwnedPacksToUse] = useState(0);
  const [ownedMixMap, setOwnedMixMap] = useState<Record<string, number>>({});

  // Reset to 0 whenever the target table changes so players opt in to bringing owned packs.
  useEffect(() => {
    if (!table) return;
    setOwnedPacksToUse(0);
    setOwnedMixMap({});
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

  const isFull = Boolean(table && table.filledSeats >= table.targetSeats);
  const insufficientCoins =
    typeof coinBalance === "number" &&
    netCoinsDue > 0 &&
    coinBalance < netCoinsDue;

  // Collection Constructed tables require owning at least one eligible deck for
  // the format before joining (Open Play stays unblocked so hosts can lend decks).
  // Deck selection itself remains in the lobby.
  const needsDeckEligibility = Boolean(
    table && table.playMode === "collection" && isConstructed,
  );
  const deckLibrary = useDeckLibrary(needsDeckEligibility);
  const deckIssuesCache = useAtomValue(deckIssuesCacheAtom);
  const {
    fetchNextPage,
    hasNextPage,
    isFetching: isFetchingDecks,
    isFetchNextPageError,
  } = deckLibrary;
  useEffect(() => {
    if (
      needsDeckEligibility &&
      hasNextPage &&
      !isFetchingDecks &&
      !isFetchNextPageError
    ) {
      void fetchNextPage();
    }
  }, [
    needsDeckEligibility,
    hasNextPage,
    isFetchingDecks,
    isFetchNextPageError,
    fetchNextPage,
  ]);

  const candidateDecks = useMemo(() => {
    if (!needsDeckEligibility || !table) return [];
    const pages = deckLibrary.data?.pages ?? [];
    const targetFormatName = (displayFormat ?? formatName)?.trim().toLowerCase();
    return pages.flatMap((page) =>
      page.items.flatMap((deck) => {
        if (deck.mode !== "collection" || !deck.currentRevisionId) return [];
        const matchesFormat = table.cardPoolId
          ? !table.formatId || deck.format.id === table.formatId
          : table.formatId
            ? deck.format.id === table.formatId
            : targetFormatName
              ? deck.format.name.trim().toLowerCase() === targetFormatName
              : true;
        if (!matchesFormat) return [];
        const cached = deckIssuesCache[deck.id];
        const hasIssues =
          (cached?.revisionId === deck.currentRevisionId &&
            cached?.formatId === deck.format.id &&
            cached.issues.length > 0) ||
          (!table.allowCustomCards && Boolean(deck.hasCustomCards));
        if (hasIssues) return [];
        return [{ id: deck.id, revisionId: deck.currentRevisionId }];
      }),
    );
  }, [
    needsDeckEligibility,
    table,
    deckLibrary.data?.pages,
    displayFormat,
    formatName,
    deckIssuesCache,
  ]);

  const poolEligibility = useEligibleDecks(
    needsDeckEligibility && candidateDecks.length > 0
      ? table?.cardPoolId
      : null,
    candidateDecks,
  );
  const deckReadiness = useLobbyDeckReadiness({
    enabled: Boolean(
      needsDeckEligibility &&
        !deckLibrary.isError &&
        !poolEligibility.pending &&
        !poolEligibility.error &&
        poolEligibility.decks.length > 0,
    ),
    decks: poolEligibility.decks,
    allowCustomCards: Boolean(table?.allowCustomCards),
    stopOnFirstValid: true,
  });
  const hasEligibleDeck =
    !needsDeckEligibility ||
    (poolEligibility.decks.length > 0 &&
      (deckReadiness.hasValidDeck ||
        deckReadiness.error ||
        deckReadiness.hadFetchError));
  const checkingDeck = Boolean(
    needsDeckEligibility &&
      !deckLibrary.isError &&
      !poolEligibility.error &&
      (deckLibrary.isPending ||
        poolEligibility.pending ||
        deckReadiness.pending ||
        (hasNextPage && !hasEligibleDeck)),
  );
  const missingEligibleDeck = Boolean(
    needsDeckEligibility &&
      !checkingDeck &&
      !deckLibrary.isError &&
      !poolEligibility.error &&
      !deckReadiness.error &&
      !hasEligibleDeck,
  );
  const canConfirm =
    !insufficientCoins && !isFull && !checkingDeck && !missingEligibleDeck;

  const ownership =
    table && !isConstructed
      ? limitedOwnershipLabel(table.limitedOwnership)
      : null;

  const showcaseDetail = table
    ? [
        table.commanderBracket !== null
          ? `Bracket ${table.commanderBracket}`
          : null,
        `${table.filledSeats}/${table.targetSeats} seats`,
      ]
        .filter(Boolean)
        .join(" · ")
    : null;
  const backdropArt = useTableBackdropArt(table, displayFormat);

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

  const prizePoolCoins = table ? totalPrizePoolCoins(table) : 0;
  const prizeSlotCount = table?.prizeSlotCount ?? 0;
  const payoutModel = table ? resolveTablePayoutModel(table) : "swiss_place";
  const payoutSeats = table ? effectivePrizePoolSeats(table) : 2;
  const isSystemFlight = Boolean(table && table.origin !== "player");
  const isVariableSystemSwiss = isSystemFlight && payoutModel === "swiss_place";
  const coinRows = useMemo(
    () =>
      table && prizePoolCoins > 0
        ? computeCoinPayoutRows({
            prizePoolCoins,
            targetSeats: payoutSeats,
            payoutModel,
            groupTiedRanks: true,
          })
        : [],
    [table, prizePoolCoins, payoutSeats, payoutModel],
  );
  const hasPrizes = coinRows.length > 0 || prizeSlotCount > 0;
  const houseBonus = table?.systemHouseBonusCoins ?? 0;
  const prizeHeaderMeta =
    prizePoolCoins <= 0
      ? prizeSlotCount > 0
        ? `${prizeSlotCount} ${prizeSlotCount === 1 ? "prize" : "prizes"}`
        : null
      : isVariableSystemSwiss
        ? houseBonus > 0
          ? (
              <>
                <span>{payoutSeats} players · +</span>
                <img
                  src={COIN_ICON_SRC}
                  alt="Coins"
                  className={prizeCss.prizeMetaCoinIcon}
                />
                <span>{houseBonus.toLocaleString()} / player</span>
              </>
            )
          : (
              <span>{payoutSeats} players</span>
            )
        : payoutModel === "record_pod" ||
            payoutModel === "pod_winner" ||
            payoutModel === "team_winner"
          ? (
              <span>{payoutSeats}-player pod</span>
            )
          : (
              <>
                <img
                  src={COIN_ICON_SRC}
                  alt="Coins"
                  className={prizeCss.prizeMetaCoinIcon}
                />
                <span>{prizePoolCoins.toLocaleString()} pool</span>
                {prizeSlotCount > 0 && (
                  <span>
                    · +{prizeSlotCount} {prizeSlotCount === 1 ? "prize" : "prizes"}
                  </span>
                )}
              </>
            );
  const prizeFootnote =
    prizePoolCoins > 0 && isVariableSystemSwiss
      ? prizeSlotCount > 0
        ? `Payouts scale as more players join · Plus ${prizeSlotCount} hosted ${prizeSlotCount === 1 ? "prize" : "prizes"}.`
        : "Payouts scale as more players join."
      : null;

  function handleConfirm() {
    if (!table || !canConfirm) return;
    onConfirm(table, {
      ownedPacksToUse: clampedOwnedPacks,
      ...(clampedOwnedMix && Object.keys(clampedOwnedMix).length > 0
        ? { ownedPackMix: clampedOwnedMix }
        : {}),
      poolId: isMultiPack ? null : (matchedPack?.poolId ?? null),
    });
  }

  const subject =
    table && isPackLimited && resolvedSetCode ? (
      <SealedProductStill
        eager
        fillHeight={modelKind === "booster_pack"}
        className={s.subjectStill}
        setCode={resolvedSetCode}
        setName={matchedPack?.setName ?? table.setName ?? resolvedPackName}
        title={resolvedPackName}
        productLine={productLine}
        modelKind={modelKind}
      />
    ) : table?.cubeRevisionId ? (
      <CubeBoxStill
        faceArt={table.cubeFaceArtUrl ?? null}
        assetBaseUrl={import.meta.env.BASE_URL}
        className={s.subjectStill}
      />
    ) : undefined;

  return (
    <Dialog
      open={table !== null}
      onClose={onClose}
      busy={joining}
      chrome="bare"
      title={table?.title || "Join Table"}
      className={hasPrizes || showPackSubsidy ? d.tallShell : d.splitShell}
    >
      {table && (
        <div className={d.split}>
          <TableShowcase
            artUrl={table.cubeFaceArtUrl ?? backdropArt}
            title={table.title || "Join Table"}
            detail={showcaseDetail}
            seats={table.participantsPreview}
            filledSeats={table.filledSeats}
            targetSeats={table.targetSeats}
            subject={subject}
          />
          <div className={d.controls}>
            <div className={d.paneTitle}>
              {table.origin !== "player" ? "Join event" : "Join table"}
            </div>
            <div className={d.scroll}>
              <dl className={d.ledger}>
                <div className={d.ledgerRow}>
                  <dt>Entry</dt>
                  <dd>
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
                                  setName={matchedPack?.setName ?? resolvedPackName}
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
                  </dd>
                </div>
                {ownership && (
                  <div className={d.ledgerRow}>
                    <dt>Cards</dt>
                    <dd>{ownership}</dd>
                  </div>
                )}
                <div className={d.ledgerRow}>
                  <dt>Structure</dt>
                  <dd>{structureLabel(table.tournamentStructure, table.totalRounds)}</dd>
                </div>
                {table.origin === "player" && (
                  <div className={d.ledgerRow}>
                    <dt>Host</dt>
                    <dd>{table.hostUsername}</dd>
                  </div>
                )}
              </dl>

              {hasPrizes && (
                <section className={d.section} aria-label="Prizes">
                  <div className={d.sectionHead}>
                    <h3 className={d.sectionTitle}>Prizes</h3>
                    {prizeHeaderMeta && (
                      <span className={prizeCss.prizeMeta}>{prizeHeaderMeta}</span>
                    )}
                  </div>
                  {coinRows.length > 0 ? (
                    <CoinPayoutRowsView
                      rows={coinRows}
                      showCoins
                      showSharePercent={isVariableSystemSwiss}
                      footnote={prizeFootnote}
                    />
                  ) : (
                    <p className={prizeCss.prizeFootnote}>
                      {prizeSlotCount === 1
                        ? "1 hosted prize awarded after the event."
                        : `${prizeSlotCount} hosted prizes awarded after the event.`}
                    </p>
                  )}
                </section>
              )}

              {showPackSubsidy && (
                <>
                  <section
                    className={d.section}
                    aria-label="Bring your own packs"
                  >
                    <h3 className={d.sectionTitle}>Bring your own packs</h3>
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
                              size="sm"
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
                            size="sm"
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
                  </section>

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
            </div>
            <div className={d.foot}>
              {(baseTotalCoins > 0 || missingEligibleDeck) && (
                <div className={s.due}>
                  {baseTotalCoins > 0 && (
                    <div className={s.dueRow}>
                      <span className={s.dueLabel}>Entry cost</span>
                      {netCoinsDue > 0 ? (
                        <CoinAmount
                          amount={netCoinsDue}
                          iconSrc={COIN_ICON_SRC}
                          className={s.dueCoin}
                        />
                      ) : (
                        <span className={s.freeLabel}>Free</span>
                      )}
                    </div>
                  )}
                  {insufficientCoins && coinBalance !== null && (
                    <span className={s.dueError}>
                      Not enough coins · {coinBalance.toLocaleString()} available
                    </span>
                  )}
                  {missingEligibleDeck && (
                    <span className={s.dueError}>
                      {displayFormat
                        ? `No eligible ${displayFormat} deck`
                        : "No eligible deck"}
                    </span>
                  )}
                </div>
              )}
              <div className={d.actions}>
                <ActionButton
                  treatment="form"
                  disabled={joining}
                  onClick={onClose}
                >
                  Cancel
                </ActionButton>
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  className={d.primaryAction}
                  pending={joining}
                  pendingPlacement="center"
                  disabled={!canConfirm}
                  onClick={handleConfirm}
                >
                  <span>
                    {isFull
                      ? "Table full"
                      : checkingDeck
                        ? "Checking decks…"
                        : netCoinsDue > 0
                          ? "Pay & Join"
                          : "Join table"}
                  </span>
                  {canConfirm && <ArrowRight size={15} aria-hidden="true" />}
                </ActionButton>
              </div>
            </div>
          </div>
        </div>
      )}
    </Dialog>
  );
}
