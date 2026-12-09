import type {
  EventCardSource,
  EventLimitedOwnership,
  EventOrigin,
  EventPackFundingMode,
  EventPlayMode,
  EventState,
  EventTournamentStructure,
  EventVisibility,
} from "@spellwake/application-contracts";

export interface TableParticipantPreview {
  id: string;
  seatIndex: number;
  controllerKind: "human" | "ai";
  aiTier: "normal" | "advanced" | null;
  teamRef: string | null;
  accountId: string | null;
  username: string;
  isSelf: boolean;
  deckSubmitted?: boolean;
  deckRevisionId?: string | null;
  isReady?: boolean;
  ownedPacksUsed?: number;
}

export interface TablePackEntry {
  sealedProductId: string;
  setCode: string;
  setName: string | null;
  title: string;
  quantity: number;
  productLine: string | null;
  physicalModelKind: string | null;
}

export interface TablePrizeSlot {
  id: string;
  targetRank: number;
  sourceKind: "host_asset" | "supply_purchase" | "system_coin_pool";
  quantity: number;
  assetKind: "card" | "sealed_product" | "coin";
  label: string;
  setCode: string | null;
  setName: string | null;
  productLine: string | null;
  physicalModelKind: string | null;
  externalPrintingRef: string | null;
  finish: string | null;
  promoTypes: readonly string[] | null;
  frameEffects: readonly string[] | null;
  borderColor: string | null;
  fullArt: boolean;
  squareCorners: boolean;
}

export interface TableLentDeck {
  id: string;
  participantId: string;
  deckId: string;
  deckRevisionId: string;
  deckName: string;
}

export interface TableChatMessage {
  id: string;
  senderAccountId: string | null;
  kind: "message" | "system";
  body: string;
  createdAt: string;
}

export interface TableSummary {
  id: string;
  origin: EventOrigin;
  hostAccountId: string | null;
  hostIsSpectator: boolean;
  hostUsername: string;
  playMode: EventPlayMode;
  visibility: EventVisibility;
  title: string;
  flightLabel: string | null;
  cardSource: EventCardSource;
  tournamentStructure: EventTournamentStructure;
  tableProfileRevisionId: string | null;
  tableProfileKey: string | null;
  formatId: string | null;
  commanderBracket: number | null;
  setCode?: string | null;
  setName?: string | null;
  packMixLabel?: string | null;
  cubeRevisionId?: string | null;
  cubeName?: string | null;
  cubeCardCount?: number | null;
  cubeFaceArtUrl?: string | null;
  isCommanderCube?: boolean;
  cubePackCount?: number | null;
  cubePackSize?: number | null;
  cubePicksPerPass?: number | null;
  cubeMinDeckSize?: number | null;
  cubeStartingLife?: number | null;
  requiredProductTitle?: string | null;
  requiredProductLine?: string | null;
  requiredProductModelKind?: string | null;
  requiredProductPackEquivalent?: number;
  packMix?: readonly TablePackEntry[];
  conspiracyEnabled?: boolean;
  limitedOwnership?: EventLimitedOwnership;
  packFundingMode?: EventPackFundingMode;
  targetSeats: number;
  minSeats: number;
  totalRounds: number;
  currentRound: number;
  allowAiBots: boolean;
  allowCustomCards: boolean;
  shareHostDecks: boolean;
  planechaseEnabled: boolean;
  rangeOfInfluence: number | null;
  isTwoHeadedGiant: boolean;
  isRanked: boolean;
  entryProductUnitCoins: number;
  requiredSealedProductId?: string | null;
  requiredProductQty: number;
  prizeFeePerPlayerCoins: number;
  hostExtraFeeCoins: number;
  systemEntryCoins: number;
  prizePoolCoins?: number;
  state: EventState;
  startsAt: string | null;
  lobbyExpiresAt: string | null;
  countdownEndsAt?: string | null;
  createdAt: string;
  filledSeats: number;
  isHost: boolean;
  isMember: boolean;
  hasFriendInLobby: boolean;
  participantsPreview: TableParticipantPreview[];
}

function str(v: unknown, fallback = ""): string {
  return typeof v === "string" ? v : fallback;
}

function nullableStr(v: unknown): string | null {
  return typeof v === "string" && v.length > 0 ? v : null;
}

function num(v: unknown, fallback = 0): number {
  if (typeof v === "number" && Number.isFinite(v)) return v;
  if (typeof v === "string" && v.trim() !== "") {
    const parsed = Number(v);
    if (Number.isFinite(parsed)) return parsed;
  }
  return fallback;
}

