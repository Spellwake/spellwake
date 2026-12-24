import { z } from "zod";
import { eventCardSourceSchema } from "@spellwake/application-contracts";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import {
  normalizeCardBorderColor,
  resolveEventCardBackUrl,
  resolveEventCardFinish,
} from "./event-card-inspection";
import type {
  EventCard,
  HubStandingRow,
  LimitedColor,
  CardRarity,
} from "./event-types";
import { parseParticipant } from "./tables-types";

export interface HubPairingPlayer {
  participantId: string;
  accountId: string | null;
  name: string;
  isSelf: boolean;
  isBot: boolean;
  aiTier: "normal" | "advanced" | null;
}

export interface HubPairingRow {
  id: string;
  round: number;
  tableNumber: number;
  players: readonly HubPairingPlayer[];
  state: "pending" | "checkin" | "active" | "completed" | "canceled";
  status: string;
  matchId: string | null;
  gameId: string | null;
  isBye: boolean;
  isDraw: boolean;
  aGameWins: number;
  bGameWins: number;
  winnerIndex?: number;
  isSelf: boolean;
  isPod: boolean;
}

export interface HubRoundProgress {
  completedCount: number;
  totalCount: number;
  myCurrentPairing: HubPairingRow | null;
}

function asString(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0 ? value : null;
}

function asNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function normalizePairingState(
  raw: unknown,
): "pending" | "checkin" | "active" | "completed" | "canceled" {
  switch (raw) {
    case "pending":
    case "checkin":
    case "active":
    case "completed":
    case "canceled":
      return raw;
    default:
      return "pending";
  }
}

function formatPairingStatus(args: {
  state: HubPairingRow["state"];
  isBye: boolean;
  isDraw: boolean;
  isPod: boolean;
  aGameWins: number;
  bGameWins: number;
  winnerName: string | null;
}): string {
  if (args.isBye) return "Bye · 2–0";
  if (args.state === "canceled") return "Canceled";
  if (args.state === "completed") {
    if (args.isDraw) {
      return args.isPod
        ? "Pod Draw"
        : `Draw · ${args.aGameWins}–${args.bGameWins}`;
    }
    if (args.isPod) {
      return args.winnerName ? `${args.winnerName} won` : "Complete";
    }
    return `${args.aGameWins}–${args.bGameWins}`;
  }
  if (args.state === "active") return "Playing";
  if (args.state === "checkin") return "Checking in";
  return "Setting up";
}

function buildParticipantLookup(
  rawParticipants: readonly Record<string, unknown>[],
  selfAccountId: string | null,
): Map<string, HubPairingPlayer> {
  const map = new Map<string, HubPairingPlayer>();
  for (const raw of rawParticipants) {
    const parsed = parseParticipant(raw);
    const isSelf = Boolean(
      parsed.isSelf || (selfAccountId && parsed.accountId === selfAccountId),
    );
    map.set(parsed.id, {
      participantId: parsed.id,
      accountId: parsed.accountId,
      name: parsed.username,
      isSelf,
      isBot: parsed.controllerKind === "ai",
      aiTier: parsed.aiTier ?? null,
    });
  }
  return map;
}

export function parseHubStandings(
  rawParticipants: readonly Record<string, unknown>[],
  selfAccountId: string | null,
  localDropped: boolean,
): readonly HubStandingRow[] {
  const rows = rawParticipants.map((raw): HubStandingRow => {
    const parsed = parseParticipant(raw);
    const isSelf = Boolean(
      parsed.isSelf || (selfAccountId && parsed.accountId === selfAccountId),
    );
    return {
      participantId: parsed.id,
      accountId: parsed.accountId,
      rank: asNumber(raw.rank) ?? asNumber(raw.final_rank),
      playerName: parsed.username,
      isSelf,
      isBot: parsed.controllerKind === "ai",
      ...(parsed.aiTier ? { aiTier: parsed.aiTier } : {}),
      wins: asNumber(raw.wins),
      losses: asNumber(raw.losses),
      draws: asNumber(raw.draws),
      matchPoints: asNumber(raw.match_points),
      omwPct: asNumber(raw.omw_pct),
      noShows: asNumber(raw.consecutive_no_shows) ?? asNumber(raw.no_shows),
      dropped: raw.dropped === true || (isSelf && localDropped),
    };
  });
  return [...rows].sort((a, b) => {
    if (a.rank !== null && b.rank !== null) return a.rank - b.rank;
    if (a.rank !== null) return -1;
    if (b.rank !== null) return 1;
    return (b.matchPoints ?? 0) - (a.matchPoints ?? 0);
  });
}

