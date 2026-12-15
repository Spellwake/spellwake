import { describe, expect, test } from "bun:test";
import {
  accountTrophiesResponseSchema,
  collectionEventCalendarResponseSchema,
  deckBracketBadgeSchema,
  gameEntropyCommitmentSchema,
  limitedPodRosterSchema,
  marketFillAckSchema,
  matchEntropyRevealSchema,
  sealedProductCatalogResponseSchema,
  spectatorStreamWindowSchema,
} from "./feature-systems.ts";

const UUID_1 = "11111111-1111-4111-8111-111111111111";
const UUID_2 = "22222222-2222-4222-8222-222222222222";
const HEX_64 = "a".repeat(64);
const ISO = "2026-11-29T20:00:00.000000Z";

describe("Phase 6 feature system contracts", () => {
  test("validates commit-reveal commitment and reveal with opening d20", () => {
    const commit = gameEntropyCommitmentSchema.parse({
      gameId: UUID_1,
      algorithm: "fisher-yates-u64-tail-v1",
      seedCommitment: HEX_64,
      committedAt: ISO,
      revealEligible: true,
    });
    expect(commit.revealEligible).toBe(true);

    const reveal = matchEntropyRevealSchema.parse({
      gameId: UUID_1,
      algorithm: "fisher-yates-u64-tail-v1",
      seedCommitment: HEX_64,
      masterSeed: HEX_64,
      committedAt: ISO,
      openingRoll: {
        seatIds: [UUID_1, UUID_2],
        rollRounds: [[14, 7]],
        chooserSeatId: UUID_1,
      },
    });
    expect(reveal.openingRoll?.chooserSeatId).toBe(UUID_1);
  });

  test("validates blinded limited pod roster and spectator stream window", () => {
    const roster = limitedPodRosterSchema.parse({
      eventId: UUID_1,
      playMode: "collection",
      state: "registering",
      podBlinded: true,
      maxSeats: 8,
      seats: [
        {
          seatIndex: 0,
          seatLabel: "Seat 1",
          controllerKind: "human",
          teamIndex: null,
          isSelf: false,
          enrollmentId: null,
          accountId: null,
          wins: 0,
          losses: 0,
          draws: 0,
          matchesCompleted: 0,
          dropped: false,
          enrolledAt: null,
        },
      ],
    });
    expect(roster.podBlinded).toBe(true);
    expect(roster.seats[0]?.accountId).toBeNull();

    const win = spectatorStreamWindowSchema.parse({
      matchId: UUID_1,
      delaySeconds: 180,
      visibleThroughAt: ISO,
      revealHandsAfterDelay: true,
      broadcastOverlayEnabled: true,
      isOrganizer: false,
    });
    expect(win.delaySeconds).toBe(180);
  });

  test("validates bracket badge, calendar, trophies, sealed catalog, and partial fills", () => {
    expect(
      deckBracketBadgeSchema.parse({
        deckRevisionId: UUID_1,
        deterministicFloor: 2,
        assessedBracket: 3,
        layer2Source: "deterministic",
        includesUb: false,
        publicTags: ["game-changers:1"],
      }).assessedBracket,
    ).toBe(3);

    expect(
      collectionEventCalendarResponseSchema.parse({
        occurrences: [
          {
            id: UUID_1,
            idempotencyKey: "calendar:fnd:1:fdn",
            eventKind: "friday_night_draft",
            title: "Friday Night Draft",
            formatKey: "draft",
            setCode: "FDN",
            flightLabel: "Europe Prime",
            commanderBracket: null,
            entryCoins: 600,
            burnCoins: 200,
            requiredProductKind: "play_booster",
            requiredProductQty: 3,
            minPlayers: 8,
            maxPlayers: 64,
            trophyTitle: "FNM Draft 3-0 Trophy",
            startsAt: ISO,
            limitedEventId: UUID_2,
            swissTournamentId: null,
            state: "open",
          },
        ],
      }).occurrences.length,
    ).toBe(1);

    expect(
      accountTrophiesResponseSchema.parse({
        accountId: UUID_1,
        trophies: [
          {
            id: UUID_2,
            eventKind: "limited_pod",
            sourceEventId: UUID_1,
            formatKey: "draft",
            title: "Foundations 3-0 Trophy",
            recordLabel: "3-0",
            awardedAt: ISO,
          },
        ],
      }).trophies[0]?.recordLabel,
    ).toBe("3-0");

    expect(
      sealedProductCatalogResponseSchema.parse({
        products: [
          {
            id: UUID_1,
            skuKey: "fdn-play-booster",
            setCode: "FDN",
            title: "Foundations Play Booster",
            productLine: "play_booster",
            physicalModelKind: "booster_pack",
            legalityScope: "tournament_legal",
            packCount: 1,
            cardCount: 14,
            isContainer: false,
            msrpUsdCents: 549,
            basePriceCoins: "1000",
            packEquivalentUnits: 1,
            recipe: {},
          },
        ],
      }).products[0]?.skuKey,
    ).toBe("fdn-play-booster");

    expect(
      marketFillAckSchema.parse({
        resourceId: UUID_1,
        remainingQuantity: "2",
        feeCoins: "25",
      }).feeCoins,
    ).toBe("25");
  });
});
