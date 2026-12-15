export type PatreonTierSlug =
  | "patreon-01-initiate"
  | "patreon-02-adept"
  | "patreon-03-mage"
  | "patreon-04-archmage"
  | "patreon-05-benefactor";

export type PatreonFxMode = 1 | 5 | 7 | 8;

export type PatreonSleeveMaterialConfig = {
  readonly stockHex: number;
  readonly innerLinerHex: number;
  readonly isMatte: boolean;
  readonly sheen: number;
  readonly sheenColor: number;
  readonly fxMode: PatreonFxMode;
  readonly isHolo: boolean;
};

export const PATREON_SLEEVE_CONFIGS: Readonly<
  Record<PatreonTierSlug, PatreonSleeveMaterialConfig>
> = {
  "patreon-01-initiate": {
    stockHex: 0x171d2c,
    innerLinerHex: 0xd9c6a0,
    isMatte: true,
    sheen: 0.42,
    sheenColor: 0x3b4868,
    fxMode: 1,
    isHolo: false,
  },
  "patreon-02-adept": {
    stockHex: 0x0c202a,
    innerLinerHex: 0x0a1014,
    isMatte: true,
    sheen: 0.52,
    sheenColor: 0x3c7e92,
    fxMode: 5,
    isHolo: false,
  },
  "patreon-03-mage": {
    stockHex: 0x0c1429,
    innerLinerHex: 0x141e38,
    isMatte: false,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 8,
    isHolo: true,
  },
  "patreon-04-archmage": {
    stockHex: 0x110c20,
    innerLinerHex: 0x1c1433,
    isMatte: true,
    sheen: 0.65,
    sheenColor: 0x5c3696,
    fxMode: 8,
    isHolo: true,
  },
  "patreon-05-benefactor": {
    stockHex: 0x18050b,
    innerLinerHex: 0xd6b676,
    isMatte: true,
    sheen: 0.88,
    sheenColor: 0x6b132b,
    fxMode: 7,
    isHolo: false,
  },
};

export function isPatreonTierSlug(
  value: string | null | undefined,
): value is PatreonTierSlug {
  return !!value && Object.hasOwn(PATREON_SLEEVE_CONFIGS, value);
}

export function patreonPrintPaths(tier: PatreonTierSlug, surface: "sleeve" | "back") {
  const path = `cosmetics/patreon/${tier.slice("patreon-".length)}/${surface}`;
  return {
    ink: path + "-ink.webp",
    relief: path + "-relief.webp",
    leaf: path + "-leaf.webp",
  };
}

export const patreonPrintAssets = Object.keys(PATREON_SLEEVE_CONFIGS)
  .filter(isPatreonTierSlug)
  .flatMap((tier) => [
    ...Object.values(patreonPrintPaths(tier, "sleeve")),
    ...Object.values(patreonPrintPaths(tier, "back")),
  ]);
