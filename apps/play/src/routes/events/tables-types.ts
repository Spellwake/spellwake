import type {
  EventCardSource,
  EventLimitedOwnership,
  EventOrigin,
  EventPackFundingMode,
  EventPlayMode,
  EventState,
  EventTournamentStructure,
  EventVisibility,
  MessageReactionSummary,
} from "@spellwake/application-contracts";

import { formatBotName, isGenericBotName } from "../../lib/bot-names";
import { parseRawReactions } from "../messages/use-message-reactions";

export interface TableParticipantPreview {
  id: string;
  seatIndex: number;
  podIndex?: number | null;
  controllerKind: "human" | "ai";
  aiTier: "normal" | "advanced" | null;
  teamRef: string | null;
  isEmperor?: boolean;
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
  perPlayerQuantity?: number;
  unitCoins?: number;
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
  layout?: string | null;
  typeLine?: string | null;
  collectorNumber?: string | null;
  backImageRef?: string | null;
  serialNumber?: string | null;
  oracleText?: string | null;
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
  reactions?: readonly MessageReactionSummary[];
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
  cardPoolName?: string | null;
  cardPoolId?: string | null;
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
  systemBurnCoins?: number;
  systemHouseBonusCoins?: number;
  systemHouseBonusMaxPlayers?: number;
  prizeSlotCount?: number;
  prizePoolCoins?: number;
  state: EventState;
  activeMatchId?: string | null;
  startsAt: string | null;
  lobbyExpiresAt: string | null;
  countdownEndsAt?: string | null;
  createdAt: string;
  filledSeats: number;
  allReady?: boolean;
  occupiedSeats?: readonly number[];
  ownPodSeats?: readonly number[];
  isHost: boolean;
  isMember: boolean;
  hasFriendInLobby: boolean;
  participantsPreview: TableParticipantPreview[];
}

function seatIndices(value: unknown): number[] {
  return Array.isArray(value)
    ? value.filter((i): i is number => Number.isInteger(i) && i >= 0 && i < 128)
    : [];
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
  const id = str(raw.id);
  const seatIndex = num(raw.seat_index, 0);
  const controllerKind = raw.controller_kind === "ai" ? "ai" : "human";
  const aiTier =
    raw.ai_tier === "advanced"
      ? "advanced"
      : raw.ai_tier === "normal"
        ? "normal"
        : null;
  const rawUsername = typeof raw.username === "string" ? raw.username : null;
  const username =
    controllerKind === "ai"
      ? isGenericBotName(rawUsername)
        ? formatBotName(id || `seat-${seatIndex}`, aiTier)
        : rawUsername!.trim()
      : str(raw.username);

  return {
    id,
    seatIndex,
    podIndex: typeof raw.pod_index === "number" ? raw.pod_index : null,
    controllerKind,
    aiTier,
    teamRef: nullableStr(raw.team_ref),
    isEmperor: bool(raw.is_emperor, false),
    accountId: nullableStr(raw.account_id),
    username,
    isSelf: bool(raw.is_self, false),
    deckSubmitted:
      typeof raw.deck_submitted === "boolean"
        ? raw.deck_submitted
        : typeof raw.deckSubmitted === "boolean"
          ? raw.deckSubmitted
          : raw.deck_revision_id != null,
    deckRevisionId: nullableStr(raw.deck_revision_id),
    isReady: bool(raw.is_ready, false),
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
      label: str(defObj?.name),
      setCode: nullableStr(setObj?.code)?.toUpperCase() ?? null,
      setName: nullableStr(setObj?.name),
      productLine: null,
      physicalModelKind: null,
      externalPrintingRef: nullableStr(printing.external_printing_ref),
      finish: nullableStr(printing.finish),
      layout: nullableStr(printing.layout) ?? nullableStr(defObj?.layout),
      typeLine: nullableStr(defObj?.type_line),
      collectorNumber: nullableStr(printing.collector_number),
      backImageRef: nullableStr(printing.back_image_ref),
      serialNumber: nullableStr(printing.serial_number),
      oracleText: nullableStr(defObj?.oracle_text) ?? nullableStr(defObj?.rules_text),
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
      label: str(sealed.title),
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
    label: "",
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
    deckName: str(deckObj?.name, str(raw.deck_name)),
  };
}

