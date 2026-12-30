import { describe, expect, test } from "bun:test";
import {
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  filterDirectoryTables,
  parsePrizeSlot,
  parseTableSummary,
  resolveTablePayoutModel,
  swissPayoutWeightsBps,
  totalPrizePoolCoins,
  type TableSummary,
} from "./tables-types";

function makeTable(overrides: Partial<TableSummary> = {}): TableSummary {
  return {
    id: "evt-1",
    origin: "system_scheduled",
    hostAccountId: null,
    hostIsSpectator: false,
    hostUsername: "Spellwake",
    playMode: "collection",
    visibility: "open",
    title: "Weekly Modern",
    flightLabel: "Americas Prime",
    cardSource: "constructed",
    tournamentStructure: "swiss",
    tableProfileRevisionId: "prof-1",
    tableProfileKey: "duel_1v1",
    formatId: "fmt-modern",
    commanderBracket: null,
    targetSeats: 64,
    minSeats: 4,
    totalRounds: 3,
    currentRound: 0,
    allowAiBots: false,
    allowCustomCards: false,
    shareHostDecks: false,
    planechaseEnabled: false,
    rangeOfInfluence: null,
    isTwoHeadedGiant: false,
    isRanked: true,
    entryProductUnitCoins: 0,
    requiredProductQty: 0,
    prizeFeePerPlayerCoins: 0,
    hostExtraFeeCoins: 0,
    systemEntryCoins: 500,
    systemBurnCoins: 0,
    systemHouseBonusCoins: 150,
    systemHouseBonusMaxPlayers: 64,
    prizeSlotCount: 0,
    state: "lobby",
    startsAt: null,
    lobbyExpiresAt: null,
    createdAt: "2026-12-09T00:00:00Z",
    filledSeats: 8,
    isHost: false,
    isMember: false,
    hasFriendInLobby: false,
    participantsPreview: [],
    ...overrides,
  };
}

describe("swissPayoutWeightsBps", () => {
  test("matches canonical power-of-2 cutoffs and sums to 10,000 bps", () => {
    const cases: Array<[number, number]> = [
      [1, 1],
      [2, 2],
      [3, 2],
      [4, 4],
      [9, 4],
      [14, 4],
      [15, 4],
      [16, 8],
      [30, 8],
      [32, 8],
      [33, 16],
      [39, 16],
      [64, 16],
      [65, 32],
      [128, 32],
    ];
    for (const [players, expectedPaid] of cases) {
      const weights = swissPayoutWeightsBps(players);
      expect(weights.length).toBe(expectedPaid);
      expect(weights.reduce((a, b) => a + b, 0)).toBe(10_000);
      for (let i = 1; i < weights.length; i += 1) {
        expect(weights[i - 1]!).toBeGreaterThanOrEqual(weights[i]!);
      }
    }
  });
});

describe("computeCoinPayoutRows", () => {
  test("conserves exact coins across all Swiss field sizes", () => {
    for (const seats of [2, 3, 4, 8, 9, 14, 16, 30, 33, 39, 64, 65, 128]) {
      const pool = seats * 500 + Math.min(seats, 64) * 150;
      const rows = computeCoinPayoutRows({
        prizePoolCoins: pool,
        targetSeats: seats,
        payoutModel: "swiss_place",
      });
      const total = rows.reduce((sum, r) => sum + r.amount * r.recipientCount, 0);
      expect(total).toBe(pool);

      const grouped = computeCoinPayoutRows({
        prizePoolCoins: pool,
        targetSeats: seats,
        payoutModel: "swiss_place",
        groupTiedRanks: true,
      });
      const groupedTotal = grouped.reduce(
        (sum, r) => sum + r.amount * r.recipientCount,
        0,
      );
      expect(groupedTotal).toBe(pool);
    }
  });

  test("keeps Top 4 explicit and groups tied Swiss bands at Top 8+", () => {
    const top4 = computeCoinPayoutRows({
      prizePoolCoins: 5_200,
      targetSeats: 8,
      payoutModel: "swiss_place",
      groupTiedRanks: true,
    });
    expect(top4.map((r) => [r.label, r.amount, r.medal])).toEqual([
      ["1st", 2_600, "gold"],
      ["2nd", 1_300, "silver"],
      ["3rd", 650, "bronze"],
      ["4th", 650, "neutral"],
    ]);

    const top8 = computeCoinPayoutRows({
      prizePoolCoins: 19_500,
      targetSeats: 30,
      payoutModel: "swiss_place",
      groupTiedRanks: true,
    });
    expect(top8.map((r) => r.label)).toEqual(["1st", "2nd", "3rd–4th", "5th–8th"]);

    const top16 = computeCoinPayoutRows({
      prizePoolCoins: 25_350,
      targetSeats: 39,
      payoutModel: "swiss_place",
      groupTiedRanks: true,
    });
    expect(top16.map((r) => r.label)).toEqual([
      "1st",
      "2nd",
      "3rd–4th",
      "5th–8th",
      "9th–16th",
    ]);
  });

  test("computes 8p Limited record pod payouts (3-0 / 2-1 / 1-2)", () => {
    const draft = computeCoinPayoutRows({
      prizePoolCoins: 6_400,
      targetSeats: 8,
      payoutModel: "record_pod",
    });
    expect(draft.map((r) => [r.label, r.amount, r.recipientCount])).toEqual([
      ["3–0", 3_202, 1],
      ["2–1", 853, 3],
      ["1–2", 213, 3],
    ]);
  });

  test("computes Commander pod winner and 2HG winning team payouts", () => {
    const ffa = computeCoinPayoutRows({
      prizePoolCoins: 2_600,
      targetSeats: 4,
      payoutModel: "pod_winner",
    });
    expect(ffa).toHaveLength(1);
    expect(ffa[0]?.label).toBe("Pod winner");
    expect(ffa[0]?.amount).toBe(2_600);

    const thg = computeCoinPayoutRows({
      prizePoolCoins: 2_600,
      targetSeats: 4,
      payoutModel: "team_winner",
    });
    expect(thg).toHaveLength(1);
    expect(thg[0]?.label).toBe("Winning team");
    expect(thg[0]?.amount).toBe(1_300);
    expect(thg[0]?.recipientCount).toBe(2);
  });
});

