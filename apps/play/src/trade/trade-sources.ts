import type { PortraitSealId } from "@spellwake/rank-emblem/spec";
import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../cosmetics/card-foils";
import type { Portrait } from "../account/account-sources";

/**
 * One shared trade room between you and one other person:
 * - Each side edits only its own offer (cards, packs, or coins).
 * - Any add/remove/edit or Unready resets BOTH players to editing and cancels
 *   any active countdown.
 * - Trade-restricted accounts see "Uneven trade" (disabled) until the offer
 *   passes server fairness assessment.
 * - Once both players click Ready, a 5-second server-authoritative countdown
 *   runs and settles the trade atomically.
 * - Leaving via Back keeps the room open; rooms auto-close after 7 days of
 *   inactivity or when either player confirms Cancel trade.
 */

export type TradeItemKind = "card" | "pack" | "coin";

/** Something that can be offered: one printing and finish, one pack product, or coins. */
export type TradeAsset = {
  id: string;
  kind: TradeItemKind;
  name: string;
  /** "CMM · Foil", or null. Packs show set name; coins have none. */
  detail: string | null;
  /** A card's cropped artwork, or null. */
  artUrl: string | null;
  /** Full printed card face URL for Market-style card rendering, or null. */
  faceUrl?: string | null;
  /** 3-letter set code for SetBadge, or null. */
  setCode?: string | null;
  /** Card finish ("nonfoil", "foil", etc.), or null. */
  finish?: string | null;
  /** Optional Scryfall/MTG layout ("normal", "split", "planar", "transform", etc.). */
  layout?: string | null;
  /** Optional card type line (e.g. "Battle — Siege // ...") for zoom auto-rotation. */
  typeLine?: string | null;
  backUrl?: string | null;
  collectorNumber?: string | null;
  promoTypes?: readonly string[] | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  serialNumber?: string | null;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  /** A pack's set, which colours its wrapper. */
  setName: string | null;
};

/** An offered quantity of one asset. */
export type OfferLine = TradeAsset & { quantity: number };

/** What you may offer of one asset: what you own less what other trades hold. */
export type TradeHolding = TradeAsset & { owned: number };

/** "editing" is Not ready. */
export type Readiness = "editing" | "ready" | "confirmed";

export type TradeStage =
  | { kind: "open" }
  /** Settlement was requested and no answer came. Only Check status may settle it. */
  | { kind: "unconfirmed"; isChecking: boolean }
  | {
      kind: "complete";
      gave: readonly OfferLine[];
      received: readonly OfferLine[];
    }
  | { kind: "closed"; reason: "canceled" | "unavailable" };

/** The command in flight, which disables a second press. */
export type TradePending = "ready" | "edit" | "trade" | "cancel" | null;

export type TradeParty = {
  status: Readiness;
  lines: readonly OfferLine[];
};

export type TradeGap =
  | "loading"
  | "signed-out"
  | "unregistered"
  | "unavailable";

export type TradeSource =
  | { status: TradeGap }
  | {
      status: "ready";
      partner: {
        id: string;
        name: string;
        portrait: Portrait | null;
        sealId: PortraitSealId | null;
      };
      own: TradeParty;
      other: TradeParty;
      /** ISO timestamp when the 5-second mutual-ready countdown ends, or null. */
      countdownEndsAt: string | null;
      /** ISO timestamp when this inactive room auto-closes (7 days after last update). */
      expiresAt: string | null;
      /** True when either player is trade-restricted and the current offer is uneven. */
      unevenTrade: boolean;
      /** Which side is short of fair value when unevenTrade is true, without revealing exact coin amounts. */
      unevenDirection?: "own_short" | "partner_short" | "both" | null;
      /** Your own holdings, for Add items and quantity limits. */
      holdings: readonly TradeHolding[];
      holdingsState: "loading" | "ready" | "failed";
      stage: TradeStage;
      pending: TradePending;
      /** A passive message to say once, such as a known rejection. */
      notice: string | null;
      dismissNotice: () => void;
      /** Sets one offered quantity. Zero removes the line. */
      setQuantity: (assetId: string, quantity: number) => void;
      /** Adds one more of an asset. */
      add: (assetId: string) => void;
      ready: () => void;
      /** Unreadies both players and cancels any active countdown. */
      editItems: () => void;
      /** Triggers atomic settlement once the 5s countdown finishes. */
      trade: () => void;
      /** Closes the trade for both people. */
      cancel: () => void;
      /** Asks again about an unconfirmed settlement, never sending a duplicate. */
      checkStatus: () => void;
    };

export type ReadyTrade = Extract<TradeSource, { status: "ready" }>;

/** Where a trade room lives. `from` is the surface Back and Done return to. */
export const tradePath = (personId: string): string =>
  `/collection/trade/${encodeURIComponent(personId)}`;

export const COINS_ID = "coins";

/** A quantity limited to a whole number between zero and what is owned. */
export const capQuantity = (quantity: number, owned: number): number =>
  Math.max(0, Math.min(Math.max(0, owned), Math.floor(quantity)));

/** Lines that ask for more than is owned, with the concise reason to show. */
export function shortfalls(
  lines: readonly OfferLine[],
  holdings: readonly TradeHolding[],
): { id: string; reason: string }[] {
  return lines.flatMap((line) => {
    const owned = holdings.find((held) => held.id === line.id)?.owned ?? 0;
    if (line.quantity <= owned) return [];
    return [
      {
        id: line.id,
        reason:
          line.kind === "coin"
            ? `${owned.toLocaleString("en-US")} coins available.`
            : owned === 0
              ? `${line.name} is no longer available.`
              : `Only ${owned} ${line.name} available.`,
      },
    ];
  });
}

/**
 * Ready needs something offered on either side (one-sided gifts allowed for
 * unrestricted accounts), every own line covered, and not blocked as uneven
 * for a trade-restricted participant.
 */
export function canMarkReady(
  own: readonly OfferLine[],
  other: readonly OfferLine[],
  holdings: readonly TradeHolding[],
  unevenTrade = false,
): boolean {
  if (unevenTrade) return false;
  const offers = (lines: readonly OfferLine[]) =>
    lines.some((line) => line.quantity > 0);
  return (
    (offers(own) || offers(other)) && shortfalls(own, holdings).length === 0
  );
}

/** Sets one line, adding or removing it, keeping the order lines were added in. */
export function withQuantity(
  lines: readonly OfferLine[],
  asset: TradeAsset,
  quantity: number,
): OfferLine[] {
  const exists = lines.some((line) => line.id === asset.id);
  const next = exists
    ? lines.map((line) => (line.id === asset.id ? { ...line, quantity } : line))
    : [...lines, { ...asset, quantity }];
  return next.filter((line) => line.quantity > 0);
}

/** Coins last, as the trays order them. */
export const inTrayOrder = (lines: readonly OfferLine[]): OfferLine[] => [
  ...lines.filter((line) => line.kind !== "coin"),
  ...lines.filter((line) => line.kind === "coin"),
];

/** The status line's words, naming the other person. */
export function statusWords(
  own: Readiness,
  other: Readiness,
  partner: string,
): string | null {
  if (own === "editing") {
    return other === "ready"
      ? `${partner} is ready ⸺ click Ready when your offer is set`
      : null;
  }
  if (own === "confirmed") return `Completing trade with ${partner}…`;
  return other === "editing" ? `Waiting for ${partner}…` : "Both ready";
}