export function parseChatMessage(raw: Record<string, unknown>): TableChatMessage {
  const reactions = parseRawReactions(raw.reactions);
  return {
    id: str(raw.id),
    senderAccountId: nullableStr(raw.sender_account_id),
    kind: raw.kind === "system" ? "system" : "message",
    body: str(raw.body),
    createdAt: str(raw.created_at),
    ...(reactions.length > 0 ? { reactions } : {}),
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
    hostUsername: str(raw.host_username, raw.origin === "player" ? "" : "Spellwake"),
    playMode: raw.play_mode === "open" ? "open" : "collection",
    visibility: (str(raw.visibility, "open") as EventVisibility),
    title: str(raw.title),
    flightLabel: nullableStr(raw.flight_label),
    cardSource: (str(raw.card_source, "constructed") as EventCardSource),
    tournamentStructure: (str(raw.tournament_structure, "single_match") as EventTournamentStructure),
    tableProfileRevisionId: nullableStr(raw.table_profile_revision_id),
    tableProfileKey: nullableStr(raw.table_profile_key),
    formatId: nullableStr(raw.format_id),
    cardPoolName: nullableStr(raw.card_pool_name),
    cardPoolId:
      typeof raw.card_pool_revision_id === "string"
        ? raw.card_pool_revision_id
        : null,
    commanderBracket:
      raw.commander_bracket != null ? num(raw.commander_bracket) : null,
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
            title: str(item.title),
            quantity: Math.max(1, num(item.quantity, 1)),
            ...(item.perPlayerQuantity != null || item.per_player_quantity != null
              ? {
                  perPlayerQuantity: Math.max(
                    1,
                    num(item.perPlayerQuantity ?? item.per_player_quantity, 1),
                  ),
                }
              : {}),
            ...(item.unitCoins != null
              ? { unitCoins: Math.max(0, num(item.unitCoins, 0)) }
              : {}),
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
    systemBurnCoins: num(raw.system_burn_coins, 0),
    systemHouseBonusCoins: num(raw.system_house_bonus_coins, 0),
    systemHouseBonusMaxPlayers: num(raw.system_house_bonus_max_players, 64),
    prizeSlotCount: num(raw.prize_slot_count, 0),
    ...(raw.prize_pool_coins != null
      ? { prizePoolCoins: num(raw.prize_pool_coins, 0) }
      : {}),
    state: (str(raw.state, "lobby") as EventState),
    activeMatchId: nullableStr(raw.active_match_id),
    startsAt: nullableStr(raw.starts_at),
    lobbyExpiresAt: nullableStr(raw.lobby_expires_at),
    countdownEndsAt: nullableStr(raw.countdown_ends_at),
    createdAt: str(raw.created_at),
    filledSeats: num(raw.filled_seats, participantsPreview.length),
    ...(typeof raw.allReady === "boolean" ? { allReady: raw.allReady } : {}),
    occupiedSeats: seatIndices(raw.occupiedSeats),
    ownPodSeats: seatIndices(raw.ownPodSeats),
    isHost: bool(raw.is_host, false),
    isMember: bool(raw.is_member, false),
    hasFriendInLobby: bool(raw.has_friend_in_lobby, false),
    participantsPreview,
  };
}

/**
 * Keep only unstarted lobby tables (open or full) for the Tables directory.
 * Started games (running, drafting, deckbuilding), completed events, and
 * un-opened scheduled entries do not belong in the live Tables directory.
 */
