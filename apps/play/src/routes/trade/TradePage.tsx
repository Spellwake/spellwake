import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import NumberFlow from "@number-flow/react";
import { usePageTitle } from "../../atoms/page-title";
import {
  ArrowLeftRight,
  Check,
  ChevronLeft,
  Handshake,
  Plus,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ConfirmationDialog,
  EmptyState,
  QuantityControl,
  RadioGroup,
  TabBar,
  TextField,
  TradeClosedNotice,
} from "@spellwake/ui";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
} from "@spellwake/sealed-products";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { useAccountSummary } from "../../data/account";
import { CONNECTED_IDENTITY } from "../../account/connected-account";
import { SetBadge } from "../../components/SetBadge";
import { SealedPreviewStage } from "../../components/stage";
import { useShellLayout } from "../../lib/display-scale";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { COIN_ICON_SRC as COIN } from "../../lib/coin-asset";
import type { ListingItem } from "../../market/listing-sources";
import {
  CardZoomOverlay,
  computeCardZoomOrigin,
  computeZoomOrigin,
  StageZoomOverlay,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import { formatDisplayTreatment, ListingArt } from "../market/ListingDialogs";
import { clearElementTilt, unifiedTileTilt } from "../cards/card-tilt";
import * as marketCss from "../market/market.css";
import { SealedProductStill } from "../packs/SealedProductStill";
import {
  canSend,
  MESSAGE_LIMIT,
  type MessagingSource,
} from "../../messaging/messaging-sources";
import {
  ChatAvatarTooltip,
  MessageConversation,
  MessageSystemDivider,
  type ConversationMessage,
} from "../messages/MessageThread";
import * as msgCss from "../messages/messages.css";
import {
  shouldBlurContentWarningCard,
  useContentWarningBlurred,
  useContentWarningRevision,
} from "../cards/card-preview-policy";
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
import {
  hasTradeOfferSlot,
  isSidewaysTradeCard,
  isTradeSlotLifted,
  makeTradeOfferSlotKey,
  shouldApplyTradeOfferTilt,
} from "./trade-inspect-helpers";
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
      number: asset.collectorNumber ?? null,
      finish: asset.finish ?? "nonfoil",
      layout: asset.layout ?? null,
      promoTypes: asset.promoTypes ?? null,
      backUrl: asset.backUrl ?? null,
      borderColor: asset.borderColor ?? null,
      squareCorners: asset.squareCorners === true,
      serialNumber: asset.serialNumber ?? null,
      ...(asset.neonColor ? { neonColor: asset.neonColor } : {}),
      ...(asset.patternKind ? { patternKind: asset.patternKind } : {}),
      rarity: null,
      faceUrl: asset.faceUrl ?? asset.artUrl,
      artUrl: asset.artUrl,
      type: asset.typeLine ?? null,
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
  const blurred = useContentWarningBlurred(
    asset.kind === "card" ? asset.name : "",
  );
  if (asset.kind === "coin") {
    return <img className={s.tileCoin} src={COIN} alt="" draggable={false} />;
  }
  if (asset.kind === "pack") {
    const productLine = classifyMtgjsonProductLine(
      undefined,
      undefined,
      asset.name,
    );
    const modelKind = resolveSealedModelKind(productLine, asset.name);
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
      style={
        blurred ? { filter: "blur(12px)", transform: "scale(1.08)" } : undefined
      }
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
  isLifted,
  onSetQuantity,
  onInspect,
}: {
  line: OfferLine;
  editable: boolean;
  maxOwned: number;
  isLifted: boolean;
  onSetQuantity?: (qty: number) => void;
  onInspect?: (
    item: ListingItem,
    origin: CardZoomOrigin,
    sourceRect: DOMRect,
  ) => void;
}): ReactElement {
  const [draft, setDraft] = useState<string | null>(null);
  const artSlotRef = useRef<HTMLSpanElement>(null);
  const artTiltRef = useRef<HTMLSpanElement>(null);
  const listingItem = toListingItem(line);
  const treatment =
    line.kind === "card" && line.finish
      ? formatDisplayTreatment(line.finish)
      : null;
  const allowCssTilt = shouldApplyTradeOfferTilt({
    item: listingItem,
    isLifted,
  });

  useLayoutEffect(() => {
    if (!allowCssTilt) clearElementTilt(artTiltRef.current);
  }, [allowCssTilt]);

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
    <span ref={artSlotRef} className={marketCss.productArtBox}>
      <span
        ref={artTiltRef}
        className={`${marketCss.productArtInner} ${s.offerArtLiftedTarget}`}
        data-lifted={isLifted ? "true" : undefined}
        aria-hidden={isLifted || undefined}
      >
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
        data-card-tile=""
        {...unifiedTileTilt(artTiltRef, {
          scale: 1.025,
          disabled: !allowCssTilt,
        })}
      >
        {listingItem && onInspect ? (
          <button
            type="button"
            className={s.offerArtButton}
            aria-label={`Inspect ${line.name}`}
            data-lifted={isLifted ? "true" : undefined}
            onClick={(event) => {
              const rect =
                artSlotRef.current?.getBoundingClientRect() ??
                event.currentTarget.getBoundingClientRect();
              onInspect(
                listingItem,
                listingItem.kind === "pack"
                  ? computeZoomOrigin(rect, { aspectRatio: 1, maxWidth: 540 })
                  : computeCardZoomOrigin(rect, {
                      rotated: isSidewaysTradeCard(listingItem),
                    }),
                rect,
              );
            }}
          >
            {artBox}
          </button>
        ) : (
          artBox
        )}

        <span className={marketCss.productBody}>
          <span
            className={`${marketCss.productTitle} ${s.offerName}`}
            title={line.name}
          >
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
                    {`· ${treatment}`}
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
                size="sm"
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
                  onChange: (text) => setDraft(text.replace(/[^0-9]/g, "")),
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
 * The full-screen trade room, as one split stage:
 * - You Receive and You Give, parted by the fixed-height deal bar with Ready and its 5s countdown
 * - Beside them the Conversation (the shared Messages components) or Add Items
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
    slotKey: string;
    item: ListingItem;
  } | null>(null);
  const [zoomOrigin, setZoomOrigin] = useState<CardZoomOrigin | null>(null);
  const [zoomSourceRect, setZoomSourceRect] = useState<DOMRect | null>(null);
  const [liftedSlotKey, setLiftedSlotKey] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const cancelButton = useRef<HTMLButtonElement>(null);
  const chatScroll = useRef<HTMLDivElement>(null);
  const inventoryListRef = useRef<HTMLDivElement>(null);
  const sidePanelRef = useRef<HTMLElement>(null);
  const isCompact = useShellLayout() === "compact";

  useEffect(() => {
    setVisibleCount(INVENTORY_PAGE_SIZE);
    inventoryListRef.current?.scrollTo({ top: 0 });
  }, [itemFilter, search]);

  const {
    stage,
    own,
    other,
    partner,
    pending,
    countdownEndsAt,
    unevenTrade,
    unevenDirection,
  } = source;
  usePageTitle(
    partner.name?.trim() ? `Trade with ${partner.name.trim()}` : null,
  );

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
  useContentWarningRevision();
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

  const isCompleteStage = stage.kind === "complete";
  const activeReceivedLines = isCompleteStage ? stage.received : other.lines;
  const activeGivenLines = isCompleteStage ? stage.gave : own.lines;

  useEffect(() => {
    if (stage.kind === "closed") {
      setZoomed(null);
      setLiftedSlotKey(null);
      setZoomOrigin(null);
      setZoomSourceRect(null);
      return;
    }
    if (
      zoomed &&
      !hasTradeOfferSlot(zoomed.slotKey, activeReceivedLines, activeGivenLines)
    ) {
      setZoomed(null);
      setLiftedSlotKey(null);
      setZoomOrigin(null);
      setZoomSourceRect(null);
    }
  }, [stage.kind, zoomed, activeReceivedLines, activeGivenLines]);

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

  const searchTokens = search.trim().toLowerCase().split(/\s+/).filter(Boolean);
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
    unevenDirection === "own_short" ? (
      "Your offer is below fair value. Add items or coins to balance it"
    ) : unevenDirection === "partner_short" ? (
      `${partner.name}’s offer is below fair value. Ask for more items or coins`
    ) : (
      "Uneven trade: adjust offers to enable Ready"
    )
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
    <MessageConversation
      scrollRef={chatScroll}
      ariaLabel={`Conversation with ${partner.name}`}
      loading={Boolean(thread && thread.state === "loading")}
      currentUsername={
        messaging?.status === "ready" ? messaging.currentUsername : null
      }
      onToggleReaction={
        messaging?.status === "ready" ? messaging.toggleReaction : undefined
      }
      messages={
        messaging?.status === "ready" && thread
          ? thread.events
              .filter((event) => event.kind === "message")
              .map((event): ConversationMessage => ({
                id: event.id,
                body: event.body,
                createdAt: event.sentAt,
                senderKey: event.isMine ? "mine" : "partner",
                isMine: event.isMine,
                reactions: event.reactions,
              }))
          : []
      }
      beforeMessages={
        messaging?.status === "ready" && thread?.hasOlder ? (
          <p className={msgCss.quiet}>
            <ActionButton treatment="compact-form" onClick={thread.loadOlder}>
              Earlier messages
            </ActionButton>
          </p>
        ) : undefined
      }
      empty={
        messaging?.status !== "ready" || !thread ? (
          <div className={msgCss.empty}>
            <EmptyState
              title={`Chat with ${partner.name}`}
              illustration="conversation"
            />
          </div>
        ) : (
          <MessageSystemDivider>
            Trade room open with {partner.name}
          </MessageSystemDivider>
        )
      }
      afterMessages={
        messaging?.status === "ready" && thread ? (
          <>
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
        ) : undefined
      }
      renderAvatar={() => (
        <ChatAvatarTooltip label={partner.name}>
          <Portrait
            portrait={partner.portrait}
            sealId={partner.sealId ?? undefined}
            diameter={30}
          />
        </ChatAvatarTooltip>
      )}
      statusBar={
        messaging?.status === "ready" &&
        messaging.delivery.state === "unconfirmed" ? (
          <div className={s.deliveryStatusBar} role="status">
            <span>Couldn’t confirm delivery status.</span>
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              pending={messaging.delivery.isChecking}
              onClick={messaging.checkDelivery}
            >
              Check delivery
            </ActionButton>
          </div>
        ) : undefined
      }
      composer={
        messaging?.status === "ready"
          ? {
              label: `Message ${partner.name}`,
              placeholder: isComplete
                ? "Trade room closed"
                : `Message ${partner.name}…`,
              value: isComplete ? "" : messaging.draft,
              maxLength: MESSAGE_LIMIT * 2,
              disabled:
                isComplete || (thread ? !thread.person.canContact : false),
              canSubmit:
                !isComplete &&
                canSend(messaging.draft) &&
                messaging.delivery.state !== "unconfirmed",
              isSending: messaging.delivery.state === "sending",
              onChange: messaging.setDraft,
              onSend: messaging.send,
            }
          : null
      }
    />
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
        <RadioGroup
          treatment="segmented"
          label="Item category"
          value={itemFilter}
          onValueChange={setItemFilter}
          options={[
            { value: "card", label: "Cards" },
            { value: "pack", label: "Sealed" },
          ]}
        />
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
            <EmblemLoader label="Loading your collection" />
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
            const rowBlurred =
              item.kind === "card" && shouldBlurContentWarningCard(item.name);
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
                      style={
                        rowBlurred
                          ? { filter: "blur(10px)", transform: "scale(1.08)" }
                          : undefined
                      }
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
                      modelKind={resolveSealedModelKind(packLine, item.name)}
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
                    {treatment && <span>{`· ${treatment}`}</span>}
                  </span>
                </span>
                <span className={s.rowTrailing}>
                  {added > 0 ? (
                    <QuantityControl
                      label={item.name}
                      value={added}
                      size="xs"
                      removeOnDecrease={added <= 1}
                      canDecrease={added > 0}
                      canIncrease={available > 0}
                      onDecrease={() => source.setQuantity(item.id, added - 1)}
                      onIncrease={() => source.add(item.id)}
                    />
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
          <span
            className={s.coinBalance}
            aria-label={`${coinsHolding.toLocaleString("en-US")} coins owned`}
          >
            <img
              className={s.coinFooterIcon}
              src={COIN}
              alt=""
              draggable={false}
            />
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
                    isLifted={isTradeSlotLifted(
                      liftedSlotKey,
                      "receive",
                      line.id,
                    )}
                    onInspect={(item, origin, sourceRect) => {
                      const slotKey = makeTradeOfferSlotKey("receive", line.id);
                      setLiftedSlotKey(slotKey);
                      setZoomOrigin(origin);
                      setZoomSourceRect(sourceRect);
                      setZoomed({ slotKey, item });
                    }}
                  />
                ))}
              </div>
            )}
          </section>

          {/* The deal, with its 5-second countdown, at a fixed height */}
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
              <p className={s.exchangeText}>{exchangeHeadline}</p>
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
                    isLifted={isTradeSlotLifted(liftedSlotKey, "give", line.id)}
                    onSetQuantity={(qty) => source.setQuantity(line.id, qty)}
                    onInspect={(item, origin, sourceRect) => {
                      const slotKey = makeTradeOfferSlotKey("give", line.id);
                      setLiftedSlotKey(slotKey);
                      setZoomOrigin(origin);
                      setZoomSourceRect(sourceRect);
                      setZoomed({ slotKey, item });
                    }}
                  />
                ))}
                {isEditing && !isUnconfirmed && (
                  <button
                    type="button"
                    className={s.addTile}
                    data-active={sideTab === "add" ? "true" : undefined}
                    onClick={() => {
                      setSideTab("add");
                      // Stacked, the collection sits below the fold.
                      if (isCompact) {
                        sidePanelRef.current?.scrollIntoView({ block: "end" });
                      }
                    }}
                  >
                    <Plus aria-hidden="true" />
                    Add items
                  </button>
                )}
              </div>
            )}
          </section>
        </div>

        {/* Conversation or Add Items */}
        <aside
          ref={sidePanelRef}
          className={s.sidePanel}
          aria-label="Trade tools"
        >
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

      <CardZoomOverlay
        card={
          zoomed && zoomed.item.kind === "card"
            ? {
                url: zoomed.item.faceUrl,
                backUrl: zoomed.item.backUrl ?? null,
                name: zoomed.item.name,
                finish: zoomed.item.finish,
                setCode: zoomed.item.setCode,
                layout: zoomed.item.layout,
                typeLine: zoomed.item.type,
                collectorNumber: zoomed.item.number,
                promoTypes: zoomed.item.promoTypes ?? null,
                borderColor: zoomed.item.borderColor ?? null,
                squareCorners: zoomed.item.squareCorners === true,
                serialNumber: zoomed.item.serialNumber ?? null,
                neonColor: zoomed.item.neonColor,
                patternKind: zoomed.item.patternKind,
              }
            : null
        }
        sourceRect={zoomSourceRect}
        origin={zoomOrigin}
        onClose={() => setZoomed(null)}
        onExitComplete={() => {
          setLiftedSlotKey(null);
          setZoomOrigin(null);
          setZoomSourceRect(null);
        }}
      />

      <StageZoomOverlay
        isOpen={zoomed !== null && zoomed.item.kind === "pack"}
        ariaLabel={
          zoomed && zoomed.item.kind === "pack"
            ? zoomed.item.product
            : "Inspect item"
        }
        origin={zoomOrigin}
        onClose={() => setZoomed(null)}
        onExitComplete={() => {
          setLiftedSlotKey(null);
          setZoomOrigin(null);
          setZoomSourceRect(null);
        }}
      >
        {zoomed && zoomed.item.kind === "pack"
          ? (() => {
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
                    modelKind={resolveSealedModelKind(
                      packLine,
                      zoomed.item.product,
                    )}
                    artUrl={zoomed.item.keyArtUrl ?? null}
                    size={zoomOrigin?.width ?? 480}
                    interactive
                    zoomable={false}
                    framed={false}
                  />
                </div>
              );
            })()
          : null}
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