export function parseHubPairings(args: {
  rawParticipants: readonly Record<string, unknown>[];
  rawPairings: readonly Record<string, unknown>[];
  rawPodSeats: readonly Record<string, unknown>[];
  isCommanderPods: boolean;
  selfAccountId: string | null;
}): readonly HubPairingRow[] {
  const byId = buildParticipantLookup(args.rawParticipants, args.selfAccountId);

  if (args.isCommanderPods) {
    const grouped = new Map<string, Record<string, unknown>[]>();
    for (const row of args.rawPodSeats) {
      const round = asNumber(row.round_number) ?? 1;
      const pod = asNumber(row.pod_number) ?? 1;
      const key = `${round}:${pod}`;
      const list = grouped.get(key);
      if (list) list.push(row);
      else grouped.set(key, [row]);
    }
    const result: HubPairingRow[] = [];
    for (const [key, seats] of grouped.entries()) {
      const sorted = [...seats].sort(
        (a, b) =>
          (asNumber(a.seat_position) ?? 0) - (asNumber(b.seat_position) ?? 0),
      );
      const first = sorted[0];
      if (!first) continue;
      const round = asNumber(first.round_number) ?? 1;
      const podNumber = asNumber(first.pod_number) ?? 1;
      const state = normalizePairingState(first.state);
      const matchId = asString(first.match_id);
      const gameId = asString(first.game_id);
      const isDraw = first.is_draw === true;
      const winnerPid = asString(first.winner_participant_id);
      const players: HubPairingPlayer[] = sorted.map((seat) => {
        const pid = asString(seat.participant_id) ?? "";
        return (
          byId.get(pid) ?? {
            participantId: pid,
            accountId: null,
            name: "Player",
            isSelf: false,
            isBot: false,
            aiTier: null,
          }
        );
      });
      const winnerIdx = winnerPid
        ? players.findIndex((p) => p.participantId === winnerPid)
        : -1;
      const winnerName =
        winnerIdx >= 0 ? (players[winnerIdx]?.name ?? null) : null;
      result.push({
        id: `pod-${key}`,
        round,
        tableNumber: podNumber,
        players,
        state,
        status: formatPairingStatus({
          state,
          isBye: false,
          isDraw,
          isPod: true,
          aGameWins: 0,
          bGameWins: 0,
          winnerName,
        }),
        matchId,
        gameId,
        isBye: false,
        isDraw,
        aGameWins: 0,
        bGameWins: 0,
        ...(winnerIdx >= 0 ? { winnerIndex: winnerIdx } : {}),
        isSelf: players.some((p) => p.isSelf),
        isPod: true,
      });
    }
    return result.sort(
      (a, b) => a.round - b.round || a.tableNumber - b.tableNumber,
    );
  }

  return args.rawPairings
    .map((raw): HubPairingRow => {
      const id = asString(raw.id) ?? `${raw.round_number}-${raw.table_number}`;
      const round = asNumber(raw.round_number) ?? 1;
      const tableNumber = asNumber(raw.table_number) ?? 1;
      const pidA = asString(raw.participant_a_id);
      const pidB = asString(raw.participant_b_id);
      const isBye = raw.is_bye === true || pidB === null;
      const isDraw = raw.is_draw === true;
      const state = normalizePairingState(raw.state);
      const matchId = asString(raw.match_id);
      const gameId = asString(raw.game_id);
      const aGameWins = asNumber(raw.a_game_wins) ?? 0;
      const bGameWins = asNumber(raw.b_game_wins) ?? 0;
      const winnerPid = asString(raw.winner_participant_id);

      const players: HubPairingPlayer[] = [];
      if (pidA) {
        players.push(
          byId.get(pidA) ?? {
            participantId: pidA,
            accountId: null,
            name: "Player",
            isSelf: false,
            isBot: false,
            aiTier: null,
          },
        );
      }
      if (pidB) {
        players.push(
          byId.get(pidB) ?? {
            participantId: pidB,
            accountId: null,
            name: "Opponent",
            isSelf: false,
            isBot: false,
            aiTier: null,
          },
        );
      }

      let winnerIndex: number | undefined;
      if (state === "completed" && !isDraw && winnerPid) {
        const idx = players.findIndex((p) => p.participantId === winnerPid);
        if (idx >= 0) winnerIndex = idx;
      }

      return {
        id,
        round,
        tableNumber,
        players,
        state,
        status: formatPairingStatus({
          state,
          isBye,
          isDraw,
          isPod: false,
          aGameWins,
          bGameWins,
          winnerName:
            winnerIndex !== undefined
              ? (players[winnerIndex]?.name ?? null)
              : null,
        }),
        matchId,
        gameId,
        isBye,
        isDraw,
        aGameWins,
        bGameWins,
        ...(winnerIndex !== undefined ? { winnerIndex } : {}),
        isSelf: players.some((p) => p.isSelf),
        isPod: false,
      };
    })
    .sort((a, b) => a.round - b.round || a.tableNumber - b.tableNumber);
}

