import { describe, expect, test } from "bun:test";
import {
  SHUFFLE_ALGORITHM,
  computeSeedCommitment,
  deriveEntropyWords,
  replayFisherYates,
  replayOpeningD20Rolls,
  verifyShuffleProof,
  type ShuffleProofBundle,
} from "./shuffle-verifier";

describe("shuffle-verifier", () => {
  const gameId = "11111111-2222-4333-8444-555555555555";
  const masterSeed =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

  test("replays the database's opening d20 tie and tiebreak in seat order", async () => {
    // Fixed vector from app.derive_committed_opening_d20, including round 1.
    const seed = "17".padStart(64, "0");
    const seats = [
      "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
    ] as const;
    expect(await replayOpeningD20Rolls(gameId, seed, seats)).toEqual({
      rollRounds: [[18, 18], [11, 14]],
      chooserSeatId: seats[1],
    });
  });

  test("verifies pre-game commitment, committed opening d20 roll, contiguous tape, and Fisher-Yates shuffle replay", async () => {
    const commitment = await computeSeedCommitment(gameId, masterSeed);
    const seedBytes = new Uint8Array(32);
    for (let i = 0; i < 32; i++) {
      seedBytes[i] = Number.parseInt(masterSeed.slice(i * 2, i * 2 + 2), 16);
    }
    const words = await deriveEntropyWords(gameId, seedBytes, 64);
    const before = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    const replayed = replayFisherYates(words, 0, before)!;
    const seatIds = [
      "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
    ];
    const opening = (await replayOpeningD20Rolls(gameId, masterSeed, seatIds))!;

    const bundle: ShuffleProofBundle = {
      gameId,
      algorithm: SHUFFLE_ALGORITHM,
      seedCommitment: commitment,
      masterSeed,
      finalEntropyPosition: replayed.endPosition,
      openingRoll: {
        seatIds,
        rollRounds: opening.rollRounds,
        chooserSeatId: opening.chooserSeatId,
      },
      draws: [
        {
          kind: "shuffle",
          entropyStart: 0,
          entropyEnd: replayed.endPosition,
          before,
          after: replayed.after,
        },
      ],
    };

    const result = await verifyShuffleProof(bundle);
    expect(result).toEqual({
      ok: true,
      commitmentVerified: true,
      contiguousTapeVerified: true,
      openingRollVerified: true,
      shufflesVerified: 1,
      randomDrawsVerified: 0,
      finalEntropyPosition: replayed.endPosition,
    });

    // Rejects tampered committed opening d20 chooser.
    const badOpening = await verifyShuffleProof({
      ...bundle,
      openingRoll: {
        ...bundle.openingRoll!,
        chooserSeatId:
          opening.chooserSeatId === seatIds[0] ? seatIds[1]! : seatIds[0]!,
      },
    });
    expect(badOpening.ok).toBe(false);

    // Rejects tampered library order.
    const tampered: ShuffleProofBundle = {
      ...bundle,
      draws: [
        {
          ...bundle.draws[0]!,
          after: [
            replayed.after[1]!,
            replayed.after[0]!,
            ...replayed.after.slice(2),
          ],
        },
      ],
    };
    const bad = await verifyShuffleProof(tampered);
    expect(bad.ok).toBe(false);

    // Rejects unrevealed mid-BO3 seed cleanly.
    const locked = await verifyShuffleProof({ ...bundle, masterSeed: null });
    expect(locked.ok).toBe(false);
  });
});