function bool(v: unknown, fallback = false): boolean {
  return typeof v === "boolean" ? v : fallback;
}

export function parseParticipant(raw: Record<string, unknown>): TableParticipantPreview {
  const controllerKind = raw.controller_kind === "ai" ? "ai" : "human";
  const aiTier =
    raw.ai_tier === "advanced"
      ? "advanced"
      : raw.ai_tier === "normal"
        ? "normal"
        : null;
  const fallbackName =
    controllerKind === "ai"
      ? aiTier === "advanced"
        ? "Advanced Bot"
        : "Bot"
      : "Player";

  return {
    id: str(raw.id),
    seatIndex: num(raw.seat_index, 0),
    controllerKind,
    aiTier,
    teamRef: nullableStr(raw.team_ref),
    accountId: nullableStr(raw.account_id),
    username: str(raw.username, fallbackName),
    isSelf: bool(raw.is_self, false),
    deckSubmitted:
      typeof raw.deckSubmitted === "boolean"
        ? raw.deckSubmitted
        : raw.deck_revision_id != null,
    deckRevisionId: nullableStr(raw.deck_revision_id),
    isReady:
      controllerKind === "ai" ? true : bool(raw.is_ready, false),
    ownedPacksUsed: num(raw.owned_packs_used, 0),
  };
}

function strArr(v: unknown): string[] | null {
  if (!Array.isArray(v)) return null;
  const out = v.filter((x): x is string => typeof x === "string" && x.length > 0);
  return out.length > 0 ? out : null;
}

export function parsePrizeSlot(raw: Record<string, unknown>): TablePrizeSlot {
  const sourceKind =
    raw.source_kind === "host_asset"
      ? "host_asset"
      : raw.source_kind === "supply_purchase"
        ? "supply_purchase"
        : "system_coin_pool";
  const directSealed =
    raw.sealed_product && typeof raw.sealed_product === "object"
      ? (raw.sealed_product as Record<string, unknown>)
      : null;
  const assetDef =
    raw.asset_definition && typeof raw.asset_definition === "object"
      ? (raw.asset_definition as Record<string, unknown>)
      : null;
  const assetSealed =
    assetDef?.sealed_product && typeof assetDef.sealed_product === "object"
      ? (assetDef.sealed_product as Record<string, unknown>)
      : null;
  const printing =
    assetDef?.printing && typeof assetDef.printing === "object"
      ? (assetDef.printing as Record<string, unknown>)
      : null;

  const sealed = directSealed ?? assetSealed;
  if (printing) {
    const defObj =
      printing.definition && typeof printing.definition === "object"
        ? (printing.definition as Record<string, unknown>)
        : null;
    const setObj =
      printing.set && typeof printing.set === "object"
        ? (printing.set as Record<string, unknown>)
        : null;
    return {
      id: str(raw.id),
      targetRank: Math.max(1, num(raw.target_rank, 1)),
      sourceKind,
      quantity: Math.max(1, num(raw.quantity, 1)),
      assetKind: "card",
      label: str(defObj?.name, "Card prize"),
      setCode: nullableStr(setObj?.code)?.toUpperCase() ?? null,
      setName: nullableStr(setObj?.name),
      productLine: null,
      physicalModelKind: null,
      externalPrintingRef: nullableStr(printing.external_printing_ref),
      finish: nullableStr(printing.finish),
      promoTypes: strArr(printing.promo_types),
      frameEffects: strArr(printing.frame_effects),
      borderColor: nullableStr(printing.border_color),
      fullArt: bool(printing.full_art, false),
      squareCorners: bool(printing.square_corners, false),
    };
  }
  if (sealed) {
    const setObj =
      sealed.set && typeof sealed.set === "object"
        ? (sealed.set as Record<string, unknown>)
        : null;
    return {
      id: str(raw.id),
      targetRank: Math.max(1, num(raw.target_rank, 1)),
      sourceKind,
      quantity: Math.max(1, num(raw.quantity, 1)),
      assetKind: "sealed_product",
      label: str(sealed.title, "Sealed prize"),
      setCode: nullableStr(sealed.set_code)?.toUpperCase() ?? null,
      setName: nullableStr(setObj?.name),
      productLine: nullableStr(sealed.product_line),
      physicalModelKind: nullableStr(sealed.physical_model_kind),
      externalPrintingRef: null,
      finish: null,
      promoTypes: null,
      frameEffects: null,
      borderColor: null,
      fullArt: false,
      squareCorners: false,
    };
  }
  return {
    id: str(raw.id),
    targetRank: Math.max(1, num(raw.target_rank, 1)),
    sourceKind,
    quantity: Math.max(1, num(raw.quantity, 1)),
    assetKind: "coin",
    label: "Coin prize",
    setCode: null,
    setName: null,
    productLine: null,
    physicalModelKind: null,
    externalPrintingRef: null,
    finish: null,
    promoTypes: null,
    frameEffects: null,
    borderColor: null,
    fullArt: false,
    squareCorners: false,
  };
}

