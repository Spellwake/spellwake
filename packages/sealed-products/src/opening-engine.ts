import type {
  CardBorderColor,
  FoilFinishId,
  NeonInkColor,
  PackThickness,
  PatternFoilKind,
} from "@spellwake/booster-pack";
import type {
  SealedLegalityScope,
  SealedProductLine,
  SealedProductModelKind,
} from "./product-spec.ts";

/**
 * Authoritative minting policy for Spellwake's sealed economy.
 *
 * Sealed inventory units remain 100% fungible until open time (`mint_on_open`).
 * Minting on open prevents pack-mapping side channels in player-to-player trading
 * and avoids pre-allocating millions of unopened card rows, while finite serialized
 * printings (e.g. "042 / 500") are claimed atomically via `claimSerial` only when
 * a serialized slot triggers.
 */
export const SEALED_MINT_POLICY = "mint_on_open" as const;

export type ManaColor = "W" | "U" | "B" | "R" | "G";
export type CardRarity =
  | "common"
  | "uncommon"
  | "rare"
  | "mythic"
  | "land"
  | "token";

export type SealedCardEntry = {
  printingId: string;
  name: string;
  setCode: string;
  collectorNumber: string;
  rarity: CardRarity;
  colors: readonly ManaColor[];
  weight: number;
  faceUrl?: string | null;
  backUrl?: string | null;
  finishKind?: FoilFinishId;
  promoTypes?: readonly string[];
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  squareCorners?: boolean;
  layout?: string;
  /** Optional finite serialized pool identifier (e.g. "fdn:serialized:500"). */
  serialPoolKey?: string;
  serialCap?: number;
};

export type CollationSheet = {
  sheetKey: string;
  entries: readonly SealedCardEntry[];
  isFoil: boolean;
  finishKind: FoilFinishId;
  isFixed: boolean;
  balanceColors: boolean;
  allowDuplicates: boolean;
  revealChapter: number;
};

/**
 * One physical slot inside a pack or fixed deck, ordered strictly front-to-back
 * (`slotIndex` ascending). `count` cards are drawn from `sheetKey` at this position.
 */
export type CollationSlot = {
  slotIndex: number;
  label: string;
  count: number;
  sheetKey: string;
  revealChapter: number;
};

export type WeightedBoosterVariant = {
  weight: number;
  label: string;
  slots: readonly CollationSlot[];
};

export type SealedAccessoryKind =
  | "spindown_d20"
  | "planar_die"
  | "deck_box"
  | "dividers"
  | "rulebook"
  | "life_wheel"
  | "oversized_card"
  | "tokens";

export type ContainerComponent =
  | {
      kind: "sub_product";
      skuKey: string;
      quantity: number;
      label: string;
    }
  | {
      kind: "fixed_cards";
      sheetKey: string;
      label: string;
    }
  | {
      kind: "accessory";
      accessoryKind: SealedAccessoryKind;
      label: string;
    };

export type SealedProductDefinition = {
  skuKey: string;
  setCode: string;
  setName: string;
  title: string;
  releaseYear: number;
  era: string;
  productLine: SealedProductLine;
  physicalModelKind: SealedProductModelKind;
  legalityScope: SealedLegalityScope;
  packCount: number | null;
  cardCount: number | null;
  isContainer: boolean;
  packThickness?: PackThickness;
  msrpUsdCents: number;
  basePriceCoins: number;
  packEquivalentUnits: number;
  accentColor: string;
  artUrl?: string | null;
  description: string;
  /** Sheets referenced by `variants` or `components` (fixed_cards). */
  sheets: Readonly<Record<string, CollationSheet>>;
  /** Weighted pack collation variants (front-to-back ordered slots). */
  variants?: readonly WeightedBoosterVariant[];
  /** Recursive child products, fixed bonus promos, and physical accessories. */
  components?: readonly ContainerComponent[];
};

