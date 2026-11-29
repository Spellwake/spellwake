/**
 * Client-side cryptographic verifier for Spellwake's commit-reveal shuffler
 * (`fisher-yates-u64-tail-v1`). Recomputes SHA-256("spellwake-entropy-v1:" || gameId || masterSeed)
 * and deterministically replays every logged shuffle, uniform_index, and coin flip locally
 * via Web Crypto so players can prove zero hand smoothing and zero hidden entropy burns.
 */

export const SHUFFLE_ALGORITHM = "fisher-yates-u64-tail-v1";
export const ENTROPY_COMMITMENT_DOMAIN = "spellwake-entropy-v1:";
export const ENTROPY_TAPE_KDF_DOMAIN = "spellwake-entropy-v1:tape:";

export type ShuffleDrawKind = "shuffle" | "uniform-index" | "coin-flip";

export type ShuffleDrawRecord = {
  kind: ShuffleDrawKind;
  entropyStart: number;
  entropyEnd: number;
  bound?: number;
  outcome?: number;
  before?: readonly number[];
  after?: readonly number[];
};

export type ShuffleProofBundle = {
  gameId: string;
  algorithm: string;
  seedCommitment: string;
  masterSeed: string | null;
  finalEntropyPosition: number;
  draws: readonly ShuffleDrawRecord[];
};

export type ShuffleVerificationReport =
  | {
      ok: true;
      commitmentVerified: true;
      contiguousTapeVerified: true;
      shufflesVerified: number;
      randomDrawsVerified: number;
      finalEntropyPosition: number;
    }
  | {
      ok: false;
      reason: string;
    };

const encoder = new TextEncoder();
const U64_DOMAIN = 1n << 64n;

function toLowerHex(bytes: Uint8Array): string {
  let out = "";
  for (const byte of bytes) {
    out += byte.toString(16).padStart(2, "0");
  }
  return out;
}