export function filterDirectoryTables(
  tables: readonly TableSummary[],
): TableSummary[] {
  return tables.filter((table) => table.state === "lobby");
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

/** Translate the lobby API's validation messages into the terms used by Create table. */
export function gameModeErrorMessage(message: string): string {
  switch (message) {
    case "table profile unavailable":
      return "This game mode is unavailable.";
    case "table profile is not supported by the rules engine":
      return "The rules engine doesn’t support this game mode yet.";
    case "targetSeats outside profile seat bounds":
      return "Choose a seat count supported by this game mode.";
    case "table profile does not support two-sided multi-round tournaments":
      return "This game mode doesn’t support two-sided multi-round tournaments.";
    case "multiplayer_pods requires a solo FFA profile with at least 4 seats":
      return "Multiplayer pods require Free-for-All mode with at least 4 seats.";
    case "table profile does not support planechase":
      return "This game mode doesn’t support Planechase.";
    case "range of influence requires a supported 4+ seat profile":
      return "Range of influence requires a compatible game mode and at least 4 seats.";
    default:
      return message;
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
    case "teams":
      return "Team vs. Team";
    case "alternating_teams":
      return "Alternating Teams";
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
      return "";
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

export type PayoutModelKind =
  | "record_pod"
  | "swiss_place"
  | "pod_winner"
  | "team_winner";

export interface CoinPayoutRow {
  /** Numeric rank (1..32) for place-based payouts, or null for record/pod-winner payouts. */
  rank: number | null;
  /** Display label ("1st", "2nd", "3rd", "4th", "5th–8th", "3–0", "2–1", "1–2", "Pod winner", "Winning team"). */
  label: string;
  /** Share of the prize pool in basis points (10_000 = 100%) per qualifying player. */
  shareBps: number;
  /** Total bucket share in basis points for split record tiers (e.g. 4000 for 2–1). */
  bucketShareBps?: number;
  /** Number of players receiving this tier (e.g. 2 for 3rd–4th, 3 for 2–1, 2 for 2HG team). */
  recipientCount: number;
  /** Coin payout per qualifying player. */
  amount: number;
  /** Visual medal tier matching Host Table rank badges (gold / silver / bronze / neutral). */
  medal: "gold" | "silver" | "bronze" | "neutral";
  /** True for the top placement / record tier. */
  isFirst: boolean;
}

const SWISS_TOP_1_BPS = [10_000] as const;
const SWISS_TOP_2_BPS = [6_500, 3_500] as const;
const SWISS_TOP_4_BPS = [5_000, 2_500, 1_250, 1_250] as const;
const SWISS_TOP_8_BPS = [3_500, 2_000, 1_100, 1_100, 575, 575, 575, 575] as const;
const SWISS_TOP_16_BPS = [
  2_500, 1_500, 900, 900, 550, 550, 550, 550, 250, 250, 250, 250, 250, 250, 250, 250,
] as const;
const SWISS_TOP_32_BPS = [
  1_800, 1_200, 700, 700, 450, 450, 450, 450, 225, 225, 225, 225, 225, 225, 225, 225, 125,
  125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125,
] as const;

/**
 * Canonical place-based Swiss payout weights in basis points (out of 10,000),
 * matching `swiss.rs` (`swiss_payout_weights_bps`) and Postgres (`app.swiss_payout_weights_bps`).
 */
export function swissPayoutWeightsBps(playerCount: number): readonly number[] {
  if (playerCount <= 1) return SWISS_TOP_1_BPS;
  if (playerCount < 4) return SWISS_TOP_2_BPS;
  if (playerCount < 16) return SWISS_TOP_4_BPS;
  if (playerCount <= 32) return SWISS_TOP_8_BPS;
  if (playerCount <= 64) return SWISS_TOP_16_BPS;
  return SWISS_TOP_32_BPS;
}

function rankLabel(rank: number): string {
  const mod100 = rank % 100;
  if (mod100 >= 11 && mod100 <= 13) return `${rank}th`;
  switch (rank % 10) {
    case 1:
      return `${rank}st`;
    case 2:
      return `${rank}nd`;
    case 3:
      return `${rank}rd`;
    default:
      return `${rank}th`;
  }
}

/**
 * Determine which canonical payout model applies to a table/event.
 */
export function resolveTablePayoutModel(table: Pick<
  TableSummary,
  "origin" | "cardSource" | "tournamentStructure" | "isTwoHeadedGiant" | "tableProfileKey"
>): PayoutModelKind {
  if (table.isTwoHeadedGiant || table.tableProfileKey === "two_headed_giant") {
    return "team_winner";
  }
  if (
    table.tournamentStructure === "multiplayer_pods" ||
    table.tableProfileKey === "commander_ffa" ||
    table.tableProfileKey === "kingdoms" ||
    table.tableProfileKey === "kingdom" ||
    table.tableProfileKey === "free_for_all"
  ) {
    return "pod_winner";
  }
  if (
    table.origin !== "player" &&
    (table.cardSource === "booster_draft" || table.cardSource === "cube_draft")
  ) {
    return "record_pod";
  }
  if (
    table.origin !== "player" &&
    (table.cardSource === "sealed_deck" ||
      table.cardSource === "prerelease_sealed" ||
      table.cardSource === "cube_sealed")
  ) {
    return "record_pod";
  }
  return "swiss_place";
}

/**
 * Computes canonical coin payout rows matching `swiss.rs`, `limited.rs`, and Postgres:
 * - `record_pod` (System Limited 8p pods): `3–0` 50%+dust, `2–1` 40%/3, `1–2` 10%/3.
 * - `pod_winner` (Commander FFA / Kingdoms pods): 100% to pod winner.
 * - `team_winner` (2HG 2v2 pods): 50% each to the 2 winning teammates.
 * - `swiss_place`: scales by field size (`2–3` Top 2, `4–15` Top 4, `16–32` Top 8, `33–64` Top 16, `65+` Top 32).
 */
export function computeCoinPayoutRows(opts: {
  prizePoolCoins: number;
  targetSeats: number;
  isSystemLimited?: boolean;
  payoutModel?: PayoutModelKind;
  groupTiedRanks?: boolean;
}): CoinPayoutRow[] {
  const {
    prizePoolCoins,
    targetSeats,
    isSystemLimited = false,
    groupTiedRanks = false,
  } = opts;
  const model: PayoutModelKind =
    opts.payoutModel ?? (isSystemLimited ? "record_pod" : "swiss_place");

  if (prizePoolCoins <= 0) return [];

  if (model === "pod_winner") {
    return [
      {
        rank: null,
        label: "Pod winner",
        shareBps: 10_000,
        recipientCount: 1,
        amount: prizePoolCoins,
        medal: "gold",
        isFirst: true,
      },
    ];
  }

  if (model === "team_winner") {
    const each = Math.floor(prizePoolCoins / 2);
    return each > 0
      ? [
          {
            rank: null,
            label: "Winning team",
            shareBps: 5_000,
            recipientCount: 2,
            amount: each,
            medal: "gold",
            isFirst: true,
          },
        ]
      : [];
  }

  if (model === "record_pod") {
    const secondEach = Math.floor((prizePoolCoins * 40) / 100 / 3);
    const oneTwoEach = Math.floor((prizePoolCoins * 10) / 100 / 3);
    const firstPrize = prizePoolCoins - secondEach * 3 - oneTwoEach * 3;
    const recordRows: CoinPayoutRow[] = [
      {
        rank: null,
        label: "3–0",
        shareBps: 5_000,
        bucketShareBps: 5_000,
        recipientCount: 1,
        amount: firstPrize,
        medal: "gold",
        isFirst: true,
      },
      {
        rank: null,
        label: "2–1",
        shareBps: 1_333,
        bucketShareBps: 4_000,
        recipientCount: 3,
        amount: secondEach,
        medal: "silver",
        isFirst: false,
      },
      {
        rank: null,
        label: "1–2",
        shareBps: 333,
        bucketShareBps: 1_000,
        recipientCount: 3,
        amount: oneTwoEach,
        medal: "bronze",
        isFirst: false,
      },
    ];
    return recordRows.filter((r) => r.amount > 0);
  }

  const weights = swissPayoutWeightsBps(Math.max(1, targetSeats));
  const rawAmounts = weights.map((bps) =>
    Math.floor((prizePoolCoins * bps) / 10_000),
  );
  const distributed = rawAmounts.reduce((acc, v) => acc + v, 0);
  if (rawAmounts.length > 0) {
    rawAmounts[0] = (rawAmounts[0] ?? 0) + Math.max(0, prizePoolCoins - distributed);
  }

  const medalForRank = (rank: number): CoinPayoutRow["medal"] =>
    rank === 1 ? "gold" : rank === 2 ? "silver" : rank === 3 ? "bronze" : "neutral";

  // Keep Top 2 and Top 4 ungrouped (1st / 2nd / 3rd / 4th) so every place is explicit;
  // only collapse tied bands when Top 8+ (16+ players).
  if (!groupTiedRanks || weights.length <= 4) {
    return weights
      .map((bps, idx): CoinPayoutRow => ({
        rank: idx + 1,
        label: rankLabel(idx + 1),
        shareBps: bps,
        recipientCount: 1,
        amount: rawAmounts[idx] ?? 0,
        medal: medalForRank(idx + 1),
        isFirst: idx === 0,
      }))
      .filter((r) => r.amount > 0);
  }

  const grouped: CoinPayoutRow[] = [];
  let i = 0;
  while (i < weights.length) {
    const bps = weights[i]!;
    const amount = rawAmounts[i] ?? 0;
    let j = i + 1;
    // Never merge 1st place (which carries rounding dust) with lower ranks.
    if (i > 0) {
      while (j < weights.length && weights[j] === bps) {
        j += 1;
      }
    }
    const startRank = i + 1;
    const endRank = j;
    const count = endRank - startRank + 1;
    if (amount > 0) {
      grouped.push({
        rank: startRank,
        label:
          count === 1
            ? rankLabel(startRank)
            : `${rankLabel(startRank)}–${rankLabel(endRank)}`,
        shareBps: bps,
        recipientCount: count,
        amount,
        medal: medalForRank(startRank),
        isFirst: i === 0,
      });
    }
    i = j;
  }
  return grouped;
}

/**
 * Effective player/pod count used to project coin prize pools for a table:
 * - System Limited pods: 8-player standard pod (or seated count if 6..11).
 * - System Multiplayer pods (Commander / 2HG): 4-player standard pod.
 * - System open-field Swiss: `max(filledSeats, minSeats)` so lobbies reflect live attendance
 *   rather than theoretical max capacity (64/128).
 * - Hosted tables: `targetSeats`.
 */
export function effectivePrizePoolSeats(table: TableSummary): number {
  if (table.origin === "player") {
    return Math.max(1, table.targetSeats);
  }
  const model = resolveTablePayoutModel(table);
  if (model === "pod_winner" || model === "team_winner") {
    return 4;
  }
  if (model === "record_pod") {
    // 6-11 seated players play in a single pod of that exact size; 12+ split into ~8-player pods.
    if (table.filledSeats >= 6 && table.filledSeats <= 11) {
      return table.filledSeats;
    }
    return 8;
  }
  return Math.max(table.minSeats, table.filledSeats, 2);
}

export function totalPrizePoolCoins(table: TableSummary): number {
  if (typeof table.prizePoolCoins === "number" && table.prizePoolCoins >= 0) {
    return table.prizePoolCoins;
  }
  if (table.playMode === "open") return 0;
  const seats = effectivePrizePoolSeats(table);
  const netSystemEntry = Math.max(
    0,
    table.systemEntryCoins - (table.systemBurnCoins ?? 0),
  );
  const houseBonusPerPlayer =
    table.origin === "system_scheduled" ? (table.systemHouseBonusCoins ?? 0) : 0;
  const houseBonusCap = table.systemHouseBonusMaxPlayers ?? 64;
  const bonusEligibleSeats = Math.min(seats, Math.max(0, houseBonusCap));
  return (
    (table.prizeFeePerPlayerCoins + netSystemEntry) * seats +
    houseBonusPerPlayer * bonusEligibleSeats +
    table.hostExtraFeeCoins
  );
}

export function totalEntryCoins(table: TableSummary): number {
  if (table.playMode === "open") return 0;
  let packCoins = 0;
  if (table.packFundingMode !== "host_funded") {
    const pricedMix =
      table.packMix &&
      table.packMix.length > 1 &&
      table.packMix.every((e) => typeof e.unitCoins === "number");
    if (pricedMix && table.packMix) {
      packCoins = table.packMix.reduce(
        (sum, entry) =>
          sum +
          (entry.unitCoins ?? 0) *
            Math.max(1, entry.perPlayerQuantity ?? entry.quantity),
        0,
      );
    } else {
      packCoins =
        table.entryProductUnitCoins * Math.max(0, table.requiredProductQty);
    }
  }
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
  return null;
}
