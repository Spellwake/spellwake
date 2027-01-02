/**
 * Normalizes backend/Postgres rejection strings and snake_case error codes into
 * concise, human-readable product copy. Any raw internal code or unrecognized
 * machine identifier falls back cleanly to the caller's fallback message.
 */

const EXACT_OR_SUBSTRING_MAP: readonly (readonly [RegExp, string])[] = [
  // Predictions
  [
    /new accounts may place up to 500 coins in prediction orders per utc day/i,
    "New accounts can place up to 500 ¤ in predictions per day.",
  ],
  [
    /new accounts may hold at most [35] open prediction orders/i,
    "New accounts can have up to 5 open prediction orders at a time.",
  ],
  [/invalid whole-contract bid/i, "Enter a valid amount."],
  [
    /prediction order capacity reached/i,
    "This prediction has reached its order limit.",
  ],
  [
    /reservation exceeds supported precision|escrow exceeds precision/i,
    "Order amount is too large.",
  ],
  [/no unfilled units to cancel/i, "This order has already filled."],
  [
    /predictions unlock at account maturity/i,
    "Creating predictions unlocks after 7 days and 25 PvP matches.",
  ],
  [
    /trading must close at least 24 hours before observation starts/i,
    "Trading must close at least 24 hours before settlement begins.",
  ],
  [
    /at least one complete daily acceptance window required/i,
    "Choose a longer window so trading stays open for at least one full day.",
  ],
  [
    /qualified printing price unavailable|usable current exact-printing price required/i,
    "Current market price isn’t available for this printing yet.",
  ],

  // Marketplace listings & buy orders
  [
    /new accounts may have at most 5 active listings/i,
    "New accounts can have up to 5 active listings. Full market access unlocks after 7 days and 25 PvP matches.",
  ],
  [
    /price is outside the fair-market band for new accounts/i,
    "Price is outside the allowed range (trade-restricted new account).",
  ],
  [
    /listing price is below the minimum floor for new accounts/i,
    "Listing price is outside the allowed range (trade-restricted new account).",
  ],
  [
    /invalid whole-lot listing/i,
    "Price must be at least 1 ¤ per item.",
  ],
  [/invalid buy order parameters/i, "Enter a valid quantity and price."],
  [
    /must purchase at the lowest available ask price/i,
    "Purchases must match the lowest listed price.",
  ],
  [
    /^uneven_trade$/i,
    "Trade value is outside the allowed range (trade-restricted new account).",
  ],
  [
    /listing terms or state changed|listing quantity or revision changed/i,
    "This listing changed. Refresh and try again.",
  ],
  [
    /listing price is not evenly divisible for partial fills/i,
    "This listing must be bought in full.",
  ],
  [
    /buy order unavailable or self-fill blocked/i,
    "This buy order is unavailable.",
  ],
  [
    /marketplace selling unlocks at account maturity/i,
    "Selling unlocks after 7 days and 25 PvP matches.",
  ],

  // Direct trades & ante
  [
    /direct trades unlock at account maturity/i,
    "Direct trading unlocks after 7 days and 25 PvP matches.",
  ],
  [
    /direct trade bundles cannot contain the same asset on both sides/i,
    "Both sides can’t offer the same item.",
  ],
  [/trade is already terminal/i, "This trade has already ended."],
  [/^both_parties_required$/i, "Both players must be ready before confirming."],
  [
    /ante unlocks at account maturity/i,
    "Ante matches unlock after 7 days and 25 PvP matches.",
  ],
  [/ai ante requires randomized hidden system_pool decks/i, "AI ante requires random decks."],
  [
    /ai ante daily limit reached/i,
    "Daily AI ante limit reached (3 matches or 600 ¤ per day).",
  ],
  [/ante cannot be canceled at this basis/i, "Ante can no longer be canceled."],

  // Events, tournaments & unified lobby
  [
    /collection prize limited pods unlock at account maturity/i,
    "Prize draft pods unlock after 7 days and 25 PvP matches.",
  ],
  [
    /too many recent limited pod withdrawals/i,
    "You left several pods recently. Wait 5 minutes before joining another.",
  ],
  [
    /keeper event pack definition unavailable/i,
    "Packs for this event aren’t available right now.",
  ],
  [
    /cannot cancel entry hold after .* has started/i,
    "You can’t withdraw after the event has started.",
  ],
  [
    /collection weekly swiss tournaments unlock at account maturity/i,
    "Weekly tournaments unlock after 7 days and 25 PvP matches.",
  ],
  [/not enough available coins for swiss entry/i, "Insufficient balance to enter."],
  [
    /trade_restricted hosts cannot charge an extra coin fee/i,
    "New accounts can’t charge extra entry fees.",
  ],
  [
    /trade_restricted hosts cannot fund prizes from host inventory/i,
    "New accounts can’t fund prizes from their collection.",
  ],
  [
    /event lobby unavailable or caller is not host/i,
    "Only the host can do that.",
  ],
  [
    /advanced ai quota unavailable/i,
    "You’ve used all your Advanced Bot games for today.",
  ],
  [
    /basic bots are cooling down/i,
    "Basic Bots are cooling down. Try again tomorrow.",
  ],
  [
    /already in an active match/i,
    "Finish your active match before starting another.",
  ],
  [
    /account already has an active event/i,
    "You already have an active match or table in progress.",
  ],
  [
    /insufficient supply stock for bot packs|no active supply pool for bot entry packs|supply pool or sealed product unavailable/i,
    "Not enough packs in stock for another bot seat.",
  ],
  [
    /all target seats must be filled before starting/i,
    "All seats must be filled before starting.",
  ],

  // Packs, cubes, custom cards, quests & milestones
  [/owned pack unavailable/i, "This pack is no longer available."],
  [/recipe not qualified/i, "This pack isn’t available right now."],
  [/no unheld pack available/i, "This pack is currently reserved or unavailable."],
  [
    /container product definition unavailable|child booster recipe unavailable/i,
    "This product can’t be unpacked right now.",
  ],
  [/^active_card_limit_reached$/i, "You’ve reached your active custom card limit."],
  [/^supporter_required$/i, "Requires an Adept ($5+) Patreon membership."],
  [/^open_play_required$/i, "This option is only available in Open Play."],
  [/^not_playable$/i, "Fix rules issues on this card before testing it."],
  [/custom card is not playable/i, "Only playable custom cards can be added to a deck."],
  [/^unplayable_in_decks$/i, "This card is no longer playable and must be removed from your decks before saving."],
  [/invalid custom card payload/i, "Check your card fields and try again."],
  [/not current utc day/i, "Daily quests have reset. Refresh to see today’s quests."],
  [/^already_started$/i, "You already started this milestone today."],
  [/^already_active$/i, "This milestone is already active."],
  [/^not_found$/i, "Not found."],
  [/^not_active$/i, "This milestone is no longer active."],
  [
    /deck changed; reload before saving/i,
    "This deck changed elsewhere. Reopen it before saving.",
  ],
  [
    /unsupported or not legal in accepted revision/i,
    "Some cards in this deck aren’t legal in this format.",
  ],
  [/stale, not due or already reserved/i, "This lobby changed or already started."],
  [
    /authenticated current-epoch readiness required/i,
    "Bot isn’t ready yet. Wait a moment and try again.",
  ],
  [/selected revision changed/i, "A player updated their deck. Ready up again."],
  [/not enough available coins/i, "Insufficient balance."],
  [
    /batch step \d+ was rejected/i,
    "Couldn’t complete that action right now.",
  ],
  [
    /application service is temporarily unavailable/i,
    "Spellwake is temporarily unavailable. Try again in a moment.",
  ],
];