function parseMasterSeedHex(hex: string): Uint8Array | null {
  if (!/^[0-9a-f]{64}$/.test(hex)) return null;
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    out[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

async function sha256(bytes: Uint8Array): Promise<Uint8Array> {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const digest = await crypto.subtle.digest("SHA-256", copy);
  return new Uint8Array(digest);
}

export async function computeSeedCommitment(
  gameId: string,
  masterSeedHex: string,
): Promise<string> {
  const payload = encoder.encode(
    `${ENTROPY_COMMITMENT_DOMAIN}${gameId}${masterSeedHex}`,
  );
  return toLowerHex(await sha256(payload));
}

export async function deriveEntropyWords(
  gameId: string,
  masterSeedBytes: Uint8Array,
  count: number,
): Promise<bigint[]> {
  const prefix = encoder.encode(`${ENTROPY_TAPE_KDF_DOMAIN}${gameId}`);
  const words: bigint[] = [];
  let blockIndex = 0;

  while (words.length < count) {
    const input = new Uint8Array(prefix.length + masterSeedBytes.length + 4);
    input.set(prefix, 0);
    input.set(masterSeedBytes, prefix.length);
    const view = new DataView(input.buffer);
    view.setUint32(prefix.length + masterSeedBytes.length, blockIndex, false);
    const digest = await sha256(input);
    const digestView = new DataView(
      digest.buffer,
      digest.byteOffset,
      digest.byteLength,
    );
    for (let offset = 0; offset < 32 && words.length < count; offset += 8) {
      words.push(digestView.getBigUint64(offset, true));
    }
    blockIndex += 1;
  }
  return words;
}

function nextBelow(
  words: readonly bigint[],
  cursor: { pos: number },
  bound: number,
): number | null {
  if (!Number.isInteger(bound) || bound <= 0) return null;
  const bigBound = BigInt(bound);
  const limit = (U64_DOMAIN / bigBound) * bigBound;
  while (cursor.pos < words.length) {
    const word = words[cursor.pos]!;
    cursor.pos += 1;
    if (word < limit) {
      return Number(word % bigBound);
    }
  }
  return null;
}

export function replayFisherYates(
  words: readonly bigint[],
  startPosition: number,
  before: readonly number[],
): { after: number[]; endPosition: number } | null {
  if (
    !Number.isInteger(startPosition) ||
    startPosition < 0 ||
    startPosition > words.length
  ) {
    return null;
  }
  const cursor = { pos: startPosition };
  const order = [...before];
  for (let index = order.length - 1; index >= 1; index--) {
    const selected = nextBelow(words, cursor, index + 1);
    if (selected === null) return null;
    const tmp = order[index]!;
    order[index] = order[selected]!;
    order[selected] = tmp;
  }
  return { after: order, endPosition: cursor.pos };
}

const CANONICAL_UUID_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export async function verifyShuffleProof(
  bundle: ShuffleProofBundle,
): Promise<ShuffleVerificationReport> {
  if (bundle.algorithm !== SHUFFLE_ALGORITHM) {
    return {
      ok: false,
      reason: `Unsupported shuffle algorithm: ${bundle.algorithm}.`,
    };
  }
  if (!CANONICAL_UUID_RE.test(bundle.gameId)) {
    return {
      ok: false,
      reason: "Invalid game identifier format.",
    };
  }
  if (
    !Number.isSafeInteger(bundle.finalEntropyPosition) ||
    bundle.finalEntropyPosition < 0
  ) {
    return {
      ok: false,
      reason: "Invalid final entropy tape position.",
    };
  }
  if (bundle.masterSeed === null) {
    return {
      ok: false,
      reason:
        "Master seed unlocks only after the entire match finishes to protect hidden decklists.",
    };
  }
  const seedBytes = parseMasterSeedHex(bundle.masterSeed);
  if (!seedBytes) {
    return { ok: false, reason: "Invalid master seed format." };
  }

  const expectedCommitment = await computeSeedCommitment(
    bundle.gameId,
    bundle.masterSeed,
  );
  if (expectedCommitment !== bundle.seedCommitment) {
    return {
      ok: false,
      reason:
        "Pre-game SHA-256 commitment does not match the revealed master seed.",
    };
  }

  let cursor = 0;
  for (const draw of bundle.draws) {
    if (
      !Number.isSafeInteger(draw.entropyStart) ||
      !Number.isSafeInteger(draw.entropyEnd) ||
      draw.entropyStart !== cursor ||
      draw.entropyEnd < draw.entropyStart
    ) {
      return {
        ok: false,
        reason: "Entropy tape spans are not contiguous from 0 to final position.",
      };
    }
    cursor = draw.entropyEnd;
  }
  if (cursor !== bundle.finalEntropyPosition) {
    return {
      ok: false,
      reason: "Entropy tape has unaccounted words at the end of the game.",
    };
  }

  const words = await deriveEntropyWords(
    bundle.gameId,
    seedBytes,
    bundle.finalEntropyPosition,
  );

  let shufflesVerified = 0;
  let randomDrawsVerified = 0;

  for (let i = 0; i < bundle.draws.length; i++) {
    const draw = bundle.draws[i]!;
    if (draw.kind === "shuffle") {
      if (!draw.before || !draw.after) {
        return { ok: false, reason: `Shuffle #${i + 1} is missing library order.` };
      }
      const replayed = replayFisherYates(words, draw.entropyStart, draw.before);
      if (
        !replayed ||
        replayed.endPosition !== draw.entropyEnd ||
        replayed.after.length !== draw.after.length ||
        replayed.after.some((id, idx) => id !== draw.after![idx])
      ) {
        return {
          ok: false,
          reason: `Shuffle #${i + 1} replay did not match recorded library order.`,
        };
      }
      shufflesVerified += 1;
    } else if (draw.kind === "uniform-index") {
      const c = { pos: draw.entropyStart };
      const replayed =
        draw.bound !== undefined ? nextBelow(words, c, draw.bound) : null;
      if (
        replayed === null ||
        c.pos !== draw.entropyEnd ||
        replayed !== draw.outcome
      ) {
        return {
          ok: false,
          reason: `Random selection #${i + 1} replay did not match.`,
        };
      }
      randomDrawsVerified += 1;
    } else if (draw.kind === "coin-flip") {
      const c = { pos: draw.entropyStart };
      const replayed = nextBelow(words, c, 2);
      if (
        replayed === null ||
        c.pos !== draw.entropyEnd ||
        replayed !== draw.outcome
      ) {
        return {
          ok: false,
          reason: `Coin flip #${i + 1} replay did not match.`,
        };
      }
      randomDrawsVerified += 1;
    } else {
      return {
        ok: false,
        reason: `Unknown entropy draw kind at index #${i + 1}.`,
      };
    }
  }

  return {
    ok: true,
    commitmentVerified: true,
    contiguousTapeVerified: true,
    shufflesVerified,
    randomDrawsVerified,
    finalEntropyPosition: bundle.finalEntropyPosition,
  };
}