export function resolveHubRoundProgress(
  pairings: readonly HubPairingRow[],
  currentRound: number | null,
): HubRoundProgress {
  if (currentRound === null) {
    return { completedCount: 0, totalCount: 0, myCurrentPairing: null };
  }
  const current = pairings.filter((p) => p.round === currentRound);
  const completedCount = current.filter(
    (p) => p.state === "completed" || p.state === "canceled",
  ).length;
  const myCurrentPairing = current.find((p) => p.isSelf) ?? null;
  return {
    completedCount,
    totalCount: current.length,
    myCurrentPairing,
  };
}

function parseManaSymbols(manaCost: string): readonly string[] {
  const symbols: string[] = [];
  const matches = manaCost.matchAll(/\{([^}]+)\}/g);
  for (const m of matches) {
    if (m[1]) symbols.push(m[1]);
  }
  return symbols;
}

function resolveColor(colors: unknown, typeLine: string): LimitedColor {
  if (typeLine.toLowerCase().includes("land")) return "L";
  if (!Array.isArray(colors) || colors.length === 0) return "C";
  if (colors.length > 1) return "M";
  const single = colors[0];
  if (
    single === "W" ||
    single === "U" ||
    single === "B" ||
    single === "R" ||
    single === "G"
  ) {
    return single;
  }
  return "C";
}

function normalizeRarity(value: unknown): CardRarity {
  if (
    value === "common" ||
    value === "uncommon" ||
    value === "rare" ||
    value === "mythic"
  ) {
    return value;
  }
  return "common";
}

function asStringArray(value: unknown): readonly string[] | null {
  if (!Array.isArray(value)) return null;
  const items = value.filter(
    (entry): entry is string => typeof entry === "string" && entry.trim().length > 0,
  );
  return items.length > 0 ? items : null;
}