export function parseLentDeck(raw: Record<string, unknown>): TableLentDeck {
  const deckObj =
    raw.deck && typeof raw.deck === "object"
      ? (raw.deck as Record<string, unknown>)
      : null;
  return {
    id: str(raw.id),
    participantId: str(raw.participant_id),
    deckId: str(raw.deck_id),
    deckRevisionId: str(raw.deck_revision_id),
    deckName: str(deckObj?.name, str(raw.deck_name, "Lent deck")),
  };
}

export function parseChatMessage(raw: Record<string, unknown>): TableChatMessage {
  return {
    id: str(raw.id),
    senderAccountId: nullableStr(raw.sender_account_id),
    kind: raw.kind === "system" ? "system" : "message",
    body: str(raw.body),
    createdAt: str(raw.created_at, new Date().toISOString()),
  };
}

export function parseTableSummary(raw: Record<string, unknown>): TableSummary {
  const rawParticipants = Array.isArray(raw.participants_preview)
    ? raw.participants_preview
    : [];
  const participantsPreview = rawParticipants
    .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === "object"))
    .map(parseParticipant);

  return {
    id: str(raw.id),
    origin: (str(raw.origin, "player") as EventOrigin),
    hostAccountId: nullableStr(raw.host_account_id),
    hostIsSpectator: bool(raw.host_is_spectator, false),
    hostUsername: str(raw.host_username, raw.origin === "player" ? "Host" : "Spellwake"),
    playMode: raw.play_mode === "open" ? "open" : "collection",
    visibility: (str(raw.visibility, "open") as EventVisibility),
    title: str(raw.title, "Untitled Table"),
    flightLabel: nullableStr(raw.flight_label),
    cardSource: (str(raw.card_source, "constructed") as EventCardSource),
    tournamentStructure: (str(raw.tournament_structure, "single_match") as EventTournamentStructure),
    tableProfileRevisionId: nullableStr(raw.table_profile_revision_id),
    tableProfileKey: nullableStr(raw.table_profile_key),
    formatId: nullableStr(raw.format_id),
    commanderBracket: raw.commander_bracket != null ? num(raw.commander_bracket) : null,
    setCode: nullableStr(raw.set_code)?.toUpperCase() ?? null,
    setName: nullableStr(raw.set_name),
    packMixLabel: nullableStr(raw.pack_mix_label),
    cubeRevisionId: nullableStr(raw.cube_revision_id),
    cubeName: nullableStr(raw.cube_name),
    cubeCardCount: raw.cube_card_count != null ? num(raw.cube_card_count) : null,
    cubeFaceArtUrl: nullableStr(raw.cube_face_art_url),
    isCommanderCube: bool(raw.is_commander_cube, false),
    cubePackCount:
      raw.cube_pack_count != null ? num(raw.cube_pack_count) : null,
    cubePackSize: raw.cube_pack_size != null ? num(raw.cube_pack_size) : null,
    cubePicksPerPass:
      raw.cube_picks_per_pass != null ? num(raw.cube_picks_per_pass) : null,
    cubeMinDeckSize:
      raw.cube_min_deck_size != null ? num(raw.cube_min_deck_size) : null,
    cubeStartingLife:
      raw.cube_starting_life != null ? num(raw.cube_starting_life) : null,
    requiredProductTitle: nullableStr(raw.required_product_title),
    requiredProductLine: nullableStr(raw.required_product_line),
    requiredProductModelKind: nullableStr(raw.required_product_model_kind),
    requiredProductPackEquivalent: num(raw.required_product_pack_equivalent, 1),
    packMix: Array.isArray(raw.pack_mix)
      ? (raw.pack_mix as unknown[])
          .filter((item): item is Record<string, unknown> => Boolean(item) && typeof item === "object")
          .map((item): TablePackEntry => ({
            sealedProductId: str(item.sealedProductId ?? item.sealed_product_id, ""),
            setCode: str(item.setCode ?? item.set_code, "").toUpperCase(),
            setName: nullableStr(item.setName ?? item.set_name),
            title: str(item.title, "Booster Pack"),
            quantity: Math.max(1, num(item.quantity, 1)),
            productLine: nullableStr(item.productLine ?? item.product_line),
            physicalModelKind: nullableStr(item.physicalModelKind ?? item.physical_model_kind),
          }))
          .filter((item) => Boolean(item.setCode))
      : [],
    conspiracyEnabled: bool(raw.conspiracy_enabled, false),
    limitedOwnership: (str(raw.limited_ownership, "open_free") as EventLimitedOwnership),
    packFundingMode: (str(raw.pack_funding_mode, "none") as EventPackFundingMode),
    targetSeats: Math.max(2, num(raw.target_seats, 2)),
    minSeats: Math.max(2, num(raw.min_seats, 2)),
    totalRounds: Math.max(1, num(raw.total_rounds, 1)),
    currentRound: num(raw.current_round, 0),
    allowAiBots: bool(raw.allow_ai_bots, false),
    allowCustomCards: bool(raw.allow_custom_cards, false),
    shareHostDecks: bool(raw.share_host_decks, false),
    planechaseEnabled: bool(raw.planechase_enabled, false),
    rangeOfInfluence: raw.range_of_influence != null ? num(raw.range_of_influence) : null,
    isTwoHeadedGiant: bool(raw.is_two_headed_giant, false),
    isRanked: bool(raw.is_ranked, false),
    entryProductUnitCoins: num(raw.entry_product_unit_coins, 0),
    requiredSealedProductId: nullableStr(raw.required_sealed_product_id),
    requiredProductQty: num(raw.required_product_qty, 0),
    prizeFeePerPlayerCoins: num(raw.prize_fee_per_player_coins, 0),
    hostExtraFeeCoins: num(raw.host_extra_fee_coins, 0),
    systemEntryCoins: num(raw.system_entry_coins, 0),
    ...(raw.prize_pool_coins != null
      ? { prizePoolCoins: num(raw.prize_pool_coins, 0) }
      : {}),
    state: (str(raw.state, "lobby") as EventState),
    startsAt: nullableStr(raw.starts_at),
    lobbyExpiresAt: nullableStr(raw.lobby_expires_at),
    countdownEndsAt: nullableStr(raw.countdown_ends_at),
    createdAt: str(raw.created_at, new Date().toISOString()),
    filledSeats: num(raw.filled_seats, participantsPreview.length),
    isHost: bool(raw.is_host, false),
    isMember: bool(raw.is_member, false),
    hasFriendInLobby: bool(raw.has_friend_in_lobby, false),
    participantsPreview,
  };
}