const SNAKE_OR_CODE_ONLY = /^[a-z0-9]+(?:_[a-z0-9]+)+$/;
const SINGLE_RAW_TOKEN = /^(?:invalid|stale|conflict|unauthorized|forbidden|unavailable|missing|denied)$/;

const PRICE_BAND_PATTERN =
  /^price must be between (\d[\d,]*) and (\d[\d,]*) (?:whole )?coins?\b(?:\s*\([^)]*\))?\.?$/i;
const BETWEEN_COINS_PATTERN =
  /\bbetween (\d[\d,]*) and (\d[\d,]*) (?:whole )?coins?\b/gi;
const AMOUNT_COINS_PATTERN = /\b(\d[\d,]*) (?:whole )?coins?\b/gi;

function normalizeCoinWords(text: string): string {
  return text
    .replace(BETWEEN_COINS_PATTERN, "between $1 ¤ and $2 ¤")
    .replace(AMOUNT_COINS_PATTERN, "$1 ¤");
}

/** Map a raw backend/RPC failure string to concise, user-friendly copy. */
export function friendlyErrorMessage(
  raw: string | null | undefined,
  fallback: string,
): string {
  const trimmed = raw?.trim();
  if (!trimmed) return fallback;
  const priceBandMatch = PRICE_BAND_PATTERN.exec(trimmed);
  if (priceBandMatch) {
    const low = Number(priceBandMatch[1]!.replace(/,/g, "")).toLocaleString("en-US");
    const high = Number(priceBandMatch[2]!.replace(/,/g, "")).toLocaleString("en-US");
    return `Price must be between ${low} ¤ and ${high} ¤ (trade-restricted new account).`;
  }
  for (const [pattern, replacement] of EXACT_OR_SUBSTRING_MAP) {
    if (pattern.test(trimmed)) return replacement;
  }
  if (SNAKE_OR_CODE_ONLY.test(trimmed) || SINGLE_RAW_TOKEN.test(trimmed.toLowerCase())) {
    return fallback;
  }
  const normalized = normalizeCoinWords(trimmed);
  // Ensure clean sentence casing if the backend returned a lowercase phrase.
  const capitalized =
    normalized.charAt(0) === normalized.charAt(0).toLowerCase()
      ? normalized.charAt(0).toUpperCase() + normalized.slice(1)
      : normalized;
  return /[.!?…]$/.test(capitalized) ? capitalized : `${capitalized}.`;
}

/** Only a rejected opening confirms that the player kept an owned pack. */
export function packOpeningError(reason: string): string {
  if (/recipe not qualified/i.test(reason))
    return "This pack can’t be opened yet. It’s still in your collection. Try again later.";
  return friendlyErrorMessage(reason, "Couldn’t open pack. Try again.");
}

/** Extract the first string reason from an API `fail.data` map and make it user-friendly. */
export function friendlyFailMessage(
  data: unknown,
  fallback: string,
): string {
  if (data && typeof data === "object") {
    if ("update" in data && data.update === "required")
      return "Update Spellwake before joining a new table.";
    const first = Object.values(data as Record<string, unknown>).find(
      (v): v is string => typeof v === "string" && v.trim().length > 0,
    );
    if (first) return friendlyErrorMessage(first, fallback);
  }
  return fallback;
}