export type OpenedCardSlot = {
  /** 1-based physical position from the front of the pack. */
  position: number;
  /** 1-based distance from the back of the pack (1 = back card, 3 = third from back). */
  fromBack: number;
  slotIndex: number;
  slotLabel: string;
  revealChapter: number;
  printingId: string;
  name: string;
  setCode: string;
  collectorNumber: string;
  rarity: CardRarity;
  colors: readonly ManaColor[];
  faceUrl: string | null;
  backUrl: string | null;
  finishKind: FoilFinishId;
  promoTypes: readonly string[];
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor: CardBorderColor;
  squareCorners: boolean;
  layout: string;
  serialNumber: string | null;
};

export type OpenedPackResult = {
  packIndex: number;
  packCode: string;
  skuKey: string;
  setCode: string;
  title: string;
  variantLabel: string;
  cards: readonly OpenedCardSlot[];
};

export type SealedRevealTreeContract = {
  containerSkuKey?: string;
  packs: {
    packCode: string;
    setCode: string;
    cards: {
      printingId: string;
      finishKind: FoilFinishId;
      serialNumber?: string;
      chapter?: number;
    }[];
  }[];
};

export type OpenSealedMode = "open_all" | "unpack_container";

export type OpenSealedOptions = {
  /**
   * Optional deterministic hex seed (64 hex chars / 32 bytes) for reproducible
   * tests and server receipt verification. Defaults to fresh CSPRNG bytes.
   */
  seedHex?: string;
  /** `"open_all"` cracks nested sub-packs into ordered cards; `"unpack_container"` stops at child sealed products + bonus cards. */
  mode?: OpenSealedMode;
  /** Optional server-side finite serial number allocator (e.g. Postgres SKIP LOCKED claim). */
  claimSerial?: (poolKey: string, cap: number, rng: OpeningRng) => string | null;
  /** Safety ceiling against deep container chains (default 6). */
  maxDepth?: number;
  /** Safety ceiling against exponential container amplification (default 500 packs). */
  maxPacks?: number;
  /** Safety ceiling on total minted cards per open call (default 12,000). */
  maxCards?: number;
};

export type OpenSealedResult = {
  mintPolicy: typeof SEALED_MINT_POLICY;
  receiptId: string;
  seedFingerprint: string;
  skuKey: string;
  setCode: string;
  title: string;
  productLine: SealedProductLine;
  physicalModelKind: SealedProductModelKind;
  mode: OpenSealedMode;
  unpackedProducts: readonly { skuKey: string; title: string; quantity: number }[];
  accessories: readonly { accessoryKind: SealedAccessoryKind; label: string }[];
  packs: readonly OpenedPackResult[];
  /** Aggregated flat printing counts compatible with `OwnedPackOutcome.contents`. */
  flatContents: readonly { printingId: string; quantity: number }[];
  /** Hierarchical reveal tree compatible with `SealedRevealTree`. */
  revealTree: SealedRevealTreeContract;
  totalCards: number;
};

export type OpeningRng = {
  nextUint32: () => number;
  nextFloat: () => number;
  nextInt: (maxExclusive: number) => number;
};