export function parseHubDeckCards(
  rawDeck: readonly Record<string, unknown>[],
): { main: readonly EventCard[]; sideboard: readonly EventCard[] } {
  const main: EventCard[] = [];
  const sideboard: EventCard[] = [];
  for (const row of rawDeck) {
    const section = row.section === "sideboard" ? "sideboard" : "main";
    const qty = Math.max(1, Math.min(99, asNumber(row.quantity) ?? 1));
    const def = (row.definition ?? null) as Record<string, unknown> | null;
    const printing = (row.printing ?? null) as Record<string, unknown> | null;
    const setObj =
      printing?.set && typeof printing.set === "object"
        ? (printing.set as Record<string, unknown>)
        : null;
    const name = asString(def?.name);
    if (!name) continue;
    const manaCost = typeof def?.mana_cost === "string" ? def.mana_cost : "";
    const manaValue = asNumber(def?.mana_value) ?? 0;
    const typeLine = typeof def?.type_line === "string" ? def.type_line : "";
    const oracleText =
      asString(def?.oracle_text) ?? asString(def?.rules_text) ?? "";
    const externalPrintingRef =
      asString(printing?.external_printing_ref) ??
      asString(printing?.externalPrintingRef);
    const faceUrl =
      asString(printing?.image_ref) ??
      asString(printing?.face_url) ??
      asString(printing?.faceUrl) ??
      (externalPrintingRef ? scryfallImage(externalPrintingRef, "normal") : null);
    const layout =
      asString(printing?.layout) ?? asString(def?.layout) ?? null;
    const rawBackUrl =
      asString(printing?.back_image_ref) ??
      asString(printing?.backImageRef) ??
      asString(printing?.back_url) ??
      asString(printing?.backUrl);
    const backUrl = resolveEventCardBackUrl({
      backUrl: rawBackUrl,
      externalPrintingRef,
      layout,
      faceUrl,
    });
    const promoTypes =
      asStringArray(printing?.promo_types) ?? asStringArray(printing?.promoTypes);
    const frameEffects =
      asStringArray(printing?.frame_effects) ??
      asStringArray(printing?.frameEffects);
    const borderColor = normalizeCardBorderColor(
      asString(printing?.border_color) ?? asString(printing?.borderColor),
    );
    const fullArt = Boolean(printing?.full_art ?? printing?.fullArt);
    const squareCorners = Boolean(
      printing?.square_corners ?? printing?.squareCorners,
    );
    const finish = resolveEventCardFinish({
      finish: asString(printing?.finish),
      promoTypes,
      frameEffects,
      borderColor,
      fullArt,
    });
    const setCode =
      (
        asString(setObj?.code) ??
        asString(printing?.set_code) ??
        asString(printing?.setCode)
      )?.toUpperCase() ?? null;
    const collectorNumber =
      asString(printing?.collector_number) ??
      asString(printing?.collectorNumber);
    const serialNumber =
      asString(printing?.serial_number) ?? asString(printing?.serialNumber);
    const flavorName =
      asString(printing?.flavor_name) ?? asString(printing?.flavorName);
    const idBase = asString(row.id) ?? name;
    const target = section === "sideboard" ? sideboard : main;
    for (let i = 0; i < qty; i += 1) {
      target.push({
        id: `${idBase}:${i}`,
        name,
        cost: parseManaSymbols(manaCost),
        manaValue,
        color: resolveColor(def?.colors, typeLine),
        typeLine,
        oracleText,
        rarity: normalizeRarity(printing?.rarity),
        ...(flavorName ? { flavorName } : {}),
        ...(finish ? { finish } : {}),
        ...(setCode ? { setCode } : {}),
        ...(collectorNumber ? { collectorNumber } : {}),
        ...(layout ? { layout } : {}),
        ...(promoTypes ? { promoTypes } : {}),
        ...(frameEffects ? { frameEffects } : {}),
        ...(borderColor ? { borderColor } : {}),
        ...(fullArt ? { fullArt: true } : {}),
        ...(squareCorners ? { squareCorners: true } : {}),
        ...(serialNumber ? { serialNumber } : {}),
        faceUrl,
        ...(backUrl ? { backUrl } : {}),
        artUrl: faceUrl ? toArtCropUrl(faceUrl) : null,
      });
    }
  }
  return { main, sideboard };
}

const limitedDeckSchema = z.object({
  name: z.string(),
  round: z.number().int().positive(),
  revisionId: z.string().uuid(),
  editMinimum: z.number().int().positive().nullable(),
});

/** The server checks the seat, pool and completed pairing. Fail closed if
 * the event advanced between reading those facts and reading its summary. */
export function limitedRegistration(event: Record<string, unknown> | null) {
  const data = limitedDeckSchema.safeParse(event?.limitedDeck).data;
  const source = eventCardSourceSchema.safeParse(event?.card_source).data;
  if (!data || !event || !source || source === "constructed") return null;
  const editable =
    event.state === "running" &&
    event.current_round === data.round &&
    typeof event.total_rounds === "number" &&
    data.round < event.total_rounds;
  return { ...data, editMinimum: editable ? data.editMinimum : null };
}

const landSymbols = new Map<string, "W" | "U" | "B" | "R" | "G">([
  ["Plains", "W"],
  ["Island", "U"],
  ["Swamp", "B"],
  ["Mountain", "R"],
  ["Forest", "G"],
]);

export function registeredSection(cards: readonly EventCard[]) {
  const basics = { W: 0, U: 0, B: 0, R: 0, G: 0 };
  const pool: EventCard[] = [];
  for (const card of cards) {
    const symbol = landSymbols.get(card.name);
    if (symbol) basics[symbol]++;
    else pool.push(card);
  }
  return { basics, pool };
}