describe("totalPrizePoolCoins & parseTableSummary", () => {
  test("includes system house bonus and scales open Swiss by live seats, not max cap", () => {
    const swiss8 = makeTable({ filledSeats: 8, targetSeats: 64, minSeats: 4 });
    expect(effectivePrizePoolSeats(swiss8)).toBe(8);
    expect(totalPrizePoolCoins(swiss8)).toBe(8 * (500 + 150));

    // When fewer than minSeats are seated, projects at minSeats.
    const swiss2 = makeTable({ filledSeats: 2, targetSeats: 64, minSeats: 4 });
    expect(effectivePrizePoolSeats(swiss2)).toBe(4);
    expect(totalPrizePoolCoins(swiss2)).toBe(4 * (500 + 150));

    // House bonus caps at systemHouseBonusMaxPlayers (64).
    const swiss80 = makeTable({ filledSeats: 80, targetSeats: 128, minSeats: 4 });
    expect(totalPrizePoolCoins(swiss80)).toBe(80 * 500 + 64 * 150);
  });

  test("keeps the shared format name separate from the deck eligibility format", () => {
    const table = parseTableSummary({
      id: "evt-format",
      play_mode: "open",
      card_source: "constructed",
      format_id: "commander",
      card_pool_revision_id: "revision-1",
      card_pool_name: "Lorwyn meets Theros",
    });
    expect(table.cardPoolName).toBe("Lorwyn meets Theros");
    expect(table.cardPoolId).toBe("revision-1");
    expect(table.formatId).toBe("commander");
  });

  test("resolves pod models and parses house bonus fields from raw API rows", () => {
    const parsed = parseTableSummary({
      id: "evt-cmdr",
      origin: "system_scheduled",
      play_mode: "collection",
      card_source: "constructed",
      tournament_structure: "multiplayer_pods",
      table_profile_key: "commander_ffa",
      target_seats: 64,
      min_seats: 4,
      system_entry_coins: "500",
      system_burn_coins: "0",
      system_house_bonus_coins: "150",
      system_house_bonus_max_players: 64,
      prize_slot_count: 2,
    });
    expect(resolveTablePayoutModel(parsed)).toBe("pod_winner");
    expect(parsed.systemHouseBonusCoins).toBe(150);
    expect(parsed.prizeSlotCount).toBe(2);
    expect(totalPrizePoolCoins(parsed)).toBe(4 * 650);
  });

  test("parsePrizeSlot preserves full card printing metadata including DFC layout and collector number", () => {
    const slot = parsePrizeSlot({
      id: "slot-1",
      target_rank: 1,
      source_kind: "host_asset",
      quantity: 1,
      asset_definition: {
        printing: {
          external_printing_ref: "24c0d87b-0049-4beb-b9cb-6f813b7aa7dc",
          finish: "etched",
          layout: "transform",
          collector_number: "381",
          back_image_ref: "https://cards.scryfall.io/normal/back/2/4/24c0d87b.jpg",
          serial_number: "042 / 500",
          promo_types: ["boosterfun"],
          frame_effects: ["showcase"],
          border_color: "borderless",
          full_art: true,
          square_corners: true,
          set: { code: "neo", name: "Kamigawa: Neon Dynasty" },
          definition: {
            name: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
            type_line: "Enchantment — Saga",
            oracle_text: "I — Create a 2/2 red Goblin Shaman creature token.",
          },
        },
      },
    });

    expect(slot).toMatchObject({
      assetKind: "card",
      label: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
      setCode: "NEO",
      finish: "etched",
      layout: "transform",
      typeLine: "Enchantment — Saga",
      collectorNumber: "381",
      backImageRef: "https://cards.scryfall.io/normal/back/2/4/24c0d87b.jpg",
      serialNumber: "042 / 500",
      oracleText: "I — Create a 2/2 red Goblin Shaman creature token.",
      promoTypes: ["boosterfun"],
      frameEffects: ["showcase"],
      borderColor: "borderless",
      fullArt: true,
      squareCorners: true,
    });
  });
});

describe("filterDirectoryTables", () => {
  test("keeps open and full unstarted lobbies and excludes active or completed tables", () => {
    const openLobby = makeTable({ id: "open", state: "lobby", filledSeats: 1, targetSeats: 4 });
    const fullLobby = makeTable({ id: "full", state: "lobby", filledSeats: 4, targetSeats: 4 });
    const running = makeTable({ id: "running", state: "running", filledSeats: 2, targetSeats: 2 });
    const drafting = makeTable({ id: "drafting", state: "drafting", filledSeats: 8, targetSeats: 8 });
    const deckbuilding = makeTable({ id: "deckbuilding", state: "deckbuilding", filledSeats: 8, targetSeats: 8 });
    const scheduled = makeTable({ id: "scheduled", state: "scheduled", filledSeats: 0, targetSeats: 16 });
    const completed = makeTable({ id: "completed", state: "completed", filledSeats: 2, targetSeats: 2 });

    const visible = filterDirectoryTables([
      openLobby,
      running,
      fullLobby,
      drafting,
      deckbuilding,
      scheduled,
      completed,
    ]);

    expect(visible.map((t) => t.id)).toEqual(["open", "full"]);
  });
});