// --- FIPS 180-4 SHA-256 (synchronous, zero dependencies, matches Rust `sha2::Sha256`) ---

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
  0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
  0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
  0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
  0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
  0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
  0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
  0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function sha256Bytes(message: Uint8Array): Uint8Array {
  const bitLen = message.length * 8;
  const paddedLen = Math.ceil((message.length + 9) / 64) * 64;
  const padded = new Uint8Array(paddedLen);
  padded.set(message);
  padded[message.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x100000000), false);
  view.setUint32(paddedLen - 4, bitLen >>> 0, false);

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;
  const w = new Uint32Array(64);

  for (let offset = 0; offset < paddedLen; offset += 64) {
    for (let i = 0; i < 16; i += 1) {
      w[i] = view.getUint32(offset + i * 4, false);
    }
    for (let i = 16; i < 64; i += 1) {
      const w15 = w[i - 15]!;
      const w2 = w[i - 2]!;
      const s0 =
        ((w15 >>> 7) | (w15 << 25)) ^
        ((w15 >>> 18) | (w15 << 14)) ^
        (w15 >>> 3);
      const s1 =
        ((w2 >>> 17) | (w2 << 15)) ^
        ((w2 >>> 19) | (w2 << 13)) ^
        (w2 >>> 10);
      w[i] = (w[i - 16]! + s0 + w[i - 7]! + s1) >>> 0;
    }

    let a = h0;
    let b = h1;
    let c = h2;
    let d = h3;
    let e = h4;
    let f = h5;
    let g = h6;
    let h = h7;

    for (let i = 0; i < 64; i += 1) {
      const S1 =
        ((e >>> 6) | (e << 26)) ^
        ((e >>> 11) | (e << 21)) ^
        ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[i]! + w[i]!) >>> 0;
      const S0 =
        ((a >>> 2) | (a << 30)) ^
        ((a >>> 13) | (a << 19)) ^
        ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;
      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }

    h0 = (h0 + a) >>> 0;
    h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0;
    h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0;
    h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0;
    h7 = (h7 + h) >>> 0;
  }

  const out = new Uint8Array(32);
  const outView = new DataView(out.buffer);
  outView.setUint32(0, h0, false);
  outView.setUint32(4, h1, false);
  outView.setUint32(8, h2, false);
  outView.setUint32(12, h3, false);
  outView.setUint32(16, h4, false);
  outView.setUint32(20, h5, false);
  outView.setUint32(24, h6, false);
  outView.setUint32(28, h7, false);
  return out;
}

const DOMAIN_PREFIX = new TextEncoder().encode("spellwake-sealed-open-v1:");

function bytesToHex(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i]!.toString(16).padStart(2, "0");
  }
  return out;
}

