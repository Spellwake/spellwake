import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { motion } from "motion/react";
import NumberFlow from "@number-flow/react";
import {
  ArrowLeftRight,
  Check,
  ChevronLeft,
  Handshake,
  Minus,
  Plus,
  Trash2,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ConfirmationDialog,
  EmptyState,
  QuantityControl,
  TabBar,
  TextField,
  TradeClosedNotice,
} from "@spellwake/ui";
import {
  classifyMtgjsonProductLine,
  productLineToModelKind,
} from "@spellwake/sealed-products";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { useAccountSummary } from "../../data/account";
import { CONNECTED_IDENTITY } from "../../account/connected-account";
import { SetBadge } from "../../components/SetBadge";
import { SealedPreviewStage, tiltHoverHandlers } from "../../components/stage";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { COIN_ICON_SRC as COIN } from "../../lib/coin-asset";
import type { ListingItem } from "../../market/listing-sources";
import { CardFace } from "../cards/CardFace";
import {
  computeZoomOrigin,
  StageZoomOverlay,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import { formatDisplayTreatment, ListingArt } from "../market/ListingDialogs";
import * as marketCss from "../market/market.css";
import { SealedProductStill } from "../packs/SealedProductStill";
import {
  canSend,
  MESSAGE_LIMIT,
  type MessagingSource,
} from "../../messaging/messaging-sources";
import {
  exactTimeOf,
  formatRelativeStamp,
  GROUP_GAP_MS,
  MessageBubble,
  MessageComposer,
  MessageSystemDivider,
  STAMP_GAP_MS,
} from "../messages/MessageThread";
import * as msgCss from "../messages/messages.css";
import {
  canMarkReady,
  COINS_ID,
  shortfalls,
  statusWords,
  type OfferLine,
  type ReadyTrade,
  type TradeAsset,
  type TradeSource,
} from "../../trade/trade-sources";
import * as s from "./trade.css";

const CLOSED_HEADING = "trade-closed-heading";
const COUNTDOWN_TOTAL_MS = 5000;
const INVENTORY_PAGE_SIZE = 40;

const cancelDecision = {
  title: "Cancel trade?",
  description:
    "This closes the trade room for both players. You can start a new trade anytime.",
  cancelLabel: "Keep trading",
  confirmLabel: "Cancel trade",
  tone: "danger",
} as const;

function toListingItem(asset: TradeAsset): ListingItem | null {
  if (asset.kind === "card") {
    return {
      kind: "card",
      cardId: asset.id,
      name: asset.name,
      setCode: asset.setCode ?? null,
      setName: asset.setName ?? asset.setCode ?? "",
      number: null,
      finish: asset.finish ?? "nonfoil",
      rarity: null,
      faceUrl: asset.faceUrl ?? asset.artUrl,
      artUrl: asset.artUrl,
      type: null,
      rules: null,
      manaValue: null,
      colors: null,
      identity: null,
      legality: null,
    };
  }
  if (asset.kind === "pack") {
    return {
      kind: "pack",
      product: asset.name,
      setCode: asset.setCode ?? null,
      setName: asset.setName ?? asset.name,
      keyArtUrl: asset.artUrl,
    };
  }
  return null;
}

function ReceiptArtwork({ asset }: { asset: TradeAsset }): ReactElement {
  if (asset.kind === "coin") {
    return <img className={s.tileCoin} src={COIN} alt="" draggable={false} />;
  }
  if (asset.kind === "pack") {
    const productLine = classifyMtgjsonProductLine(
      undefined,
      undefined,
      asset.name,
    );
    const modelKind = productLineToModelKind(productLine);
    return (
      <span className={s.tilePack}>
        <SealedProductStill
          className={s.packStillBox}
          setCode={asset.setCode ?? "MTG"}
          setName={asset.setName ?? asset.name}
          title={asset.name}
          productLine={productLine}
          modelKind={modelKind}
        />
      </span>
    );
  }
  return asset.artUrl ? (
    <img
      className={s.tileArt}
      src={asset.artUrl}
      alt=""
      loading="lazy"
      decoding="async"
      draggable={false}
    />
  ) : (
    <span aria-hidden="true" />
  );
}

/**
 * Renders an offered card, sealed product, or coin pile by combining:
 * 1. Exact Market `productCard` + `ListingArt` (no coin price line)
 * 2. Exact Market Inspector printing line (`SetBadge variant="full"` + `formatDisplayTreatment`)
 * 3. Exact Deck Builder `QuantityControl` (`treatment="joined"`, trash icon at qty 1)
 */
function OfferCard({
  line,
  editable,
  maxOwned,
  onSetQuantity,
  onInspect,
}: {
  line: OfferLine;
  editable: boolean;
  maxOwned: number;
  onSetQuantity?: (qty: number) => void;
  onInspect?: (item: ListingItem, origin: CardZoomOrigin) => void;
}): ReactElement {
  const [draft, setDraft] = useState<string | null>(null);
  const listingItem = toListingItem(line);
  const treatment =
    line.kind === "card" && line.finish
      ? formatDisplayTreatment(line.finish)
      : null;

  const commitDraft = () => {
    if (draft === null || !onSetQuantity) return;
    const raw = draft.trim();
    setDraft(null);
    if (!raw) return;
    const parsed = Math.max(0, Math.floor(Number(raw)));
    if (!Number.isFinite(parsed)) return;
    const clamped = Math.min(parsed, maxOwned);
    if (clamped !== line.quantity) onSetQuantity(clamped);
  };

  const artBox = (
    <span className={marketCss.productArtBox}>
      <span className={marketCss.productArtInner}>
        {listingItem ? (
          <ListingArt item={listingItem} hideFinishTag eager />
        ) : (
          <img className={s.tileCoin} src={COIN} alt="" draggable={false} />
        )}
      </span>
      {!editable && line.kind !== "coin" && line.quantity > 1 && (
        <span className={s.offerQtyPill}>{`×${line.quantity}`}</span>
      )}
    </span>
  );

  return (
    <div className={s.offerCardWrap}>
      <article
        className={`${marketCss.productCard} ${s.offerCardSurface}`}
        {...tiltHoverHandlers({ scale: 1.025 })}
      >
        {listingItem && onInspect ? (
          <button
            type="button"
            className={s.offerArtButton}
            aria-label={`Inspect ${line.name}`}
            onClick={(event) => {
              const rect = event.currentTarget.getBoundingClientRect();
              onInspect(
                listingItem,
                computeZoomOrigin(
                  rect,
                  listingItem.kind === "pack"
                    ? { aspectRatio: 1, maxWidth: 540 }
                    : { aspectRatio: 0.717, maxWidth: 440 },
                ),
              );
            }}
          >
            {artBox}
          </button>
        ) : (
          artBox
        )}

        <span className={`${marketCss.productBody} ${s.offerBody}`}>
          <span className={marketCss.productTitle} title={line.name}>
            {line.kind === "coin"
              ? `${line.quantity.toLocaleString("en-US")} Coins`
              : line.name}
          </span>
          <span
            className={s.offerPrintingLine}
            title={
              listingItem
                ? [listingItem.setName, treatment].filter(Boolean).join(" · ")
                : "Currency"
            }
          >
            {listingItem ? (
              <>
                <SetBadge
                  setCode={listingItem.setCode}
                  setName={listingItem.setName}
                  variant="full"
                  size="sm"
                />
                {treatment && (
                  <span className={s.offerTreatmentText}>
                    {` · ${treatment}`}
                  </span>
                )}
              </>
            ) : (
              "Currency"
            )}
          </span>

          {editable && onSetQuantity && (
            <div className={s.offerQuantityWrap}>
              <QuantityControl
                label={line.name}
                treatment="joined"
                value={line.quantity.toLocaleString("en-US")}
                canDecrease
                canIncrease={line.quantity < maxOwned}
                removeOnDecrease={
                  line.kind === "coin"
                    ? line.quantity <= 100
                    : line.quantity <= 1
                }
                onDecrease={() =>
                  onSetQuantity(
                    line.kind === "coin"
                      ? Math.max(0, line.quantity - 100)
                      : Math.max(0, line.quantity - 1),
                  )
                }
                onIncrease={() =>
                  onSetQuantity(
                    line.kind === "coin"
                      ? Math.min(maxOwned, line.quantity + 100)
                      : Math.min(maxOwned, line.quantity + 1),
                  )
                }
                edit={{
                  draft: draft ?? String(line.quantity),
                  onChange: (text) =>
                    setDraft(text.replace(/[^0-9]/g, "")),
                  onCommit: commitDraft,
                  onCancel: () => setDraft(null),
                }}
              />
            </div>
          )}
        </span>
      </article>
    </div>
  );
}

/**
 * Full-screen Concept C Trade Room:
 * - Stacked You Receive (top), fixed-height Exchange & 5s Countdown Bar (middle), You Give (bottom)
 * - Right 416px Panel: Conversation (exact shared Messages components) | Add Items
 */
export function TradePage({
  source,
  messaging,
  onBack,
  onFinish,
}: {
  source: TradeSource;
  messaging?: MessagingSource | undefined;
  /** Leaves the room open and returns to the surface that opened it. */
  onBack: () => void;
  /** Leaves a completed or closed room. */
  onFinish: () => void;
}): ReactElement {
  if (source.status !== "ready") {
    return (
      <section className={s.page} role="region" aria-label="Trade">
        <div className={s.centerState}>
          {source.status === "loading" ? (
            <EmblemLoader label="Opening trade" />
          ) : (
            <TradeClosedNotice
              reason="unavailable"
              onBack={onBack}
              headingId={CLOSED_HEADING}
            />
          )}
        </div>
      </section>
    );
  }
  return (
    <Room
      source={source}
      messaging={messaging}
      onBack={onBack}
      onFinish={onFinish}
    />
  );
}

function Room({
  source,
  messaging,
  onBack,
  onFinish,
}: {
  source: ReadyTrade;
  messaging?: MessagingSource | undefined;
  onBack: () => void;
  onFinish: () => void;
}): ReactElement {
  const accountSummary = useAccountSummary();
  const [sideTab, setSideTab] = useState<"chat" | "add">("chat");
  const [itemFilter, setItemFilter] = useState<"card" | "pack">("card");
  const [search, setSearch] = useState("");
  const [visibleCount, setVisibleCount] = useState(INVENTORY_PAGE_SIZE);
  const [coinDraft, setCoinDraft] = useState<string | null>(null);
  const [isConfirmingCancel, setIsConfirmingCancel] = useState(false);
  const [zoomed, setZoomed] = useState<{
    item: ListingItem;
    origin: CardZoomOrigin;
  } | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const cancelButton = useRef<HTMLButtonElement>(null);
  const chatScroll = useRef<HTMLDivElement>(null);
  const inventoryListRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setVisibleCount(INVENTORY_PAGE_SIZE);
    inventoryListRef.current?.scrollTo({ top: 0 });
  }, [itemFilter, search]);

  const { stage, own, other, partner, pending, countdownEndsAt, unevenTrade } =
    source;

  const isCountingDown =
    stage.kind === "open" &&
    own.status === "ready" &&
    other.status === "ready" &&
    countdownEndsAt !== null;

  useEffect(() => {
    if (!isCountingDown) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 100);
    return () => window.clearInterval(id);
  }, [isCountingDown, countdownEndsAt]);

  const remainingMs = useMemo(() => {
    if (!isCountingDown || !countdownEndsAt) return 0;
    const end = Date.parse(countdownEndsAt);
    return Number.isFinite(end) ? Math.max(0, end - nowMs) : 0;
  }, [isCountingDown, countdownEndsAt, nowMs]);

  const remainingSeconds = Math.ceil(remainingMs / 1000);
  const progressPct = isCountingDown
    ? Math.max(0, Math.min(100, (remainingMs / COUNTDOWN_TOTAL_MS) * 100))
    : 0;

  useToastFeedback(
    stage.kind !== "complete" && stage.kind !== "closed" && source.notice
      ? [
          {
            id: "trade-notice",
            tone: "error",
            text: source.notice,
            onDismiss: source.dismissNotice,
          },
        ]
      : [],
  );

  const ownIdentity = usePublicPlayerIdentity(
    accountSummary.data?.accountId ?? null,
  );
  const ownPortrait = ownIdentity.portrait ?? CONNECTED_IDENTITY.portrait;
  const ownSealId = ownIdentity.sealId;

  const thread = messaging?.status === "ready" ? messaging.thread : null;
  const lastMsgId = thread?.events[thread.events.length - 1]?.id ?? null;
  const unreadChat =
    sideTab !== "chat" &&
    messaging?.status === "ready" &&
    (messaging.friends.find((p) => p.id === partner.id)?.unread ?? 0) > 0;

  useEffect(() => {
    if (sideTab === "chat") {
      chatScroll.current?.scrollTo({ top: chatScroll.current.scrollHeight });
    }
  }, [lastMsgId, sideTab, isCountingDown]);

  if (stage.kind === "closed") {
    return (
      <section
        className={s.page}
        role="region"
        aria-label={`Trade with ${partner.name}`}
      >
        <div className={s.centerState}>
          <TradeClosedNotice
            reason={stage.reason}
            onBack={onFinish}
            headingId={CLOSED_HEADING}
          />
        </div>
      </section>
    );
  }

  const isComplete = stage.kind === "complete";
  const isUnconfirmed = stage.kind === "unconfirmed";
  const isEditing = !isComplete && own.status === "editing";
  const receivedLines = isComplete ? stage.received : other.lines;
  const givenLines = isComplete ? stage.gave : own.lines;
  const missing = shortfalls(own.lines, source.holdings);
  const ownedOf = (id: string) =>
    source.holdings.find((h) => h.id === id)?.owned ?? 0;
  const offeredOf = (id: string) =>
    own.lines.find((l) => l.id === id)?.quantity ?? 0;

  const coinsHolding = ownedOf(COINS_ID);
  const offeredCoins = offeredOf(COINS_ID);
  const displayedCoinInput =
    coinDraft ?? (offeredCoins > 0 ? String(offeredCoins) : "");
  const parsedCoinInput = Math.min(
    coinsHolding,
    Math.max(0, Math.floor(Number(displayedCoinInput) || 0)),
  );
  const coinUnchanged = parsedCoinInput === offeredCoins;
  const coinActionLabel =
    offeredCoins > 0
      ? parsedCoinInput === 0
        ? "Remove"
        : coinUnchanged
          ? "Added"
          : "Update"
      : "Add";

  const commitCoins = (raw: string) => {
    setCoinDraft(null);
    const parsed = Math.max(0, Math.floor(Number(raw) || 0));
    const clamped = Math.min(parsed, coinsHolding);
    if (clamped !== offeredCoins) {
      source.setQuantity(COINS_ID, clamped);
    }
  };

  const searchTokens = search
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
  const filteredHoldings = source.holdings.filter((h) => {
    if (h.kind !== itemFilter) return false;
    if (searchTokens.length === 0) return true;
    const treatment =
      h.kind === "card" && h.finish
        ? (formatDisplayTreatment(h.finish) ?? "")
        : h.kind === "pack"
          ? "sealed pack"
          : "";
    const haystack = [
      h.name,
      h.detail ?? "",
      h.setCode ?? "",
      h.setName ?? "",
      treatment,
      treatment.toLowerCase().includes("borderless") ? "full art fullart" : "",
    ]
      .join(" ")
      .toLowerCase();
    return searchTokens.every((token) => haystack.includes(token));
  });

  const canReadyNow =
    !isUnconfirmed &&
    !pending &&
    canMarkReady(own.lines, other.lines, source.holdings, unevenTrade);

  const exchangeHeadline = isComplete ? (
    "Trade complete"
  ) : isUnconfirmed ? (
    "Checking trade status…"
  ) : isCountingDown ? (
    remainingSeconds > 0 ? (
      <>
        Finalizing in{" "}
        <NumberFlow
          value={remainingSeconds}
          trend={-1}
          suffix={remainingSeconds === 1 ? " second" : " seconds"}
        />
      </>
    ) : (
      "Finalizing trade…"
    )
  ) : unevenTrade ? (
    "Uneven trade: adjust offers to enable Ready"
  ) : missing.length > 0 ? (
    missing.map((m) => m.reason).join(" ")
  ) : (
    (statusWords(own.status, other.status, partner.name) ??
    "Add items or coins, then click Ready")
  );

  const handleCancelClick = () => {
    // Safety: immediately stop any active 5s countdown before opening confirmation modal.
    if (isCountingDown || own.status === "ready") {
      source.editItems();
    }
    setIsConfirmingCancel(true);
  };

  const conversationTabContent = (
    <div className={msgCss.main}>
      <div
        ref={chatScroll}
        className={msgCss.body}
        role="log"
        aria-label={`Conversation with ${partner.name}`}
      >
        {messaging?.status !== "ready" || !thread ? (
          <div className={msgCss.empty}>
            <EmptyState
              title={`Chat with ${partner.name}`}
              illustration="conversation"
            />
          </div>
        ) : thread.state === "loading" ? (
          <div className={msgCss.empty} role="status">
            <span className={msgCss.spinner} aria-hidden="true" />
          </div>
        ) : (
          <>
            {thread.hasOlder && (
              <p className={msgCss.quiet}>
                <ActionButton
                  treatment="compact-form"
                  onClick={thread.loadOlder}
                >
                  Earlier messages
                </ActionButton>
              </p>
            )}
            {thread.events.length === 0 && (
              <MessageSystemDivider>
                Trade room open with {partner.name}
              </MessageSystemDivider>
            )}
            {thread.events.map((event, idx) => {
              if (event.kind !== "message") return null;
              const prev = idx > 0 ? thread.events[idx - 1] : null;
              const next =
                idx + 1 < thread.events.length ? thread.events[idx + 1] : null;
              const currMs = new Date(event.sentAt).getTime();
              const prevMs = prev ? new Date(prev.sentAt).getTime() : null;
              const nextMs = next ? new Date(next.sentAt).getTime() : null;
              const showStamp =
                prevMs === null || currMs - prevMs >= STAMP_GAP_MS;
              const samePrev =
                !showStamp &&
                prev?.kind === "message" &&
                prev.isMine === event.isMine &&
                prevMs !== null &&
                currMs - prevMs < GROUP_GAP_MS;
              const sameNext =
                next?.kind === "message" &&
                next.isMine === event.isMine &&
                nextMs !== null &&
                nextMs - currMs < GROUP_GAP_MS;
              const groupPos =
                samePrev && sameNext
                  ? "middle"
                  : samePrev
                    ? "last"
                    : sameNext
                      ? "first"
                      : "solo";
              return (
                <div key={event.id}>
                  {showStamp && (
                    <MessageSystemDivider>
                      {formatRelativeStamp(event.sentAt)}
                    </MessageSystemDivider>
                  )}
                  <MessageBubble
                    body={event.body}
                    isMine={event.isMine}
                    groupPos={groupPos}
                    groupedWithNext={sameNext}
                    title={exactTimeOf(event.sentAt)}
                    avatar={
                      !event.isMine && !sameNext ? (
                        <Portrait
                          portrait={partner.portrait}
                          sealId={partner.sealId ?? undefined}
                          diameter={30}
                        />
                      ) : undefined
                    }
                  />
                </div>
              );
            })}
            {isCountingDown && (
              <MessageSystemDivider>
                Both players ready ⸺ 5s countdown
              </MessageSystemDivider>
            )}
            {isComplete && (
              <MessageSystemDivider>
                Trade complete, room closed
              </MessageSystemDivider>
            )}
          </>
        )}
      </div>

      {messaging?.status === "ready" && (
        <MessageComposer
          label={`Message ${partner.name}`}
          placeholder={
            isComplete ? "Trade room closed" : `Message ${partner.name}…`
          }
          value={isComplete ? "" : messaging.draft}
          maxLength={MESSAGE_LIMIT * 2}
          disabled={isComplete || (thread ? !thread.person.canContact : false)}
          canSubmit={
            !isComplete &&
            canSend(messaging.draft) &&
            messaging.delivery.state !== "unconfirmed"
          }
          isSending={messaging.delivery.state === "sending"}
          onChange={messaging.setDraft}
          onSend={messaging.send}
        />
      )}
    </div>
  );

  const addItemsTabContent = (
    <div className={s.pickerBody}>
      <div className={s.pickerControls}>
        <TextField
          type="search"
          label="Search your collection"
          placeholder="Search cards, sealed…"
          value={search}
          onValueChange={setSearch}
          hideLabel
          treatment="compact-form"
        />
        <div
          className={s.segmentedTrack}
          role="group"
          aria-label="Item category"
        >
          {(
            [
              { value: "card", label: "Cards" },
              { value: "pack", label: "Sealed" },
            ] as const
          ).map((option) => {
            const active = itemFilter === option.value;
            return (
              <button
                key={option.value}
                type="button"
                className={s.segmentedBtn}
                aria-pressed={active}
                onClick={() => setItemFilter(option.value)}
              >
                {active && (
                  <motion.span
                    layoutId="trade-picker-segment"
                    className={s.segmentedPill}
                    transition={{ type: "spring", stiffness: 520, damping: 38 }}
                    aria-hidden="true"
                  />
                )}
                <span className={s.segmentedLabel}>{option.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div
        ref={inventoryListRef}
        className={s.inventoryList}
        onScroll={(event) => {
          const el = event.currentTarget;
          if (
            visibleCount < filteredHoldings.length &&
            el.scrollHeight - el.scrollTop - el.clientHeight < 260
          ) {
            setVisibleCount((current) =>
              Math.min(filteredHoldings.length, current + INVENTORY_PAGE_SIZE),
            );
          }
        }}
      >
        {source.holdingsState === "loading" ? (
          <div className={s.emptyStateWrap}>
            <EmptyState title="Loading your collection…" />
          </div>
        ) : filteredHoldings.length === 0 ? (
          <div className={s.emptyStateWrap}>
            <EmptyState
              illustration="search"
              title={
                itemFilter === "card"
                  ? "No matching cards"
                  : "No matching sealed products"
              }
            />
          </div>
        ) : (
          filteredHoldings.slice(0, visibleCount).map((item) => {
            const added = offeredOf(item.id);
            const available = Math.max(0, item.owned - added);
            const treatment =
              item.kind === "card" && item.finish
                ? formatDisplayTreatment(item.finish)
                : null;
            const packLine =
              item.kind === "pack"
                ? classifyMtgjsonProductLine(undefined, undefined, item.name)
                : null;
            return (
              <div
                key={item.id}
                className={s.inventoryRow}
                data-added={added > 0 ? "true" : undefined}
              >
                <span
                  className={item.kind === "pack" ? s.rowThumbPack : s.rowThumb}
                >
                  {item.kind === "card" && item.artUrl ? (
                    <img
                      className={s.rowThumbImg}
                      src={item.artUrl}
                      alt=""
                      loading="lazy"
                      decoding="async"
                      draggable={false}
                    />
                  ) : item.kind === "pack" && packLine ? (
                    <SealedProductStill
                      className={s.packStillBox}
                      setCode={item.setCode ?? "MTG"}
                      setName={item.setName ?? item.name}
                      title={item.name}
                      productLine={packLine}
                      modelKind={productLineToModelKind(packLine)}
                    />
                  ) : (
                    <ReceiptArtwork asset={item} />
                  )}
                </span>
                <span className={s.rowInfo}>
                  <span className={s.rowName} title={item.name}>
                    {item.name}
                  </span>
                  <span className={s.rowSub}>
                    <SetBadge
                      setCode={item.setCode}
                      setName={item.setName ?? item.detail}
                      variant="full"
                      size="sm"
                    />
                    {treatment && <span>{` · ${treatment}`}</span>}
                  </span>
                </span>
                <span className={s.rowTrailing}>
                  {added > 0 ? (
                    <div className={s.tileStepper}>
                      <button
                        type="button"
                        className={s.stepperBtn}
                        aria-label={
                          added <= 1
                            ? `Remove ${item.name}`
                            : `Decrease ${item.name}`
                        }
                        onClick={() => source.setQuantity(item.id, added - 1)}
                      >
                        {added <= 1 ? (
                          <Trash2 aria-hidden="true" />
                        ) : (
                          <Minus aria-hidden="true" />
                        )}
                      </button>
                      <span className={s.stepperCount}>{added}</span>
                      <button
                        type="button"
                        className={s.stepperBtn}
                        aria-label={`Increase ${item.name}`}
                        disabled={available <= 0}
                        onClick={() => source.add(item.id)}
                      >
                        <Plus aria-hidden="true" />
                      </button>
                    </div>
                  ) : (
                    <>
                      <span
                        className={s.rowAvail}
                        aria-label={`${available} available`}
                      >
                        ×{available}
                      </span>
                      <button
                        type="button"
                        className={s.rowAddBtn}
                        aria-label={`Add ${item.name}`}
                        disabled={available <= 0}
                        onClick={() => source.add(item.id)}
                      >
                        <Plus aria-hidden="true" />
                      </button>
                    </>
                  )}
                </span>
              </div>
            );
          })
        )}
      </div>

      {/* Pinned Coins Offer Footer */}
      <form
        className={s.coinFooter}
        onSubmit={(e) => {
          e.preventDefault();
          commitCoins(displayedCoinInput);
        }}
      >
        <div className={s.coinFooterHead}>
          <span className={s.coinFooterTitle}>Coins</span>
          <span className={s.coinBalance}>
            {coinsHolding.toLocaleString("en-US")}
          </span>
        </div>
        <div className={s.coinFooterControls}>
          <div className={s.coinInputWrap}>
            <input
              type="text"
              inputMode="numeric"
              className={s.coinInput}
              aria-label="Coins to offer"
              placeholder="0"
              value={displayedCoinInput}
              disabled={coinsHolding <= 0}
              onChange={(e) =>
                setCoinDraft(e.currentTarget.value.replace(/[^0-9]/g, ""))
              }
            />
            <img
              className={s.coinFooterIcon}
              src={COIN}
              alt=""
              draggable={false}
            />
          </div>
          <button
            type="submit"
            className={s.coinActionBtn}
            disabled={coinsHolding <= 0 || coinUnchanged}
          >
            {coinActionLabel}
          </button>
        </div>
      </form>
    </div>
  );

  return (
    <section
      className={s.page}
      role="region"
      aria-label={`Trade with ${partner.name}`}
    >
      <header className={s.header}>
        <div className={s.headerLeft}>
          <button type="button" className={s.backButton} onClick={onBack}>
            <ChevronLeft aria-hidden="true" />
            Back
          </button>
          <div className={s.headerIdentity}>
            <div className={s.headerPortraits} aria-hidden="true">
              <Portrait
                portrait={ownPortrait}
                sealId={ownSealId}
                diameter={44}
              />
              <span className={s.headerHandshake}>
                <Handshake />
              </span>
              <Portrait
                portrait={partner.portrait}
                sealId={partner.sealId ?? undefined}
                diameter={44}
              />
            </div>
            <h1 className={s.title}>Trade with {partner.name}</h1>
          </div>
        </div>
        <div className={s.headerRight}>
          {!isComplete && (
            <button
              ref={cancelButton}
              type="button"
              className={s.cancelButton}
              disabled={pending === "cancel"}
              onClick={handleCancelClick}
            >
              Cancel trade
            </button>
          )}
        </div>
      </header>

      <div className={s.split}>
        <div className={s.leftColumn}>
          {/* Top Offer Panel: You Receive */}
          <section className={s.offerPanel} aria-label="You Receive">
            <div className={s.panelHeader}>
              <div className={s.panelHeaderLeft}>
                <Portrait
                  portrait={partner.portrait}
                  sealId={partner.sealId ?? undefined}
                  diameter={42}
                />
                <h2 className={s.panelTitle}>You Receive</h2>
              </div>
              <span
                className={s.statusPill}
                data-ready={
                  isComplete || other.status !== "editing" ? "true" : undefined
                }
              >
                <span className={s.statusDot} aria-hidden="true" />
                {isComplete
                  ? "Complete"
                  : other.status === "editing"
                    ? "Editing"
                    : "Ready"}
              </span>
            </div>
            {receivedLines.length === 0 ? (
              <div className={s.stripEmptyCenter}>
                <EmptyState title="No items offered" illustration="trade" />
              </div>
            ) : (
              <div className={s.stripScroll}>
                {receivedLines.map((line) => (
                  <OfferCard
                    key={line.id}
                    line={line}
                    editable={false}
                    maxOwned={line.quantity}
                    onInspect={(item, origin) => setZoomed({ item, origin })}
                  />
                ))}
              </div>
            )}
          </section>

          {/* Middle Exchange & 5-Second Countdown Bar (Fixed 94px height) */}
          <div
            className={s.exchangeBar}
            data-counting={!isComplete && isCountingDown ? "true" : undefined}
            data-uneven={!isComplete && unevenTrade ? "true" : undefined}
            data-complete={isComplete ? "true" : undefined}
            role="status"
            aria-live="polite"
          >
            <div className={s.exchangeLeft}>
              <span className={s.exchangeIcon} aria-hidden="true">
                {isComplete ? <Check /> : <ArrowLeftRight />}
              </span>
              <div className={s.exchangeCopy}>
                <p className={s.exchangeText}>{exchangeHeadline}</p>
              </div>
            </div>

            <div className={s.exchangeActions}>
              {isComplete ? (
                <button
                  type="button"
                  className={s.readyButton}
                  onClick={onFinish}
                >
                  Done
                </button>
              ) : isUnconfirmed ? (
                <ActionButton
                  pending={stage.isChecking}
                  disabled={stage.isChecking}
                  onClick={source.checkStatus}
                >
                  Check status
                </ActionButton>
              ) : !isEditing ? (
                <button
                  type="button"
                  className={s.unreadyButton}
                  disabled={pending !== null}
                  onClick={source.editItems}
                >
                  {pending === "edit" ? "Unreadying…" : "Unready"}
                </button>
              ) : unevenTrade ? (
                <button type="button" className={s.unevenButton} disabled>
                  Uneven trade
                </button>
              ) : (
                <button
                  type="button"
                  className={s.readyButton}
                  disabled={!canReadyNow}
                  onClick={source.ready}
                >
                  {pending === "ready" ? "Readying…" : "Ready"}
                </button>
              )}
            </div>

            {!isComplete && isCountingDown && (
              <div className={s.countdownTrack}>
                <div
                  className={s.countdownFill}
                  style={{ width: `${progressPct}%` }}
                />
              </div>
            )}
          </div>

          {/* Bottom Offer Panel: You Give */}
          <section className={s.offerPanel} aria-label="You Give">
            <div className={s.panelHeader}>
              <div className={s.panelHeaderLeft}>
                <Portrait
                  portrait={ownPortrait}
                  sealId={ownSealId}
                  diameter={42}
                />
                <h2 className={s.panelTitle}>You Give</h2>
              </div>
              <span
                className={s.statusPill}
                data-ready={
                  isComplete || own.status !== "editing" ? "true" : undefined
                }
              >
                <span className={s.statusDot} aria-hidden="true" />
                {isComplete
                  ? "Complete"
                  : own.status === "editing"
                    ? "Editing"
                    : "Ready"}
              </span>
            </div>
            {!isEditing && givenLines.length === 0 ? (
              <div className={s.stripEmptyCenter}>
                <EmptyState title="No items offered" illustration="trade" />
              </div>
            ) : (
              <div className={s.stripScroll}>
                {givenLines.map((line) => (
                  <OfferCard
                    key={line.id}
                    line={line}
                    editable={isEditing && !isUnconfirmed}
                    maxOwned={Math.max(ownedOf(line.id), line.quantity)}
                    onSetQuantity={(qty) => source.setQuantity(line.id, qty)}
                    onInspect={(item, origin) => setZoomed({ item, origin })}
                  />
                ))}
                {isEditing && !isUnconfirmed && (
                  <button
                    type="button"
                    className={s.addTile}
                    data-active={sideTab === "add" ? "true" : undefined}
                    onClick={() => setSideTab("add")}
                  >
                    <Plus aria-hidden="true" />
                    Add items
                  </button>
                )}
              </div>
            )}
          </section>
        </div>

        {/* Right 416px Dual-Mode Panel */}
        <aside className={s.sidePanel} aria-label="Trade tools">
          <div className={s.sideTabHeader}>
            <TabBar
              label="Trade panel"
              layout="stretch"
              bordered={false}
              value={isComplete ? "chat" : sideTab}
              onValueChange={setSideTab}
              tabs={[
                {
                  value: "chat",
                  label: "Conversation",
                  dot: unreadChat ? "gold" : undefined,
                  dotLabel: unreadChat ? "Unread messages" : undefined,
                },
                {
                  value: "add",
                  label: "Add Items",
                  disabled: isComplete,
                },
              ]}
            />
          </div>
          <div className={s.sideTabPanel} role="tabpanel">
            {isComplete || sideTab === "chat"
              ? conversationTabContent
              : addItemsTabContent}
          </div>
        </aside>
      </div>

      <StageZoomOverlay
        isOpen={zoomed !== null}
        ariaLabel={
          zoomed
            ? zoomed.item.kind === "card"
              ? zoomed.item.name
              : zoomed.item.product
            : "Inspect item"
        }
        origin={zoomed?.origin ?? null}
        onClose={() => setZoomed(null)}
      >
        {zoomed ? (
          zoomed.item.kind === "card" ? (
            <CardFace
              url={zoomed.item.faceUrl}
              name={zoomed.item.name}
              finish={zoomed.item.finish}
              interactiveFoil
              hideFinishTag
              loading="eager"
            />
          ) : (
            (() => {
              const packLine = classifyMtgjsonProductLine(
                undefined,
                undefined,
                zoomed.item.product,
              );
              return (
                <div className={s.zoomPackStage}>
                  <SealedPreviewStage
                    setCode={zoomed.item.setCode ?? "MTG"}
                    setName={zoomed.item.setName}
                    title={zoomed.item.product}
                    productLine={packLine}
                    modelKind={productLineToModelKind(packLine)}
                    artUrl={zoomed.item.keyArtUrl ?? null}
                    size={zoomed.origin.width}
                    interactive
                    zoomable={false}
                    framed={false}
                  />
                </div>
              );
            })()
          )
        ) : null}
      </StageZoomOverlay>

      <ConfirmationDialog
        {...cancelDecision}
        open={isConfirmingCancel}
        returnFocusRef={cancelButton}
        onCancel={() => setIsConfirmingCancel(false)}
        onConfirm={() => {
          setIsConfirmingCancel(false);
          source.cancel();
        }}
      />
    </section>
  );
}