export function cardSourceLabel(source: EventCardSource): string {
  switch (source) {
    case "constructed":
      return "Constructed";
    case "booster_draft":
      return "Booster Draft";
    case "sealed_deck":
      return "Sealed";
    case "prerelease_sealed":
      return "Prerelease Sealed";
    case "cube_draft":
      return "Cube Draft";
    case "cube_sealed":
      return "Cube Sealed";
  }
}

export function structureLabel(structure: EventTournamentStructure, totalRounds: number): string {
  switch (structure) {
    case "single_match":
      return "Single Match";
    case "swiss":
      return totalRounds > 1 ? `${totalRounds} rounds · Swiss` : "Swiss";
    case "single_elimination":
      return totalRounds > 1 ? `${totalRounds} rounds · Single Elim` : "Single Elimination";
    case "round_robin":
      return "Round Robin";
    case "multiplayer_pods":
      return "Multiplayer Pod";
  }
}

export function tableProfileLabel(key: string | null): string {
  switch (key) {
    case "duel_1v1":
      return "1v1 Duel";
    case "commander_ffa":
      return "Commander Pod";
    case "two_headed_giant":
      return "Two-Headed Giant";
    case "three_headed_giant":
      return "Three-Headed Giant";
    case "archenemy":
      return "Archenemy";
    case "emperor":
      return "Emperor";
    case "kingdoms":
    case "kingdom":
      return "Kingdoms";
    case "star":
    case "pentagram":
      return "Star";
    case "free_for_all":
      return "Free-for-All";
    default:
      if (key && key.trim().length > 0) {
        return key
          .replace(/_/g, " ")
          .replace(/\b\w/g, (c) => c.toUpperCase());
      }
      return "Standard Table";
  }
}

/**
 * Single source of truth for Limited card-ownership language across Host Table,
 * Tables Browser, Join Table, Table Lobby, and League Events.
 */