function hexToBytes(hex: string): Uint8Array {
  const clean = hex.trim().toLowerCase().replace(/^0x/, "");
  if (!/^[0-9a-f]+$/.test(clean) || clean.length % 2 !== 0 || clean.length < 16) {
    throw new Error(
      "Invalid opening seed hex: expected at least 16 even hex characters.",
    );
  }
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i += 1) {
    out[i] = Number.parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function sha256HexString(input: string): string {
  return bytesToHex(sha256Bytes(new TextEncoder().encode(input)));
}

function freshEntropyBytes(): Uint8Array {
  const bytes = new Uint8Array(32);
  if (typeof globalThis.crypto?.getRandomValues === "function") {
    globalThis.crypto.getRandomValues(bytes);
    return bytes;
  }
  throw new Error(
    "Web Crypto getRandomValues is unavailable; pass an explicit server CSPRNG seedHex.",
  );
}

/**
 * Counter-mode SHA-256 CSPRNG preserving full 256-bit seed entropy and
 * matching `services/application/src/sealed_products.rs` domain separation.
 * Never collapses entropy to 32 bits and never calls `Math.random()`.
 */
export function createOpeningRng(seedBytes: Uint8Array): OpeningRng {
  // Normalize arbitrary-length seed inputs to an exact 32-byte key via SHA-256 if != 32 bytes.
  const key = seedBytes.length === 32 ? new Uint8Array(seedBytes) : sha256Bytes(seedBytes);
  const blockInput = new Uint8Array(DOMAIN_PREFIX.length + 32 + 8);
  blockInput.set(DOMAIN_PREFIX, 0);
  blockInput.set(key, DOMAIN_PREFIX.length);
  const counterView = new DataView(blockInput.buffer);

  let counter = 0n;
  let words = new Uint32Array(0);
  let wordIndex = 8;

  const refill = (): void => {
    counterView.setBigUint64(DOMAIN_PREFIX.length + 32, counter, false);
    counter += 1n;
    const digest = sha256Bytes(blockInput);
    const dv = new DataView(digest.buffer);
    words = new Uint32Array(8);
    for (let i = 0; i < 8; i += 1) {
      words[i] = dv.getUint32(i * 4, false);
    }
    wordIndex = 0;
  };

  const nextUint32 = (): number => {
    if (wordIndex >= 8) refill();
    return words[wordIndex++]!;
  };

  const nextFloat = (): number => nextUint32() / 4294967296;

  const nextInt = (maxExclusive: number): number => {
    if (!Number.isFinite(maxExclusive) || maxExclusive <= 1) return 0;
    const bound = Math.floor(maxExclusive);
    if (bound <= 1) return 0;
    if (bound > Number.MAX_SAFE_INTEGER) {
      throw new Error(`nextInt bound exceeds MAX_SAFE_INTEGER: ${maxExclusive}`);
    }
    if (bound <= 0x1_0000_0000) {
      const limit = Math.floor(0x1_0000_0000 / bound) * bound;
      let r = nextUint32();
      while (r >= limit) r = nextUint32();
      return r % bound;
    }
    // 53-bit rejection sampling for huge sheet weights (> 2^32).
    const max53 = 0x20_0000_0000_0000;
    const limit53 = Math.floor(max53 / bound) * bound;
    while (true) {
      const hi = nextUint32() & 0x1f_ffff;
      const lo = nextUint32();
      const val = hi * 0x1_0000_0000 + lo;
      if (val < limit53) return val % bound;
    }
  };

  return { nextUint32, nextFloat, nextInt };
}

/** Bounded session serial registry for live interactive previews (never used when an explicit `seedHex` is replayed). */
const MAX_LOCAL_SERIAL_POOLS = 64;
const localClaimedSerials = new Map<string, Set<number>>();

function claimInteractiveSerial(
  poolKey: string,
  cap: number,
  rng: OpeningRng,
): string | null {
  if (!Number.isInteger(cap) || cap <= 0) return null;
  let used = localClaimedSerials.get(poolKey);
  if (!used) {
    if (localClaimedSerials.size >= MAX_LOCAL_SERIAL_POOLS) {
      const oldest = localClaimedSerials.keys().next().value;
      if (oldest !== undefined) localClaimedSerials.delete(oldest);
    }
    used = new Set<number>();
    localClaimedSerials.set(poolKey, used);
  }
  if (used.size >= cap) return null;
  let pick = 1 + rng.nextInt(cap);
  let attempts = 0;
  while (used.has(pick) && attempts < cap) {
    pick = (pick % cap) + 1;
    attempts += 1;
  }
  if (used.has(pick)) return null;
  used.add(pick);
  const pad = String(cap).length;
  return `${String(pick).padStart(pad, "0")} / ${cap}`;
}

function claimDeterministicSerial(
  _poolKey: string,
  cap: number,
  rng: OpeningRng,
): string | null {
  if (!Number.isInteger(cap) || cap <= 0) return null;
  const pick = 1 + rng.nextInt(cap);
  const pad = String(cap).length;
  return `${String(pick).padStart(pad, "0")} / ${cap}`;
}

function pickWeighted<T extends { weight: number }>(
  items: readonly T[],
  rng: OpeningRng,
): T {
  let total = 0;
  for (const item of items) {
    const w = Number.isFinite(item.weight) && item.weight > 0 ? Math.trunc(item.weight) : 0;
    total += w;
  }
  if (total <= 0) {
    throw new Error("Weighted collation table has zero positive weight.");
  }
  let roll = rng.nextInt(total);
  for (const item of items) {
    const w = Number.isFinite(item.weight) && item.weight > 0 ? Math.trunc(item.weight) : 0;
    if (w === 0) continue;
    if (roll < w) return item;
    roll -= w;
  }
  return items[items.length - 1]!;
}

const WUBRG: readonly ManaColor[] = ["W", "U", "B", "R", "G"];

function drawFromSheet(
  sheet: CollationSheet,
  count: number,
  rng: OpeningRng,
  usedInPack: Set<string>,
): SealedCardEntry[] {
  if (sheet.entries.length === 0 || count <= 0) return [];
  if (sheet.isFixed) {
    const out: SealedCardEntry[] = [];
    for (let i = 0; i < count; i += 1) {
      const entry = sheet.entries[i % sheet.entries.length]!;
      out.push(entry);
    }
    return out;
  }

  const drawn: SealedCardEntry[] = [];
  // Track per-pass exhaustion so sheets smaller than `count` cycle evenly without clustered repeats.
  const passUsed = new Set<string>(usedInPack);

  const available = (): SealedCardEntry[] => {
    if (sheet.allowDuplicates) return [...sheet.entries];
    let filtered = sheet.entries.filter((e) => !passUsed.has(e.printingId));
    if (filtered.length === 0) {
      passUsed.clear();
      filtered = [...sheet.entries];
    }
    return filtered;
  };

  // Authentic WUBRG color balancing for common runs (guarantees each present color at least once).
  if (sheet.balanceColors && count >= 5) {
    const presentColors = WUBRG.filter((color) =>
      sheet.entries.some(
        (entry) => entry.colors.length === 1 && entry.colors[0] === color,
      ),
    );
    const shuffledColors = [...presentColors];
    for (let i = shuffledColors.length - 1; i > 0; i -= 1) {
      const j = rng.nextInt(i + 1);
      const tmp = shuffledColors[i]!;
      shuffledColors[i] = shuffledColors[j]!;
      shuffledColors[j] = tmp;
    }
    for (const color of shuffledColors) {
      if (drawn.length >= count) break;
      const colorPool = available().filter(
        (entry) => entry.colors.length === 1 && entry.colors[0] === color,
      );
      if (colorPool.length > 0) {
        const picked = pickWeighted(colorPool, rng);
        drawn.push(picked);
        if (!sheet.allowDuplicates) {
          usedInPack.add(picked.printingId);
          passUsed.add(picked.printingId);
        }
      }
    }
  }

  while (drawn.length < count) {
    const pool = available();
    const picked = pickWeighted(pool, rng);
    drawn.push(picked);
    if (!sheet.allowDuplicates) {
      usedInPack.add(picked.printingId);
      passUsed.add(picked.printingId);
    }
  }

  return drawn;
}

function buildSafePackCode(skuKey: string, packIndex: number): string {
  const suffix = `-${String(packIndex + 1).padStart(2, "0")}`;
  const cleanSku = skuKey.replaceAll(/[^\x20-\x7E]/g, "_").slice(0, 96 - suffix.length);
  return `${cleanSku}${suffix}`;
}

function finalizeOpenedPack(
  packIndex: number,
  def: SealedProductDefinition,
  variantLabel: string,
  rawSlots: readonly {
    slotIndex: number;
    slotLabel: string;
    revealChapter: number;
    sheet: CollationSheet;
    entry: SealedCardEntry;
  }[],
  rng: OpeningRng,
  claimSerial: (poolKey: string, cap: number, rng: OpeningRng) => string | null,
): OpenedPackResult {
  const total = rawSlots.length;
  const cards: OpenedCardSlot[] = rawSlots.map((item, idx) => {
    const position = idx + 1;
    const fromBack = total - idx;
    const entry = item.entry;
    const baseFinish: FoilFinishId =
      entry.finishKind ??
      (item.sheet.finishKind !== "nonfoil"
        ? item.sheet.finishKind
        : item.sheet.isFoil
          ? "traditional"
          : "nonfoil");

    let serialNumber: string | null = null;
    const isSerialCandidate = Boolean(entry.serialPoolKey && entry.serialCap);
    if (entry.serialPoolKey && entry.serialCap) {
      serialNumber = claimSerial(entry.serialPoolKey, entry.serialCap, rng);
    }

    const promoSet = new Set<string>(entry.promoTypes ?? []);
    let finishKind: FoilFinishId = baseFinish;
    if (serialNumber) {
      finishKind = "double_rainbow";
      promoSet.add("serialized");
      promoSet.add("doublerainbow");
    } else if (isSerialCandidate) {
      // Finite serial pool exhausted: downgrade cleanly to non-serialized traditional foil.
      promoSet.delete("serialized");
      promoSet.delete("doublerainbow");
      if (finishKind === "double_rainbow") finishKind = "traditional";
    }

    return {
      position,
      fromBack,
      slotIndex: item.slotIndex,
      slotLabel: item.slotLabel,
      revealChapter: item.revealChapter,
      printingId: entry.printingId,
      name: entry.name,
      setCode: entry.setCode,
      collectorNumber: entry.collectorNumber,
      rarity: entry.rarity,
      colors: entry.colors,
      faceUrl: entry.faceUrl ?? null,
      backUrl: entry.backUrl ?? null,
      finishKind,
      promoTypes: [...promoSet],
      ...(entry.neonColor ? { neonColor: entry.neonColor } : {}),
      ...(entry.patternKind ? { patternKind: entry.patternKind } : {}),
      borderColor:
        entry.borderColor ??
        (def.legalityScope === "memorabilia_gold_border"
          ? "gold"
          : def.legalityScope === "casual_un_set"
            ? "silver"
            : "black"),
      squareCorners: Boolean(entry.squareCorners),
      layout: entry.layout ?? "normal",
      serialNumber,
    };
  });

  return {
    packIndex,
    packCode: buildSafePackCode(def.skuKey, packIndex),
    skuKey: def.skuKey,
    setCode: def.setCode,
    title: def.title,
    variantLabel,
    cards,
  };
}

/**
 * Open ANY Magic: The Gathering sealed product on the fly with authentic
 * front-to-back physical slot ordering, WUBRG common color balancing,
 * duplicate protection, recursive container unpacking, and Mint-on-Open
 * 256-bit counter-mode SHA-256 entropy.
 */
export function openSealedProduct(
  catalog: ReadonlyMap<string, SealedProductDefinition>,
  skuKey: string,
  options: OpenSealedOptions = {},
): OpenSealedResult {
  const root = catalog.get(skuKey);
  if (!root) {
    throw new Error(`Unknown sealed product SKU: "${skuKey}".`);
  }
  const hasExplicitSeed = typeof options.seedHex === "string";
  const seedBytes = hasExplicitSeed
    ? hexToBytes(options.seedHex!)
    : freshEntropyBytes();
  const seedHex = bytesToHex(seedBytes);
  const seedFingerprint = sha256HexString(`fingerprint:${seedHex}`).slice(0, 16);
  const receiptId = `rcpt_${sha256HexString(`receipt:${skuKey}:${seedHex}`).slice(0, 16)}`;
  const rng = createOpeningRng(seedBytes);
  const mode: OpenSealedMode = options.mode ?? "open_all";
  const claimSerial =
    options.claimSerial ??
    (hasExplicitSeed ? claimDeterministicSerial : claimInteractiveSerial);
  const maxDepth = options.maxDepth ?? 6;
  const maxPacks = options.maxPacks ?? 500;
  const maxCards = options.maxCards ?? 12_000;

  const unpackedCounts = new Map<
    string,
    { skuKey: string; title: string; quantity: number }
  >();
  const accessories: { accessoryKind: SealedAccessoryKind; label: string }[] = [];
  const packs: OpenedPackResult[] = [];
  const visiting = new Set<string>();
  let mintedCardBudget = 0;

  const pushPack = (pack: OpenedPackResult): void => {
    if (packs.length >= maxPacks) {
      throw new Error(`Sealed opening exceeded pack budget (${maxPacks}).`);
    }
    mintedCardBudget += pack.cards.length;
    if (mintedCardBudget > maxCards) {
      throw new Error(`Sealed opening exceeded card budget (${maxCards}).`);
    }
    packs.push(pack);
  };

  const openVariantProduct = (def: SealedProductDefinition): void => {
    if (!def.variants || def.variants.length === 0) return;
    const chosenVariant = pickWeighted(def.variants, rng);
    const orderedSlots = [...chosenVariant.slots].sort(
      (a, b) => a.slotIndex - b.slotIndex,
    );
    const usedInPack = new Set<string>();
    const rawSlots: {
      slotIndex: number;
      slotLabel: string;
      revealChapter: number;
      sheet: CollationSheet;
      entry: SealedCardEntry;
    }[] = [];

    for (const slot of orderedSlots) {
      const sheet = def.sheets[slot.sheetKey];
      if (!sheet) {
        throw new Error(
          `Missing collation sheet "${slot.sheetKey}" on product "${def.skuKey}".`,
        );
      }
      const drawn = drawFromSheet(sheet, slot.count, rng, usedInPack);
      for (const entry of drawn) {
        rawSlots.push({
          slotIndex: slot.slotIndex,
          slotLabel: slot.label,
          revealChapter: slot.revealChapter ?? sheet.revealChapter,
          sheet,
          entry,
        });
      }
    }

    pushPack(
      finalizeOpenedPack(
        packs.length,
        def,
        chosenVariant.label,
        rawSlots,
        rng,
        claimSerial,
      ),
    );
  };

  const visit = (def: SealedProductDefinition, depth: number): void => {
    if (depth > maxDepth) {
      throw new Error(
        `Sealed container recursion depth exceeded (${maxDepth}) at "${def.skuKey}".`,
      );
    }
    if (visiting.has(def.skuKey)) {
      throw new Error(
        `Cyclic sealed container reference detected at "${def.skuKey}".`,
      );
    }
    visiting.add(def.skuKey);

    try {
      if (def.variants && def.variants.length > 0) {
        openVariantProduct(def);
      }

      if (!def.components || def.components.length === 0) return;

      for (const component of def.components) {
        if (component.kind === "accessory") {
          accessories.push({
            accessoryKind: component.accessoryKind,
            label: component.label,
          });
        } else if (component.kind === "fixed_cards") {
          const sheet = def.sheets[component.sheetKey];
          if (!sheet) {
            throw new Error(
              `Missing fixed_cards sheet "${component.sheetKey}" on "${def.skuKey}".`,
            );
          }
          const rawSlots = sheet.entries.map((entry, idx) => ({
            slotIndex: idx + 1,
            slotLabel: component.label,
            revealChapter: sheet.revealChapter,
            sheet,
            entry,
          }));
          pushPack(
            finalizeOpenedPack(
              packs.length,
              def,
              component.label,
              rawSlots,
              rng,
              claimSerial,
            ),
          );
        } else if (component.kind === "sub_product") {
          if (
            !Number.isInteger(component.quantity) ||
            component.quantity <= 0 ||
            component.quantity > maxPacks
          ) {
            throw new Error(
              `Invalid sub_product quantity (${component.quantity}) on "${def.skuKey}".`,
            );
          }
          const child = catalog.get(component.skuKey);
          if (!child) {
            throw new Error(
              `Container "${def.skuKey}" references unknown child SKU "${component.skuKey}".`,
            );
          }
          if (mode === "unpack_container" && depth === 0) {
            const prev = unpackedCounts.get(child.skuKey);
            if (prev) {
              prev.quantity += component.quantity;
            } else {
              unpackedCounts.set(child.skuKey, {
                skuKey: child.skuKey,
                title: child.title,
                quantity: component.quantity,
              });
            }
          } else {
            for (let q = 0; q < component.quantity; q += 1) {
              visit(child, depth + 1);
            }
          }
        }
      }
    } finally {
      visiting.delete(def.skuKey);
    }
  };

  visit(root, 0);

  const countMap = new Map<string, number>();
  let totalCards = 0;
  for (const pack of packs) {
    for (const card of pack.cards) {
      totalCards += 1;
      countMap.set(card.printingId, (countMap.get(card.printingId) ?? 0) + 1);
    }
  }
  const flatContents = [...countMap.entries()].map(([printingId, quantity]) => ({
    printingId,
    quantity,
  }));

  const revealTree: SealedRevealTreeContract = {
    ...(root.isContainer ? { containerSkuKey: root.skuKey } : {}),
    packs: packs.map((pack) => ({
      packCode: pack.packCode,
      setCode: pack.setCode,
      cards: pack.cards.map((card) => ({
        printingId: card.printingId,
        finishKind: card.finishKind,
        ...(card.serialNumber ? { serialNumber: card.serialNumber } : {}),
        chapter: card.revealChapter,
      })),
    })),
  };

  return {
    mintPolicy: SEALED_MINT_POLICY,
    receiptId,
    seedFingerprint,
    skuKey: root.skuKey,
    setCode: root.setCode,
    title: root.title,
    productLine: root.productLine,
    physicalModelKind: root.physicalModelKind,
    mode,
    unpackedProducts: [...unpackedCounts.values()],
    accessories,
    packs,
    flatContents,
    revealTree,
    totalCards,
  };
}
