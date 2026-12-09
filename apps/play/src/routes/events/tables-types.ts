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
  setName?: string | null;
  packMixLabel?: string | null;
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
    setName: nullableStr(raw.set_name),
    packMixLabel: nullableStr(raw.pack_mix_label),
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

export function limitedOwnershipLabel(
  ownership: EventLimitedOwnership | undefined,
): string | null {
  switch (ownership) {
    case "keeper":
      return "Keeper";
    case "host_keeps_all":
      return "Host keeps all";
    case "system_phantom":
      return "Phantom";
    default:
      return null;
  }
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