export function limitedOwnershipLabel(
  ownership: EventLimitedOwnership | undefined,
): string | null {
  switch (ownership) {
    case "keeper":
      return "Keep cards";
    case "host_keeps_all":
      return "Host keeps cards";
    case "system_phantom":
    case "open_free":
      return "Phantom · Cards not kept";
    default:
      return null;
  }
}

export interface CoinPayoutRow {
  /** Numeric rank (1..4) for place-based payouts, or null for record-based payouts. */
  rank: number | null;
  /** Display label ("1st", "2nd", "3–0", "2–1", "1–2"). */
  label: string;
  /** Coin payout per qualifying player. */
  amount: number;
  /** True for the top placement / record tier. */
  isFirst: boolean;
}

/**
 * Computes coin payouts matching `app.settle_collection_event_prizes`:
 * - System-scheduled Limited 8p pods: record-based (`3–0` 50%+rem, `2–1` 40%/3, `1–2` 10%/3).
 * - Constructed / player-hosted (4+ seats): top 4 (`50 / 30 / 10 / 10%`).
 * - 2–3 seats: top 2 (`65 / 35%`).
 */
export function computeCoinPayoutRows(opts: {
  prizePoolCoins: number;
  targetSeats: number;
  isSystemLimited: boolean;
}): CoinPayoutRow[] {
  const { prizePoolCoins, targetSeats, isSystemLimited } = opts;
  if (prizePoolCoins <= 0) return [];
  if (isSystemLimited) {
    const secondEach = Math.floor((prizePoolCoins * 40) / 100 / 3);
    const oneTwoEach = Math.floor((prizePoolCoins * 10) / 100 / 3);
    const firstPrize = prizePoolCoins - secondEach * 3 - oneTwoEach * 3;
    return [
      { rank: null, label: "3–0", amount: firstPrize, isFirst: true },
      { rank: null, label: "2–1", amount: secondEach, isFirst: false },
      { rank: null, label: "1–2", amount: oneTwoEach, isFirst: false },
    ].filter((r) => r.amount > 0);
  }
  const rows: CoinPayoutRow[] =
    targetSeats >= 4
      ? [
          {
            rank: 1,
            label: "1st",
            amount: Math.floor((prizePoolCoins * 50) / 100),
            isFirst: true,
          },
          {
            rank: 2,
            label: "2nd",
            amount: Math.floor((prizePoolCoins * 30) / 100),
            isFirst: false,
          },
          {
            rank: 3,
            label: "3rd",
            amount: Math.floor((prizePoolCoins * 10) / 100),
            isFirst: false,
          },
          {
            rank: 4,
            label: "4th",
            amount: Math.floor((prizePoolCoins * 10) / 100),
            isFirst: false,
          },
        ]
      : [
          {
            rank: 1,
            label: "1st",
            amount: Math.floor((prizePoolCoins * 65) / 100),
            isFirst: true,
          },
          {
            rank: 2,
            label: "2nd",
            amount: prizePoolCoins - Math.floor((prizePoolCoins * 65) / 100),
            isFirst: false,
          },
        ];
  return rows.filter((r) => r.amount > 0);
}

export function totalPrizePoolCoins(table: TableSummary): number {
  if (typeof table.prizePoolCoins === "number" && table.prizePoolCoins >= 0) {
    return table.prizePoolCoins;
  }
  if (table.playMode === "open") return 0;
  return (
    (table.prizeFeePerPlayerCoins + table.systemEntryCoins) *
      Math.max(1, table.targetSeats) +
    table.hostExtraFeeCoins
  );
}

export function totalEntryCoins(table: TableSummary): number {
  if (table.playMode === "open") return 0;
  const packCoins =
    table.packFundingMode === "host_funded"
      ? 0
      : table.entryProductUnitCoins * Math.max(0, table.requiredProductQty);
  return (
    packCoins +
    table.prizeFeePerPlayerCoins +
    table.hostExtraFeeCoins +
    table.systemEntryCoins
  );
}

export function lobbyExpiryMs(table: TableSummary): number | null {
  if (table.lobbyExpiresAt) {
    const parsed = Date.parse(table.lobbyExpiresAt);
    if (Number.isFinite(parsed)) return parsed;
  }
  if (table.state === "lobby" && table.createdAt) {
    const created = Date.parse(table.createdAt);
    if (Number.isFinite(created)) return created + 30 * 60 * 1000;
  }
  return null;
}

export function initialsOf(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return "SW";
  const parts = cleaned.split(/\s+/);
  if (parts.length >= 2) {
    return `${parts[0]![0] ?? ""}${parts[1]![0] ?? ""}`.toUpperCase();
  }
  return cleaned.slice(0, 2).toUpperCase();
}
