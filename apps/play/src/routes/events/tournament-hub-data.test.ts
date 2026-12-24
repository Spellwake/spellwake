import { describe, expect, test } from "bun:test";
import {
  limitedRegistration,
  parseHubDeckCards,
  parseHubPairings,
  parseHubStandings,
  registeredSection,
  resolveHubRoundProgress,
} from "./tournament-hub-data";

describe("tournament-hub-data", () => {
  const participants = [
    {
      id: "p1",
      seat_index: 0,
      account_id: "acc-1",
      username: "Alice",
      controller_kind: "human",
      is_self: true,
      match_points: 6,
      wins: 2,
      losses: 0,
      draws: 0,
      omw_pct: 66.7,
      rank: 1,
      dropped: false,
    },
    {
      id: "p2",
      seat_index: 1,
      account_id: "acc-2",
      username: "Bob",
      controller_kind: "human",
      is_self: false,
      match_points: 3,
      wins: 1,
      losses: 1,
      draws: 0,
      omw_pct: 50.0,
      rank: 2,
      dropped: false,
    },
    {
      id: "p3",
      seat_index: 2,
      account_id: null,
      username: "AI Bot 1",
      controller_kind: "ai",
      ai_tier: "advanced",
      is_self: false,
      match_points: 0,
      wins: 0,
      losses: 2,
      draws: 0,
      omw_pct: 33.3,
      rank: 3,
      dropped: false,
    },
  ];

  test("parses and sorts standings by rank", () => {
    const standings = parseHubStandings(
      [participants[2]!, participants[0]!, participants[1]!],
      "acc-1",
      false,
    );
    expect(
      standings.map((r) => [r.rank, r.playerName, r.wins, r.losses, r.omwPct]),
    ).toEqual([
      [1, "Alice", 2, 0, 66.7],
      [2, "Bob", 1, 1, 50],
      [3, "AI Bot 1", 0, 2, 33.3],
    ]);
    expect(standings[0]?.isSelf).toBe(true);
    expect(standings[0]?.accountId).toBe("acc-1");
    expect(standings[2]?.isBot).toBe(true);
  });

  test("only offers editing for the authorized Limited round", () => {
    const limitedDeck = {
      name: "Draft deck",
      round: 2,
      revisionId: "21ceaf5b-5af6-4665-8e15-89aa4355b171",
      editMinimum: 40,
    };
    const event = {
      state: "running",
      current_round: 2,
      total_rounds: 3,
      card_source: "sealed_deck",
      limitedDeck,
    };
    expect(limitedRegistration(event)).toEqual(limitedDeck);
    for (const override of [
      { state: "completed" },
      { current_round: 3 },
      { total_rounds: 2 },
      { limitedDeck: { ...limitedDeck, editMinimum: null } },
    ]) {
      expect(
        limitedRegistration({ ...event, ...override })?.editMinimum,
      ).toBeNull();
    }
    for (const override of [
      { card_source: "constructed" },
      { card_source: undefined },
      { limitedDeck: { ...limitedDeck, revisionId: "" } },
    ]) {
      expect(limitedRegistration({ ...event, ...override })).toBeNull();
    }
  });

  test("preserves copy IDs and separates unlimited basics from the pool in each section", () => {
    const cards = parseHubDeckCards([
      { id: "a", quantity: 2, definition: { name: "Spell" } },
      { id: "b", quantity: 13, definition: { name: "Island" } },
      { id: "c", section: "sideboard", definition: { name: "Spell" } },
      { id: "d", section: "sideboard", definition: { name: "Forest" } },
      {
        id: "e",
        section: "sideboard",
        definition: { name: "Snow-Covered Island" },
      },
    ]);
    const main = registeredSection(cards.main);
    const side = registeredSection(cards.sideboard);
    expect(main.pool.map((c) => c.id)).toEqual(["a:0", "a:1"]);
    expect(side.pool.map((c) => c.id)).toEqual(["c:0", "e:0"]);
    expect(main.basics.U).toBe(13);
    expect(side.basics.G).toBe(1);
    expect(side.basics.U).toBe(0);
  });

  test("parses 1v1 pairings including active matches, completed scores, and byes", () => {
    const pairings = parseHubPairings({
      rawParticipants: participants,
      rawPairings: [
        {
          id: "pair-1",
          round_number: 1,
          table_number: 1,
          participant_a_id: "p1",
          participant_b_id: "p2",
          is_bye: false,
          match_id: "match-1",
          game_id: "game-1",
          state: "completed",
          winner_participant_id: "p1",
          a_game_wins: 2,
          b_game_wins: 1,
          is_draw: false,
        },
        {
          id: "pair-2",
          round_number: 1,
          table_number: 2,
          participant_a_id: "p3",
          participant_b_id: null,
          is_bye: true,
          match_id: null,
          state: "completed",
          winner_participant_id: "p3",
          a_game_wins: 2,
          b_game_wins: 0,
          is_draw: false,
        },
        {
          id: "pair-3",
          round_number: 2,
          table_number: 1,
          participant_a_id: "p1",
          participant_b_id: "p3",
          is_bye: false,
          match_id: "match-2",
          game_id: "game-2",
          state: "active",
          winner_participant_id: null,
          a_game_wins: 0,
          b_game_wins: 0,
          is_draw: false,
        },
      ],
      rawPodSeats: [],
      isCommanderPods: false,
      selfAccountId: "acc-1",
    });

    expect(pairings).toHaveLength(3);
    expect(pairings[0]).toMatchObject({
      round: 1,
      status: "2–1",
      winnerIndex: 0,
      isSelf: true,
      matchId: "match-1",
      gameId: "game-1",
    });
    expect(pairings[1]).toMatchObject({
      round: 1,
      isBye: true,
      status: "Bye · 2–0",
      winnerIndex: 0,
      isSelf: false,
    });
    expect(pairings[2]).toMatchObject({
      round: 2,
      state: "active",
      status: "Playing",
      isSelf: true,
      matchId: "match-2",
      gameId: "game-2",
    });

    const r1 = resolveHubRoundProgress(pairings, 1);
    expect(r1.completedCount).toBe(2);
    expect(r1.totalCount).toBe(2);
    expect(r1.myCurrentPairing?.id).toBe("pair-1");

    const r2 = resolveHubRoundProgress(pairings, 2);
    expect(r2.completedCount).toBe(0);
    expect(r2.totalCount).toBe(1);
    expect(r2.myCurrentPairing?.id).toBe("pair-3");
  });

  test("groups Commander pod seats into pod rows with winner and match links", () => {
    const pods = parseHubPairings({
      rawParticipants: participants,
      rawPairings: [],
      rawPodSeats: [
        {
          id: "s1",
          round_number: 1,
          pod_number: 1,
          seat_position: 0,
          participant_id: "p1",
          match_id: "m-pod-1",
          game_id: "g-pod-1",
          state: "completed",
          winner_participant_id: "p1",
          is_draw: false,
        },
        {
          id: "s2",
          round_number: 1,
          pod_number: 1,
          seat_position: 1,
          participant_id: "p2",
          match_id: "m-pod-1",
          game_id: "g-pod-1",
          state: "completed",
          winner_participant_id: "p1",
          is_draw: false,
        },
        {
          id: "s3",
          round_number: 1,
          pod_number: 1,
          seat_position: 2,
          participant_id: "p3",
          match_id: "m-pod-1",
          game_id: "g-pod-1",
          state: "completed",
          winner_participant_id: "p1",
          is_draw: false,
        },
      ],
      isCommanderPods: true,
      selfAccountId: "acc-1",
    });

    expect(pods).toHaveLength(1);
    expect(pods[0]).toMatchObject({
      isPod: true,
      tableNumber: 1,
      status: "Alice won",
      winnerIndex: 0,
      isSelf: true,
      matchId: "m-pod-1",
      gameId: "g-pod-1",
    });
    expect(pods[0]?.players.map((p) => p.name)).toEqual([
      "Alice",
      "Bob",
      "AI Bot 1",
    ]);
  });

  test("parses submitted deck commander, mainboard, and sideboard entries", () => {
    const deck = parseHubDeckCards([
      {
        id: "e0",
        section: "commander",
        quantity: 1,
        definition: {
          name: "Atraxa, Praetors' Voice",
          mana_cost: "{G}{W}{U}{B}",
          mana_value: 4,
          colors: ["G", "W", "U", "B"],
          type_line: "Legendary Creature — Phyrexian Angel Horror",
        },
        printing: {
          external_printing_ref: "d0d33d52-3d28-4635-b985-51e126289259",
          rarity: "mythic",
        },
      },
      {
        id: "e1",
        section: "main",
        quantity: 2,
        definition: {
          name: "Lightning Bolt",
          mana_cost: "{R}",
          mana_value: 1,
          colors: ["R"],
          type_line: "Instant",
        },
        printing: {
          image_ref: "https://example.test/bolt.png",
          rarity: "common",
        },
      },
      {
        id: "e2",
        section: "sideboard",
        quantity: 1,
        definition: {
          name: "Pyroblast",
          mana_cost: "{R}",
          mana_value: 1,
          colors: ["R"],
          type_line: "Instant",
        },
        printing: { external_printing_ref: null, rarity: "uncommon" },
      },
    ]);
    expect(deck.main).toHaveLength(3);
    expect(deck.main[0]).toMatchObject({
      name: "Atraxa, Praetors' Voice",
      manaValue: 4,
      color: "M",
      rarity: "mythic",
    });
    expect(deck.main[0]?.faceUrl).toContain(
      "d0d33d52-3d28-4635-b985-51e126289259",
    );
    expect(deck.main[1]).toMatchObject({
      name: "Lightning Bolt",
      cost: ["R"],
      manaValue: 1,
      color: "R",
      faceUrl: "https://example.test/bolt.png",
    });
    expect(deck.sideboard).toHaveLength(1);
    expect(deck.sideboard[0]?.name).toBe("Pyroblast");
  });

  test("preserves full finish, DFC back face, set, collector number, and border metadata on registered deck cards", () => {
    const deck = parseHubDeckCards([
      {
        id: "foil-dfc",
        section: "main",
        quantity: 1,
        definition: {
          name: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
          mana_cost: "{2}{R}",
          mana_value: 3,
          colors: ["R"],
          type_line: "Enchantment — Saga // Enchantment Creature — Goblin Shaman",
          oracle_text: "I — Create a 2/2 red Goblin Shaman creature token.",
        },
        printing: {
          external_printing_ref: "24c0d87b-0049-4beb-b9cb-6f813b7aa7dc",
          rarity: "rare",
          finish: "foil",
          layout: "transform",
          set: { code: "neo" },
          collector_number: "141",
          promo_types: ["boosterfun"],
          border_color: "borderless",
          square_corners: true,
        },
      },
    ]);

    expect(deck.main).toHaveLength(1);
    expect(deck.main[0]).toMatchObject({
      name: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
      setCode: "NEO",
      collectorNumber: "141",
      layout: "transform",
      promoTypes: ["boosterfun"],
      borderColor: "borderless",
      squareCorners: true,
    });
    expect(deck.main[0]?.finish).toContain("Foil");
    expect(deck.main[0]?.backUrl).toContain("/back/");
  });
});
