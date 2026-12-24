/** Projected public records; expected facts still require a qualified native projector. */
import { z } from "zod";
import { amountSchema, identifierSchema } from "./primitives.ts";
import {
  ENCHANTMENT_SUBTYPES,
  PLANESWALKER_SUBTYPES,
  SPELL_SUBTYPES,
} from "./custom-cards.ts";
import {
  playerBasisSchema,
  playerHandleSchema,
  playerDisplayTextSchema,
  playerCardTypeSchema,
  playerEnglishLabelSchema,
  rulesCountSchema,
  divisionAmountSchema,
  rulesIntegerSchema,
  type PlayerBasis,
} from "./player-primitives.ts";
import {
  PLAYER_ITEMS,
  playerCastResourceSchema,
  playerCastIntentSchema,
  playerAdditionalCostsSchema,
  playerTargetKey,
  playerCastFaceSchema,
  offeredActionSchema,
  playerCommandSchema,
  playerManaColorSchema,
  playerManaLotEffectSchema,
  playerManaSpendSchema,
  playerStaticManaKeywordSchema,
  playerPaymentSchema,
  playerRestrictedManaSpendSchema,
  restrictedManaKey,
  playerTargetSchema,
  playerObjectTargetSchema,
  playerSeatTargetSchema,
  uniquePlayerValues,
  type PlayerTarget,
} from "./player-actions.ts";
import {
  playerDecisionSchema,
  samePlayerBasis,
  validPlayerDecision,
  playerDecisionReferences,
  type PlayerDecision,
} from "./player-decisions.ts";
import {
  playerMovementBatchSchema,
  validPlayerMovementBatch,
} from "./player-movements.ts";
/** Current participant view request; viewer, artifacts and disclosure are server-owned. */
export const playerViewRequestSchema = z.strictObject({
  gameId: identifierSchema,
  contextId: identifierSchema,
});
export type PlayerViewRequest = z.infer<typeof playerViewRequestSchema>;

export const playerZoneKindSchema = z.enum([
  "library",
  "hand",
  "graveyard",
  "battlefield",
  "stack",
  "exile",
  "command",
  "outside-the-game",
  "ante",
  "absolutely-removed",
]);
export { playerCardTypeSchema } from "./player-primitives.ts";
export const playerSupertypeSchema = z.enum([
  "basic",
  "legendary",
  "ongoing",
  "snow",
  "world",
]);
export const playerLandTypeSchema = z.enum([
  "Cave",
  "Desert",
  "Forest",
  "Gate",
  "Island",
  "Lair",
  "Locus",
  "Mine",
  "Mountain",
  "Plains",
  "Planet",
  "PowerPlant",
  "Sphere",
  "Swamp",
  "Tower",
  "Town",
  "Urzas",
]);
export const playerAbilityKindSchema = z.enum([
  "mana",
  "activated",
  "cycling",
  "ninjutsu",
  "transmute",
  "crew",
  "saddle",
  "tap-chosen-permanent",
  "station",
  "activated-untargeted",
  "triggered",
  "continuous",
]);
export const playerCastModeOfferSchema = z.strictObject({
  allowRepeat: z.boolean().optional(),
  mode: z.number().int().min(0).max(31),
  label: playerDisplayTextSchema(512),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).nullable(),
  ask: playerDisplayTextSchema(128).optional(),
  unavailableReason: playerDisplayTextSchema(128).optional(),
});
const playerManaTapSchema = z.strictObject({
  source: playerHandleSchema,
  ability: playerHandleSchema,
  chosenColor: playerManaColorSchema.optional(),
});
export const playerCastKickerOfferSchema = z.strictObject({
  hybridChoices: z.array(z.enum(["first", "second", "third"])).max(PLAYER_ITEMS).optional(),
  index: z.number().int().min(0).max(65535),
  secondIndex: z.number().int().min(1).max(65535).optional(),
  times: z.number().int().min(1).max(255),
  label: playerDisplayTextSchema(128),
  cost: playerDisplayTextSchema(256).default(""),
  taps: z.array(playerManaTapSchema).max(PLAYER_ITEMS).optional(),
  paySources: z
    .array(playerHandleSchema)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x))
    .optional(),
  payment: playerPaymentSchema.optional(),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
}).refine(k => k.secondIndex === undefined || (k.times === 1 && k.index < k.secondIndex));
// A focused plan uses the same grouped envelope as the submitted slotTargets.
// Tuple masks and their compact slot indexes are separate encodings.
const playerTargetPlanSchema = z.array(z.array(playerTargetSchema).max(PLAYER_ITEMS)
    .refine(group => uniquePlayerValues(group, playerTargetKey))).min(1).max(PLAYER_ITEMS);
const playerTargetPlansSchema = z.array(playerTargetPlanSchema).min(1).max(PLAYER_ITEMS).optional();

// A cursor is only a position within an already issued choice. The server
// rechecks viewer, basis, route, bounds, and every submitted target.
const targetIndex = z.number().int().nonnegative().max(PLAYER_ITEMS);
export const playerPricePositionSchema = z.strictObject({
  family: z.number().int().nonnegative().max(0xffffffff),
  values: z.array(z.number().int().nonnegative().max(0xffffffff)).min(1).max(PLAYER_ITEMS),
});
export const playerPriceSelectionSchema = z.strictObject({
  source: playerHandleSchema,
  cursor: playerPricePositionSchema.nullable(),
});
export const playerPricePageRequestSchema = z.strictObject({
  basis: playerBasisSchema,
  viewerSeatId: identifierSchema,
  selection: playerPriceSelectionSchema,
});
export type PlayerPricePosition = z.infer<typeof playerPricePositionSchema>;
export type PlayerPriceSelection = z.infer<typeof playerPriceSelectionSchema>;
export type PlayerPricePageRequest = z.infer<typeof playerPricePageRequestSchema>;

export const playerTargetPageRequestSchema = z.object({
  basis: playerBasisSchema,
  viewerSeatId: identifierSchema,
  query: z.number().int().nonnegative().max(0xffffffff),
  price: playerPriceSelectionSchema.optional(),
  prefix: playerTargetPlanSchema.optional(),
  cursor: z.object({
    picks: z.array(z.array(targetIndex).max(PLAYER_ITEMS)).max(PLAYER_ITEMS),
    slot: targetIndex,
    next: targetIndex,
    triedEnd: z.boolean(),
  }).strict().nullable(),
}).strict();
export const playerTargetPageSchema = playerTargetPageRequestSchema.extend({
  plans: z.array(playerTargetPlanSchema).max(PLAYER_ITEMS),
});
export type PlayerTargetPageRequest = z.infer<typeof playerTargetPageRequestSchema>;
export type PlayerTargetPage = z.infer<typeof playerTargetPageSchema>;

export const playerCastSlotOfferSchema = z.strictObject({
  minimum: z.number().int().min(0).max(PLAYER_ITEMS).optional(),
  maximum: z.number().int().min(9).max(PLAYER_ITEMS).optional(),
  group: z.number().int().min(0).max(255).optional(),
  division: z.strictObject({
    total: divisionAmountSchema.refine(n => BigInt(n) > 0n),
    maximum: z.number().int().positive().max(65535),
    requireOneOf: z.array(playerTargetSchema).min(1).max(PLAYER_ITEMS)
      .refine(xs => uniquePlayerValues(xs, playerTargetKey)).optional(),
  }).refine(d => BigInt(d.maximum) <= BigInt(d.total)).optional(),
  requireEachOf: z.array(z.array(playerTargetSchema).min(1).max(PLAYER_ITEMS)
    .refine(xs => uniquePlayerValues(xs, playerTargetKey))).min(1).max(PLAYER_ITEMS).optional(),
  tuples: z.array(z.array(playerTargetSchema).min(1).max(PLAYER_ITEMS)).max(PLAYER_ITEMS).optional(),
  secondTargetMasks: z.array(z.array(z.number().int().min(0).max(0xffffffff))
    .min(1).max(Math.ceil(PLAYER_ITEMS / 32))).min(1).max(PLAYER_ITEMS).optional(),
  thirdTargetMasks: z.array(z.number().int().min(0).max(0xffffffff))
    .min(1).max(PLAYER_ITEMS * Math.ceil(PLAYER_ITEMS / 32)).optional(),
  distinctSlots: z.literal(true).optional(),
  ask: playerDisplayTextSchema(128).refine((v) => v.length > 0),
  targets: z.array(playerTargetSchema).min(1).max(PLAYER_ITEMS),
}).refine(slot => slot.maximum === undefined
  ? (slot.minimum ?? 0) <= 8
  : slot.group === 0 && slot.minimum !== undefined && slot.minimum <= slot.maximum &&
    slot.maximum <= slot.targets.length && !slot.tuples?.length && !slot.division &&
    slot.targets.every(t => t.kind === "object") && uniquePlayerValues(slot.targets, playerTargetKey));

function validCompactGroup(offer: {
  slots?: readonly PlayerCastSlotOffer[] | undefined;
  useSlotTargets?: boolean | undefined;
  targetPlans?: readonly unknown[] | undefined;
  targets?: readonly unknown[] | undefined;
  modes?: readonly unknown[] | undefined;
  modeSlots?: readonly unknown[] | undefined;
}) {
  if (offer.slots?.some(s => s.thirdTargetMasks) &&
      (offer.slots.length !== 3 || !offer.slots[0]?.secondTargetMasks ||
       !offer.slots[0]?.thirdTargetMasks || offer.slots[1]?.secondTargetMasks ||
       offer.slots.slice(1).some(s => s.thirdTargetMasks))) return false;
  if (offer.slots?.some(s => s.distinctSlots)) {
    const first = offer.slots[0]!;
    return !!first.distinctSlots && !!offer.useSlotTargets && !offer.targetPlans && !offer.targets &&
      !offer.modes && !offer.modeSlots && offer.slots.length >= 3 &&
      new Set(offer.slots.flatMap(slot => slot.targets.map(playerTargetKey))).size >= offer.slots.length &&
      offer.slots.every((slot, i) =>
        (i === 0 || (!slot.distinctSlots && !slot.requireEachOf)) && slot.group === i &&
        slot.minimum === undefined && slot.maximum === undefined && !slot.tuples?.length &&
        !slot.secondTargetMasks && !slot.division && uniquePlayerValues(slot.targets, playerTargetKey));
  }
  if (offer.slots?.some(s => s.secondTargetMasks)) {
    if (offer.slots.length < 2 || offer.slots.at(-1)?.secondTargetMasks ||
        !offer.useSlotTargets || offer.targetPlans || offer.targets || offer.modes || offer.modeSlots ||
        offer.slots.some((slot, i) =>
          slot.group !== i || slot.minimum !== undefined || slot.maximum !== undefined ||
          slot.division || slot.tuples?.length || slot.requireEachOf ||
          !uniquePlayerValues(slot.targets, playerTargetKey))) return false;
    let budget = PLAYER_ITEMS * Math.ceil(PLAYER_ITEMS / 32);
    for (let k = 0; k + 1 < offer.slots.length; k++) {
      const first = offer.slots[k]!;
      const masks = first.secondTargetMasks;
      const n = offer.slots[k+1]!.targets.length;
      const width = Math.ceil(n / 32);
      const covered = new Uint32Array(width);
      const third = k === 1 && offer.slots[0]!.thirdTargetMasks;
      if (third) {
        const starts = offer.slots[0]!.secondTargetMasks!;
        const count = first.targets.length;
        if (third.length !== starts.length * count * width || third.length > budget) return false;
        for (let i = 0; i < starts.length; i++) for (let j = 0; j < count; j++) {
          const enabled = !!(starts[i]![j >>> 5]! & (1 << (j & 31)));
          let any = 0;
          for (let w = 0; w < width; w++) {
            const word = third[(i * count + j) * width + w]!;
            covered[w] = covered[w]! | word;
            any |= word;
          }
          if (!!any !== enabled) return false;
        }
      } else {
        if (!masks || masks.length !== first.targets.length) return false;
        budget -= width * masks.length;
        if (budget < 0) return false;
        for (const row of masks) {
          if (row.length !== width || !row.some(Boolean)) return false;
          row.forEach((word, i) => { covered[i] = covered[i]! | word; });
        }
      }
      if (!covered.every((word, i) => word === (0xffffffff >>> Math.max(0, (i + 1) * 32 - n)))) return false;
    }
    return true;
  }
  return !offer.slots?.some(slot => slot.maximum !== undefined) ||
    (offer.slots.length === 1 && !offer.useSlotTargets && !offer.targetPlans && !offer.targets &&
      !offer.modes && !offer.modeSlots);
}
export const playerCastXOfferSchema = z.strictObject({
  slots: z.array(playerCastSlotOfferSchema).min(1).max(PLAYER_ITEMS).optional(),
  targetQuery: z.number().int().nonnegative().max(0xffffffff).optional(),
  targetPlans: playerTargetPlansSchema,
  useSlotTargets: z.boolean().optional(),
  hybridChoices: z.array(z.enum(["first", "second", "third"])).max(PLAYER_ITEMS).optional(),
  x: z.number().int().min(0).max(1_000_000),
  cost: playerDisplayTextSchema(256).default(""),
  taps: z.array(playerManaTapSchema).max(PLAYER_ITEMS).optional(),
  paySources: z
    .array(playerHandleSchema)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x))
    .optional(),
  payment: playerPaymentSchema.optional(),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
}).refine(validCompactGroup).refine(x => !x.slots || (!x.targets && !x.targetPlans));
export const playerCastCostOptionSchema = z.strictObject({
  modeSlots: z.array(z.tuple([z.number().int().min(0).max(7), z.boolean()])).min(1).max(8).optional(),
  targetQuery: z.number().int().nonnegative().max(0xffffffff).optional(),
  targetPlans: playerTargetPlansSchema,
  giftRecipientSeatId: identifierSchema.optional(),
  intent: playerCastIntentSchema.optional(),
  additional: playerAdditionalCostsSchema.optional(),
  x: z.number().int().nonnegative().max(0xffffffff).optional(),
  face: playerCastFaceSchema.optional(),
  adventure: z.boolean().optional(),
  useAlternative: z.boolean().optional(),
  hybridChoices: z.array(z.enum(["first", "second", "third"])).max(PLAYER_ITEMS).optional(),
  candidates: z.array(playerHandleSchema).max(PLAYER_ITEMS)
    .refine(xs => uniquePlayerValues(xs, x => x)).optional(),
  id: playerDisplayTextSchema(128).refine((v) => v.length > 0),
  label: playerDisplayTextSchema(256).refine((v) => v.length > 0),
  cost: playerDisplayTextSchema(256).default(""),
  taps: z.array(playerManaTapSchema).max(PLAYER_ITEMS).optional(),
  paySources: z
    .array(playerHandleSchema)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x))
    .optional(),
  payment: playerPaymentSchema.optional(),
  resources: z.array(playerCastResourceSchema).max(PLAYER_ITEMS).optional(),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
  slots: z.array(playerCastSlotOfferSchema).min(1).max(PLAYER_ITEMS).optional(),
  useSlotTargets: z.boolean().optional(),
}).refine(validCompactGroup).refine(option => !option.modeSlots || (
  !option.targets && !option.useSlotTargets &&
  option.modeSlots.every(([mode], i, modes) => !i || modes[i - 1]![0] <= mode) &&
  option.modeSlots.filter(([, targeted]) => targeted).length === (option.slots?.length ?? 0)
));
export const playerPricePageSchema = z.strictObject({
  basis: playerBasisSchema,
  viewerSeatId: identifierSchema,
  source: playerHandleSchema,
  from: playerPricePositionSchema.nullable(),
  options: z.array(playerCastCostOptionSchema).max(PLAYER_ITEMS)
    .refine(rows => uniquePlayerValues(rows, option => option.id)),
  cursor: playerPricePositionSchema.nullable(),
});
export type PlayerPricePage = z.infer<typeof playerPricePageSchema>;
export const playerCastOfferSchema = z.strictObject({
  hasMorePrices: z.literal(true).optional(),
  xResources: z.array(playerCastResourceSchema).min(1).max(PLAYER_ITEMS).optional(),
  targetQuery: z.number().int().nonnegative().max(0xffffffff).optional(),
  targetPlans: playerTargetPlansSchema,
  hybridChoices: z.array(z.enum(["first", "second", "third"])).max(PLAYER_ITEMS).optional(),
  source: playerHandleSchema,
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
  slots: z.array(playerCastSlotOfferSchema).min(1).max(PLAYER_ITEMS).optional(),
  useSlotTargets: z.boolean().optional(),
  modes: z.array(playerCastModeOfferSchema).max(16).optional(),
  choose: z.number().int().min(1).max(8).optional(),
  kickerOptions: z.array(playerCastKickerOfferSchema).min(1).max(PLAYER_ITEMS)
    .refine(rows => uniquePlayerValues(rows, k => JSON.stringify([k.index, k.secondIndex, k.times]))).optional(),
  xChoices: z.array(playerCastXOfferSchema).max(PLAYER_ITEMS).optional(),
  costOptions: z.array(playerCastCostOptionSchema).min(1).max(PLAYER_ITEMS).optional(),
  resources: z.array(playerCastResourceSchema).max(PLAYER_ITEMS).optional(),
  cost: playerDisplayTextSchema(256).default(""),
  paySources: z
    .array(playerHandleSchema)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x))
    .optional(),
  taps: z.array(playerManaTapSchema).max(PLAYER_ITEMS).optional(),
  payment: playerPaymentSchema.optional(),
}).refine(validCompactGroup);
export type PlayerCastSlotOffer = z.infer<typeof playerCastSlotOfferSchema>;
export type PlayerCastCostOption = z.infer<typeof playerCastCostOptionSchema>;
export type PlayerCastKickerOffer = z.infer<typeof playerCastKickerOfferSchema>;
export type PlayerCastXOffer = z.infer<typeof playerCastXOfferSchema>;
export type PlayerCastOffer = z.infer<typeof playerCastOfferSchema>;
const abilityOracleText = playerDisplayTextSchema(8192).refine((v) => v.length > 0).optional();
export const playerCounterSchema = z.strictObject({
  name: playerDisplayTextSchema(128).refine((v) => v.length > 0),
  count: rulesCountSchema,
});
const objectCostStepsSchema = z.array(z.strictObject({
  kind: z.enum(["reveal", "sacrifice", "discard", "return", "exile", "tap", "untap"]),
  count: z.number().int().min(1).max(PLAYER_ITEMS),
  candidates: z.array(playerHandleSchema).min(1).max(PLAYER_ITEMS),
})).min(1).max(PLAYER_ITEMS).optional();
export const playerAbilityViewSchema = z.strictObject({
  oracleText: abilityOracleText,
  input: z.strictObject({
    zones: z.array(playerZoneKindSchema).max(2).refine((zones) => new Set(zones).size === zones.length),
    tapsSource: z.boolean(),
    chosenX: z.boolean(),
    loyaltyX: z.boolean(),
    needsTarget: z.boolean(),
    multipleTargets: z.boolean(),
    selectedCost: z.boolean(),
  }).optional(),
  canActivate: z.boolean().optional(),
  objectCostSteps: objectCostStepsSchema,
  objectCostOnTarget: z.literal(true).optional(),
  powerCost: z.strictObject({
    minimum: rulesCountSchema,
    contributors: z.array(z.strictObject({
      source: playerHandleSchema,
      power: rulesIntegerSchema.nullable(),
      alternative: playerCounterSchema.nullable(),
    }).refine(row => row.power !== null || row.alternative !== null))
      .max(PLAYER_ITEMS).refine(rows => uniquePlayerValues(rows, row => row.source)),
  }).optional(),
  activation: playerCastOfferSchema.optional(),
  manaColor: playerManaColorSchema.optional(),
  castMana: z.array(z.strictObject({
    chosenColor: playerManaColorSchema.optional(),
    produces: z.array(z.strictObject({ color: playerManaColorSchema, amount: rulesCountSchema })).min(1).max(6),
  })).max(PLAYER_ITEMS).optional(),
  powerUpCost: z.strictObject({
    generic: rulesCountSchema,
    required: z.array(playerManaSpendSchema).max(6).refine((rows) =>
      uniquePlayerValues(rows, (row) => row.color) && rows.every((row) => BigInt(row.amount) > 0n)),
  }).optional(),
  exhausted: z.boolean().optional(),
  stableKey: z.string().regex(/^ab\.[0-9a-f]{16}$/).optional(),
  handle: playerHandleSchema,
  kind: playerAbilityKindSchema,
  label: playerDisplayTextSchema(1024).refine((v) => v.length > 0),
}).refine(validAbilityGroup);

function validAbilityGroup(ability: {
  activation?: PlayerCastOffer | undefined;
  objectCostSteps?: readonly unknown[] | undefined;
  objectCostOnTarget?: boolean | undefined;
}) {
  const offer = ability.activation;
  if (ability.objectCostOnTarget && !offer?.slots) return false;
  if (offer?.slots) {
    const [slot] = offer.slots;
    if (!slot || offer.targets || offer.targetPlans || offer.useSlotTargets || offer.xChoices ||
        !validCompactGroup(offer) ||
        offer.slots.some((row, i) => row.group !== 0 || row.division || row.tuples?.length ||
          row.secondTargetMasks || row.thirdTargetMasks || row.distinctSlots ||
          (i !== 0 && row.minimum !== undefined) || row.targets.length !== slot.targets.length ||
          !uniquePlayerValues(row.targets, playerTargetKey) ||
          row.targets.some((t, j) => playerTargetKey(t) !== playerTargetKey(slot.targets[j]!)))) return false;
    const maximum = slot.maximum ?? offer.slots.length;
    if (ability.objectCostSteps
      ? offer.slots.length !== 1 || slot.minimum !== 0 || slot.maximum !== undefined || slot.requireEachOf?.length
      : (slot.minimum ?? maximum) > maximum || maximum > slot.targets.length) return false;
  }
  return true;
}

export const playerKeywordSchema = z.enum([
  ...playerStaticManaKeywordSchema.options,
  "exalted",
  "poisonous",
  "toxic",
  "echo",
  "cumulative-upkeep",
  "fading",
  "vanishing",
  "mentor",
  "evolve",
  "backup",
  "extort",
  "increment",
  "mobilize",
  "power-up",
  "ingest",
  "annihilator",
  "modular",
  "soulshift",
  "graft",
  "persist",
  "undying",
  "afterlife",
  "fabricate",
  "afflict",
  "dethrone",
  "melee",
  "double-team",
  "renown",
  "training",
  "prowess",
  "battle-cry",
  "bushido",
  "flanking",
  "frenzy",
  "rampage",
  "protection-from-creature-subtype",
  "escape",
  "foretell",
  "hexproof-from",
  "myriad",
  "undaunted",
  "sunburst",
  "bloodthirst",
  "any-protection",
  "any-landwalk",
]);
export const playerPhaseSchema = z.enum([
  "beginning",
  "precombat-main",
  "combat",
  "postcombat-main",
  "ending",
]);
export const playerStepSchema = z.enum([
  "untap",
  "upkeep",
  "draw",
  "precombat-main",
  "beginning-combat",
  "declare-attackers",
  "declare-blockers",
  "combat-damage",
  "end-combat",
  "postcombat-main",
  "end",
  "cleanup",
]);
const counters = z
  .array(playerCounterSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, (x) => x.name));
const handles = z
  .array(playerHandleSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, (x) => x));
export const playerCharacteristicsSchema = z.strictObject({
  name: playerDisplayTextSchema(256).refine((v) => v.length > 0),
  typeLine: playerDisplayTextSchema(1024),
  rulesText: playerDisplayTextSchema(8192),
  manaCost: playerDisplayTextSchema(256).nullable(),
  printedPower: playerDisplayTextSchema(128).nullable(),
  printedToughness: playerDisplayTextSchema(128).nullable(),
  printedLoyalty: playerDisplayTextSchema(128).nullable(),
  printedDefense: playerDisplayTextSchema(128).optional(),
});
export const playerObjectIdentitySchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("known"),
    definitionId: identifierSchema.nullable(),
    printingId: identifierSchema.nullable(),
    customCardRevisionId: identifierSchema.optional(),
    characteristics: playerCharacteristicsSchema,
    currentNames: z
      .array(playerEnglishLabelSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x))
      // Root ObjectNames is a BTreeSet ordered by Unicode scalar values.
      .transform((xs) =>
        xs.toSorted((a, b) => {
          const left = [...a];
          const right = [...b];
          for (let i = 0; i < Math.min(left.length, right.length); i++) {
            const x = left[i]?.codePointAt(0) ?? 0;
            const y = right[i]?.codePointAt(0) ?? 0;
            if (x !== y) return x - y;
          }
          return left.length - right.length;
        }),
      ),
  }).refine((id) => !(id.definitionId !== null && id.customCardRevisionId !== undefined)),
  z.strictObject({ kind: z.literal("concealed") }),
]);
// Live projections include all engine artifact and enchantment subtypes.
const playerArtifactTypes = [
  "Attraction",
  "Blood",
  "Bobblehead",
  "Book",
  "Clue",
  "Communicator",
  "Contraption",
  "Equipment",
  "Food",
  "Fortification",
  "Gold",
  "Heartwood",
  "Incubator",
  "Infinity",
  "Junk",
  "Lander",
  "Map",
  "Mutagen",
  "Powerstone",
  "Shard",
  "Spacecraft",
  "Stone",
  "Treasure",
  "Vehicle",
  "Vibranium",
] as const;
const playerEnchantmentTypes = [...ENCHANTMENT_SUBTYPES, "Aura", "Plan"] as const;
export const playerPublicPropertiesSchema = z.strictObject({
  cardTypes: z
    .array(z.union([playerCardTypeSchema, z.enum(["plane", "phenomenon", "scheme"])]))
    .max(8)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  supertypes: z
    .array(playerSupertypeSchema)
    .max(5)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  landTypes: z
    .array(playerLandTypeSchema)
    .max(17)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  artifactTypes: z.array(z.enum(playerArtifactTypes)).max(playerArtifactTypes.length).refine((xs) => uniquePlayerValues(xs, (x) => x)).optional(),
  spellTypes: z.array(z.enum(SPELL_SUBTYPES)).max(SPELL_SUBTYPES.length).refine(xs=>new Set(xs).size===xs.length).optional(),
  enchantmentTypes: z.array(z.enum(playerEnchantmentTypes)).max(playerEnchantmentTypes.length).refine((xs) => uniquePlayerValues(xs, (x) => x)).optional(),
  planeswalkerTypes: z.array(z.enum(PLANESWALKER_SUBTYPES))
    .max(PLANESWALKER_SUBTYPES.length).refine((xs) => uniquePlayerValues(xs, (x) => x)).optional(),
  creatureTypes: z
    .array(playerEnglishLabelSchema)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  chosenCreatureType: playerEnglishLabelSchema.optional(),
  colors: z
    .array(playerManaColorSchema)
    .max(5)
    .refine(
      (xs) => uniquePlayerValues(xs, (x) => x) && !xs.includes("colourless"),
    ),
  renowned: z.boolean().optional(),
  abilitiesRemoved: z.boolean().optional(),
  keywords: z
    .array(playerKeywordSchema)
    .max(playerKeywordSchema.options.length)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  removedKeywords: z
    .array(playerKeywordSchema)
    .max(playerKeywordSchema.options.length)
    .refine((xs) => uniquePlayerValues(xs, (x) => x))
    .optional(),
  power: rulesIntegerSchema.nullable(),
  toughness: rulesIntegerSchema.nullable(),
  basePower: rulesIntegerSchema.optional(),
  baseToughness: rulesIntegerSchema.optional(),
}).refine((value) => (!value.artifactTypes?.length || value.cardTypes.includes("artifact")) && (!value.spellTypes?.length || value.cardTypes.includes("instant") || value.cardTypes.includes("sorcery")) && (!value.planeswalkerTypes?.length || value.cardTypes.includes("planeswalker") || value.cardTypes.includes("emblem")) && (!value.enchantmentTypes?.length || value.cardTypes.includes("enchantment")) && ((value.basePower === undefined) === (value.baseToughness === undefined)) && (value.basePower === undefined || (value.power !== null && value.toughness !== null)));
export const playerVisibleSubjectSchema = z.union([
  playerObjectTargetSchema,
  playerSeatTargetSchema,
]);
const commanderDamageSchema = z.strictObject({
  lossThreshold: rulesCountSchema.refine(v => BigInt(v) > 0n).optional(),
  seatId: identifierSchema,
  amount: rulesCountSchema.refine((v) => BigInt(v) > 0n),
});
export const playerObjectSchema = z.strictObject({
  ringBearer: z.boolean().optional(),
  goaded: z.boolean().optional(),
  spaceSector: z.number().int().min(0).max(2).optional(),
  commander: z.strictObject({
    commandZoneCasts: rulesCountSchema,
    combatDamage: z.array(commanderDamageSchema).max(PLAYER_ITEMS).refine((rows)=>uniquePlayerValues(rows,row=>row.seatId)),
  }).optional(),
  handle: playerHandleSchema,
  zone: playerHandleSchema,
  ownerSeatId: identifierSchema,
  controllerSeatId: identifierSchema.nullable(),
  protectorSeatId: identifierSchema.optional(),
  revealedCompanion: z.boolean().optional(),
  timesMutated: rulesCountSchema.refine((count) => BigInt(count) > 0n).optional(),
  identity: playerObjectIdentitySchema,
  publicProperties: playerPublicPropertiesSchema.nullable(),
  tapped: z.boolean(),
  counters,
  abilities: z
    .array(playerAbilityViewSchema)
    .max(PLAYER_ITEMS)
    .refine(
      (xs) =>
        uniquePlayerValues(xs, (x) => x.handle) &&
        uniquePlayerValues(
          xs.flatMap((x) => (x.stableKey ? [x.stableKey] : [])),
          (key) => key,
        ),
    ),
  damageMarked: rulesCountSchema,
  attachedTo: playerVisibleSubjectSchema.nullable(),
  saddled: z.boolean().optional(),
  bestowed: z.boolean().optional(),
  plottedOnTurn: rulesCountSchema.optional(),
  mayPlayFromExile: z.boolean().optional(),
  mayCastFreeFromExile:z.boolean().optional(),
  freeExileTypes:z.array(playerCardTypeSchema.exclude(["land"])).max(8).refine(types=>new Set(types).size===types.length).optional(),
  mayPlayFromLibrary: z.boolean().optional(),
  exileMana: z.enum(["any-color","any-type"]).optional(),
  warpedOnTurn: rulesCountSchema.optional(),
  adventureFace: playerCharacteristicsSchema.optional(),
  splitFaces:z.tuple([playerCharacteristicsSchema,playerCharacteristicsSchema]).optional(),
  transformFace: z.strictObject({backFaceUp:z.boolean(), opposite:playerCharacteristicsSchema}).optional(),
  faceDown: z.enum(["morph","disguise","manifest","cloak","forest"]).optional(),
  exiledFaceDown: z.boolean().optional(),
  faceDownOrder: rulesCountSchema.refine((n) => BigInt(n) > 0n).optional(),
  faceUpOptions: z.array(z.strictObject({
    ability:z.number().int().min(0).max(65535), generic:rulesCountSchema,
    xCount: z.number().int().min(1).max(255).optional(),
    required:z.array(playerManaSpendSchema).max(6).refine((cost) => uniquePlayerValues(cost, (item) => item.color) && cost.every((item) => BigInt(item.amount) > 0n)),
  })).max(PLAYER_ITEMS).refine((offers) => uniquePlayerValues(offers, (item) => String(item.ability))).optional(),
  foretoldOnTurn: rulesCountSchema.optional(),
});
const zoneCommon = {
  handle: playerHandleSchema,
  zoneType: playerZoneKindSchema,
  ownerSeatId: identifierSchema.nullable(),
};
export const playerZoneSchema = z.discriminatedUnion("visibility", [
  z.strictObject({
    ...zoneCommon,
    visibility: z.literal("hidden"),
    hiddenCount: rulesCountSchema,
  }),
  z.strictObject({
    ...zoneCommon,
    visibility: z.literal("visible"),
    objects: handles,
    orderKnown: z.boolean(),
  }),
  z.strictObject({
    ...zoneCommon,
    visibility: z.literal("mixed"),
    objects: handles.refine((xs) => xs.length > 0),
    hiddenCount: rulesCountSchema.refine((v) => BigInt(v) > 0n),
    orderKnown: z.boolean(),
  }),
]);
export const playerManaLotSchema = z.strictObject({
  id: z.number().int().positive(),
  color: playerManaColorSchema,
  effect: playerManaLotEffectSchema,
  amount: rulesCountSchema.refine((value) => value !== "0"),
});
export const playerSeatViewSchema = z.strictObject({
  sharedTeamLife: z.boolean().optional(),
  otherCommanderDamage: z.array(commanderDamageSchema).max(PLAYER_ITEMS).optional(),
  phasedOut: z.array(z.strictObject({names:z.array(playerDisplayTextSchema(256).refine(name=>name.length>0)).max(PLAYER_ITEMS),
    faceDown:z.boolean(),tapped:z.boolean(),phaseInSeatId:identifierSchema,loyalty:rulesCountSchema.nullable()}).refine(p=>!p.faceDown || p.names.length===0)).max(PLAYER_ITEMS).optional(),
  emblems: z.array(z.discriminatedUnion("kind", [z.strictObject({ kind: z.literal("prevent-all-but-one") }), z.strictObject({ kind: z.literal("loyalty-any-turn") }), z.strictObject({ kind: z.literal("return-fallen-artifacts") }), z.strictObject({ kind: z.literal("unlimited-hand-with-graveyard-return") }), z.strictObject({ kind: z.literal("sacrifice-creature-gain-life-draw") }), z.strictObject({
    kind: z.literal("upkeep-damage"),
    amount: rulesIntegerSchema.refine((value) => BigInt(value) > 0n),
  }), z.strictObject({
    kind: z.literal("spellcast-damage"),
    amount: rulesIntegerSchema.refine((value) => BigInt(value) > 0n),
    noncreature_only: z.boolean(),
  }), z.strictObject({
    kind: z.literal("controlled-creature-bonus"),
    power: rulesIntegerSchema,
    toughness: rulesIntegerSchema,
    keywords: z.array(playerKeywordSchema).max(playerKeywordSchema.options.length).refine((xs) => uniquePlayerValues(xs, (x) => x)),
  }), z.strictObject({
    kind: z.literal("authored"),
    label: playerDisplayTextSchema(512).refine((v) => v.length > 0),
  })])).max(PLAYER_ITEMS).optional(),
  monarch: z.boolean().optional(),
  cityBlessing: z.boolean().optional(),
  speed:z.number().int().min(0).max(4).optional(),
  searchReveal: playerCharacteristicsSchema.optional(),
  searchReveals: z.array(playerCharacteristicsSchema).max(PLAYER_ITEMS).optional(),
  cascadeReveals:z.array(playerCharacteristicsSchema).optional(),
  faceDownReveals: z.array(playerCharacteristicsSchema).max(PLAYER_ITEMS).optional(),
  seatId: identifierSchema,
  teamId: z.number().int().min(0).max(15).optional(),
  teamPosition: z.number().int().min(0).max(5).optional(),
  emperorPosition: z.number().int().min(0).max(5).optional(),
  kingdomsRole: z.enum(["king", "knight", "bandit", "assassin", "usurper"]).optional(),
  kingdomsRevealed: z.boolean().optional(),
  life: rulesIntegerSchema,
  poison: rulesCountSchema,
  counters,
  manaPool: z
    .array(playerManaSpendSchema)
    .max(6)
    .refine((xs) => uniquePlayerValues(xs, (x) => x.color)),
  restrictedMana: z.array(playerRestrictedManaSpendSchema).max(PLAYER_ITEMS).optional(),
  manaLots: z.array(playerManaLotSchema).max(PLAYER_ITEMS).optional(),
  handCount: rulesCountSchema,
  libraryCount: rulesCountSchema,
  eliminated: z.boolean(),
}).refine((seat) => uniquePlayerValues(seat.restrictedMana ?? [], restrictedManaKey)
  && (seat.restrictedMana ?? []).every((item) => BigInt(item.amount) <= BigInt(seat.manaPool.find((pool) => pool.color === item.color)?.amount ?? "0"))
  && seat.manaPool.every((pool) => (seat.restrictedMana ?? []).filter((item) => item.color === pool.color).reduce((sum, item) => sum + BigInt(item.amount), 0n) <= BigInt(pool.amount)));
export const playerTurnSchema = z.strictObject({
  dayNight: z.enum(["day","night"]).optional(),
  number: rulesCountSchema.refine((v) => BigInt(v) > 0n),
  activeSeatIds: z
    .array(identifierSchema)
    .max(6)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  prioritySeatIds: z
    .array(identifierSchema)
    .max(6)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  phase: playerPhaseSchema,
  step: playerStepSchema,
});
export const playerStackEntrySchema = z.strictObject({
  newest: z.boolean().optional(),
  awaitingPayment: z.boolean().optional(),
  oracleText: abilityOracleText,
  handle: playerHandleSchema,
  controllerSeatId: identifierSchema,
  sourceObject: playerHandleSchema.nullable(),
  label: playerDisplayTextSchema(1024).refine((v) => v.length > 0),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS),
  // Count bound occurrences without a current permitted reference, not illegal
  // targets. Current visible targets retain their original order and duplicates.
  unavailableTargets: rulesCountSchema,
  chosenX: rulesCountSchema.optional(),
  modes: z.array(z.number().int().min(0).max(255)).max(255).optional(),
  copyOf: playerHandleSchema.optional(),
  visibleContributors: z.array(playerHandleSchema).max(PLAYER_ITEMS).optional(),
});
export const playerCombatSchema = z.strictObject({
  attackers: z
    .array(
      z.strictObject({
        attacker: playerHandleSchema,
        defender: playerVisibleSubjectSchema,
      }),
    )
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x.attacker))
    .optional(),
  blockers: z
    .array(
      z.strictObject({
        blocker: playerHandleSchema,
        attackers: z
          .array(playerHandleSchema)
          .max(PLAYER_ITEMS)
          .refine((xs) => uniquePlayerValues(xs, (x) => x)),
      }),
    )
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x.blocker))
    .optional(),
});
export type PlayerCombat = z.infer<typeof playerCombatSchema>;
export const playerActionOfferSchema = z.strictObject({
    action: offeredActionSchema,
    quoteManaOutput: z.literal(true).optional(),
    manaInputs: z.array(z.strictObject({
      color: playerManaColorSchema,
      minimum: rulesCountSchema,
      maximum: rulesCountSchema,
      unrestricted: rulesCountSchema,
      restricted: z.array(playerRestrictedManaSpendSchema).max(PLAYER_ITEMS),
    })).min(1).max(6).optional(),
    manaBundle: z.strictObject({
      colors: z.array(playerManaColorSchema).min(1).max(6),
      minimum: rulesCountSchema,
      maximum: rulesCountSchema,
    }).optional(),
    objectCandidates: z.array(playerHandleSchema).min(1).max(PLAYER_ITEMS).optional(),
    objectCostSteps: objectCostStepsSchema,
    sacrificeToTurnUp: z.boolean().optional(),
    taps: z.array(playerManaTapSchema).max(PLAYER_ITEMS).optional(),
  }).refine(({ action, manaBundle, manaInputs, objectCandidates, quoteManaOutput }) => {
    if (quoteManaOutput) {
      if (action.kind === "activate-hybrid-mana" || action.kind === "activate-mana-with-payment") {
        if (!manaInputs) return false;
      } else if (action.kind === "activate-mana-with-cost-objects") {
        if (!manaInputs && !objectCandidates) return false;
      } else {
        return false;
      }
    }
    if (manaInputs) {
      if ((action.kind !== "activate-hybrid-mana" && action.kind !== "activate-mana-with-payment" &&
          action.kind !== "activate-mana-with-cost-objects") || !action.payment) return false;
      const { spend } = action.payment;
      if (!uniquePlayerValues(manaInputs, row => row.color) ||
          spend.some(row => !manaInputs.some(input => input.color === row.color))) return false;
      for (const input of manaInputs) {
        const min = BigInt(input.minimum);
        const max = BigInt(input.maximum);
        const free = BigInt(input.unrestricted);
        const amount = BigInt(spend.find(row => row.color === input.color)?.amount ?? "0");
        if (max <= 0n || amount < min || amount > max || free > max) return false;
        let genericCapable = free;
        let coloredOnly = 0n;
        for (const row of input.restricted) {
          const lot = BigInt(row.amount);
          const noGeneric = Boolean(row.predicate?.disallowGeneric ||
            row.additionalRestriction?.predicate?.disallowGeneric);
          if (row.color !== input.color || lot <= 0n || lot > (noGeneric ? min : max)) return false;
          if (noGeneric) coloredOnly += lot;
          else genericCapable += lot;
        }
        const capacity = genericCapable + (coloredOnly < min ? coloredOnly : min);
        if (max > capacity) return false;
      }
    }
    if (manaBundle) {
      const output = action.kind === "activate-mana-with-bundle" || action.kind === "activate-hybrid-mana"
        ? action.bundle
        : action.kind === "activate-mana-with-cost-objects" ? action.bundle : undefined;
      if (!output) return false;
      const { spend } = output;
      if (!uniquePlayerValues(manaBundle.colors, color => color) ||
          !uniquePlayerValues(spend, row => row.color) ||
          spend.some(row => !manaBundle.colors.includes(row.color) || BigInt(row.amount) <= 0n)) return false;
      const sum = spend.reduce((n, row) => n + BigInt(row.amount), 0n);
      if (sum < BigInt(manaBundle.minimum) || sum > BigInt(manaBundle.maximum)) return false;
    }
    return true;
  });

export const playerManaQuoteRequestSchema = z.strictObject({
  viewerSeatId: identifierSchema,
  command: playerCommandSchema.refine(({ action }) =>
    action.kind === "activate-mana-with-payment" ||
    (action.kind === "activate-mana-with-cost-objects" && action.bundle === undefined)),
});
export type PlayerManaQuoteRequest = z.infer<typeof playerManaQuoteRequestSchema>;
export const playerManaQuoteSchema = z.strictObject({
  basis: playerBasisSchema,
  viewerSeatId: identifierSchema,
  requestId: identifierSchema,
  offer: playerActionOfferSchema.refine(({action, quoteManaOutput, manaInputs, manaBundle,
      objectCandidates, objectCostSteps, taps, sacrificeToTurnUp}) =>
    !quoteManaOutput && !manaInputs && !objectCandidates && !objectCostSteps && !taps?.length &&
    !sacrificeToTurnUp && (action.kind === "activate-mana-with-cost-objects"
      ? Boolean(manaBundle) === Boolean(action.bundle)
      : manaBundle ? action.kind === "activate-hybrid-mana" : action.kind === "activate-mana-with-payment")),
});
export type PlayerManaQuote = z.infer<typeof playerManaQuoteSchema>;

type Payment = z.infer<typeof playerPaymentSchema>;
export function sameManaPayment(left: Payment, right: Payment) {
  const canonical = (payment: Payment) =>
    playerPaymentSchema.safeParse({ ...payment, restrictedMana: payment.restrictedMana ?? [] });
  const a = canonical(left), b = canonical(right);
  return a.success && b.success && JSON.stringify(a.data) === JSON.stringify(b.data);
}

export function validPlayerManaQuote(answer: PlayerManaQuote, request: PlayerManaQuoteRequest) {
  const { action, basis, requestId } = request.command;
  const issued = answer.offer.action;
  if (answer.viewerSeatId !== request.viewerSeatId || !samePlayerBasis(answer.basis, basis) ||
      answer.requestId !== requestId) return false;
  if (action.kind === "activate-mana-with-cost-objects") {
    return issued.kind === "activate-mana-with-cost-objects" &&
      issued.source === action.source && issued.ability === action.ability &&
      issued.objects.length === action.objects.length &&
      issued.objects.every((h, i) => h === action.objects[i]) &&
      (action.payment === undefined
        ? issued.payment === undefined
        : issued.payment !== undefined && sameManaPayment(issued.payment, action.payment));
  }
  return action.kind === "activate-mana-with-payment" &&
    (issued.kind === "activate-hybrid-mana" || issued.kind === "activate-mana-with-payment") &&
    issued.source === action.source && issued.ability === action.ability &&
    sameManaPayment(issued.payment, action.payment);
}

export const playerSnapshotSchema = z.strictObject({
  basis: playerBasisSchema,
  viewerSeatId: identifierSchema,
  players: z.array(playerSeatViewSchema).min(1).max(6),
  turn: playerTurnSchema.nullable(),
  visibleObjects: z.array(playerObjectSchema).max(PLAYER_ITEMS),
  zones: z.array(playerZoneSchema).max(30),
  stack: z.array(playerStackEntrySchema).max(PLAYER_ITEMS),
  decisions: z.array(playerDecisionSchema).max(PLAYER_ITEMS),
  combat: playerCombatSchema.optional(),
  castOffers: z.array(playerCastOfferSchema).max(PLAYER_ITEMS).optional(),
  actionOffers: z.array(playerActionOfferSchema).max(PLAYER_ITEMS).optional(),
  landPlayOffers: z.array(playerHandleSchema).max(PLAYER_ITEMS).optional(),
  hasPriorityAction: z.boolean().optional(),
  archenemy: z.strictObject({
    sharedLife: z.boolean(),
    seatId: identifierSchema,
    deckSize: z.number().int().nonnegative(),
    current: z.string().min(1).nullable(),
    ongoing: z.array(z.string().min(1)).max(PLAYER_ITEMS),
    departed: z.array(z.string().min(1)).max(PLAYER_ITEMS),
  }).optional(),
  planechase: z.strictObject({
    rollsThisTurn: z.number().int().nonnegative().optional(),
    departed: z.array(z.string().min(1)).optional(),
    nextRollCost: z.number().int().nonnegative(),
    lastRoll: z.enum(["blank", "chaos", "planeswalk"]).nullable(),
    canRoll: z.boolean(),
    deckSize: z.number().int().nonnegative(),
  }).optional(),
  movements: playerMovementBatchSchema.optional(),
  throughEventSequence: amountSchema,
});
export type PlayerSnapshot = z.infer<typeof playerSnapshotSchema>;
/** Success payload of POST /v1/games/{game}/view, inside the standard API envelope. */
export const playerViewSchema = z.strictObject({
  snapshot: playerSnapshotSchema,
});
export type PlayerView = z.infer<typeof playerViewSchema>;
export type PlayerObject = z.infer<typeof playerObjectSchema>;
export type PlayerZone = z.infer<typeof playerZoneSchema>;
export type PlayerTurn = z.infer<typeof playerTurnSchema>;
/** Trusted expected inputs only, not a serializable player claim or source proof. */
export type PlayerProjectionFacts = {
  basis: PlayerBasis;
  viewer: string;
  roster: readonly string[];
  throughSequence: string;
  visibleObjects: readonly string[];
  knownIdentities: readonly string[];
  orderedZones: readonly string[];
  authorizedFullDisclosure: boolean;
  creatureTypeMembers: readonly string[];
  abilityBindings: readonly {
    source: string;
    handle: string;
    kind: z.infer<typeof playerAbilityKindSchema>;
  }[];
};
export function playerTargetIn(
  target: PlayerTarget,
  objects: ReadonlySet<string>,
  stack: ReadonlySet<string>,
  roster: readonly string[],
): boolean {
  switch (target.kind) {
    case "object":
      return objects.has(target.handle);
    case "stack":
      return stack.has(target.handle);
    case "seat":
      return roster.includes(target.seatId);
  }
}
function zoneObjects(zone: PlayerZone): readonly string[] {
  return zone.visibility === "hidden" ? [] : zone.objects;
}
function zoneCount(zone: PlayerZone): bigint {
  return (
    BigInt(zoneObjects(zone).length) +
    (zone.visibility === "visible" ? 0n : BigInt(zone.hiddenCount))
  );
}
const personal = (kind: PlayerZone["zoneType"]): boolean =>
  kind === "hand" || kind === "library" || kind === "graveyard" || kind === "outside-the-game";
function sortedHandles(values: readonly string[]): boolean {
  return values.every((value, index) => {
    const previous = values[index - 1];
    return index === 0 || (previous !== undefined && previous < value);
  });
}
function zoneValid(
  z: PlayerZone,
  roster: readonly string[],
  ordered: ReadonlySet<string>,
): boolean {
  if (
    personal(z.zoneType)
      ? z.ownerSeatId === null || !roster.includes(z.ownerSeatId)
      : z.ownerSeatId !== null
  )
    return false;
  const xs = zoneObjects(z);
  const known = z.visibility !== "hidden" && z.orderKnown;
  return known ? ordered.has(z.handle) : sortedHandles(xs);
}
const stepPhase: Record<
  z.infer<typeof playerStepSchema>,
  z.infer<typeof playerPhaseSchema>
> = {
  untap: "beginning",
  upkeep: "beginning",
  draw: "beginning",
  "precombat-main": "precombat-main",
  "beginning-combat": "combat",
  "declare-attackers": "combat",
  "declare-blockers": "combat",
  "combat-damage": "combat",
  "end-combat": "combat",
  "postcombat-main": "postcombat-main",
  end: "ending",
  cleanup: "ending",
};
export function validPlayerTurn(
  turn: PlayerTurn,
  roster: readonly string[],
): boolean {
  return (
    stepPhase[turn.step] === turn.phase &&
    [...turn.activeSeatIds, ...turn.prioritySeatIds].every((x) =>
      roster.includes(x),
    )
  );
}
function validProjectedMana(seat: PlayerSnapshot["players"][number], facts: PlayerProjectionFacts): boolean {
  const lots = seat.manaLots ?? [];
  if (!uniquePlayerValues(lots, (lot) => String(lot.id)) ||
      lots.some((lot) => !seat.manaPool.some((entry) => entry.color === lot.color)) ||
      seat.manaPool.some((entry) => lots.filter((lot) => lot.color === entry.color)
        .reduce((sum, lot) => sum + BigInt(lot.amount), 0n) > BigInt(entry.amount))) return false;
  const validType = (label?: string) => label === undefined || facts.creatureTypeMembers.includes(label);
  const validRestriction = (
    creatureType: string | undefined,
    predicate: NonNullable<PlayerSnapshot["players"][number]["restrictedMana"]>[number]["predicate"],
  ): boolean => {
    const rider = predicate?.spendRider;
    if (!validType(creatureType) ||
        predicate?.spellClauses?.some((clause) => !validType(clause.creatureType)) ||
        predicate?.abilityClauses?.some((clause) => !validType(clause.sourceCreatureType)) ||
        rider?.spellClauses?.some((clause) => !validType(clause.creatureType))) return false;
    if (rider?.kind.kind !== "grant-keyword") return true;
    const keyword = rider.kind.keyword;
    if (keyword.kind === "protection-from-subtype") return validType(keyword.subtype);
    if (keyword.kind === "hexproof-from" && keyword.quality.kind === "subtype")
      return validType(keyword.quality.subtype);
    if (keyword.kind === "protection-from") {
      const quality = keyword.quality;
      if (quality.kind === "player") return facts.roster.includes(quality.seatId);
      if (quality.kind === "clause" && quality.clause.subtype?.kind === "creature")
        return validType(quality.clause.subtype.subtype);
    }
    return true;
  };
  return (seat.restrictedMana ?? []).every(({ creatureType, predicate, additionalRestriction }) =>
    validRestriction(creatureType, predicate) &&
    (!additionalRestriction || validRestriction(additionalRestriction.creatureType, additionalRestriction.predicate)),
  );
}
/** Validate parsed projected records against independently supplied accepted-state facts. */
export function validPlayerSnapshot(
  v: PlayerSnapshot,
  f: PlayerProjectionFacts,
): boolean {
  if (
    !samePlayerBasis(v.basis, f.basis) ||
    v.viewerSeatId !== f.viewer ||
    v.throughEventSequence !== f.throughSequence ||
    f.roster.length < 1 ||
    f.roster.length > 6 ||
    !uniquePlayerValues(f.roster, (x) => x) ||
    !f.roster.every((x) => identifierSchema.safeParse(x).success) ||
    !f.roster.includes(f.viewer) ||
    v.players.filter((player) => player.monarch).length > 1 ||
    !v.players.every((player) => validProjectedMana(player, f)) ||
    v.players.some((player) => player.kingdomsRevealed
      ? !player.kingdomsRole
      : player.kingdomsRole && player.seatId !== f.viewer) ||
    v.players.length !== f.roster.length ||
    !v.players.every((x, i) => x.seatId === f.roster[i] &&
      (x.otherCommanderDamage ?? []).every(hit => f.roster.includes(hit.seatId)))
  )
    return false;
  if (
    v.zones.length < 3 * f.roster.length + 4 ||
    v.zones.length > 4 * f.roster.length + 6 ||
    !uniquePlayerValues(f.visibleObjects, (x) => x) ||
    !uniquePlayerValues(f.knownIdentities, (x) => x) ||
    !uniquePlayerValues(f.orderedZones, (x) => x)
  )
    return false;
  if (
    f.abilityBindings.length > PLAYER_ITEMS ||
    !uniquePlayerValues(f.abilityBindings, (x) =>
      JSON.stringify([x.source, x.handle]),
    )
  )
    return false;
  const expectedAbilities = new Set(
    f.abilityBindings.map((x) => JSON.stringify([x.source, x.handle, x.kind])),
  );
  const actualAbilities = new Set(
    v.visibleObjects.flatMap((o) =>
      o.abilities.map((x) => JSON.stringify([o.handle, x.handle, x.kind])),
    ),
  );
  if (
    expectedAbilities.size !== actualAbilities.size ||
    ![...expectedAbilities].every((x) => actualAbilities.has(x))
  )
    return false;
  const objects = new Set(v.visibleObjects.map((x) => x.handle)),
    known = new Set(f.knownIdentities),
    ordered = new Set(f.orderedZones),
    stack = new Set(v.stack.map((x) => x.handle)),
    zones = new Map(v.zones.map((x) => [x.handle, x]));
  if (
    objects.size !== v.visibleObjects.length ||
    objects.size !== f.visibleObjects.length ||
    !f.visibleObjects.every((x) => objects.has(x)) ||
    !f.knownIdentities.every((x) => objects.has(x)) ||
    stack.size !== v.stack.length ||
    zones.size !== v.zones.length ||
    !f.orderedZones.every((x) => zones.has(x)) ||
    !sortedHandles(v.visibleObjects.map((x) => x.handle)) ||
    !uniquePlayerValues(v.zones, (x) =>
      JSON.stringify([x.zoneType, x.ownerSeatId]),
    )
  )
    return false;
  for (const seat of f.roster)
    for (const kind of ["library", "hand", "graveyard"])
      if (!v.zones.some((z) => z.zoneType === kind && z.ownerSeatId === seat))
        return false;
  for (const kind of ["battlefield", "stack", "exile", "command"])
    if (!v.zones.some((z) => z.zoneType === kind && z.ownerSeatId === null))
      return false;
  const assigned = new Set<string>();
  for (const zone of v.zones) {
    if (
      !zoneValid(zone, f.roster, ordered) ||
      (f.authorizedFullDisclosure && zone.visibility !== "visible")
    )
      return false;
    for (const handle of zoneObjects(zone)) {
      if (!objects.has(handle) || assigned.has(handle)) return false;
      assigned.add(handle);
    }
  }
  if (assigned.size !== objects.size) return false;
  for (const object of v.visibleObjects) {
    const zone = zones.get(object.zone);
    if (
      !zone ||
      !zoneObjects(zone).includes(object.handle) ||
      (zone.ownerSeatId !== null && zone.ownerSeatId !== object.ownerSeatId) ||
      !f.roster.includes(object.ownerSeatId) ||
      (zone.zoneType !== "battlefield" && (object.ringBearer || object.goaded || object.spaceSector !== undefined || object.timesMutated !== undefined)) ||
      (object.commander !== undefined && !object.commander.combatDamage.every((hit)=>f.roster.includes(hit.seatId))) ||
      (object.protectorSeatId !== undefined && (!f.roster.includes(object.protectorSeatId) || zone.zoneType !== "battlefield" || !object.publicProperties?.cardTypes.includes("battle"))) ||
      (object.controllerSeatId !== null &&
        !f.roster.includes(object.controllerSeatId)) ||
      ((object.freeExileTypes?.length ?? 0) > 0 && object.mayCastFreeFromExile !== true) ||
      ((object.mayPlayFromExile === true || object.mayCastFreeFromExile === true || object.exileMana !== undefined) && zone.zoneType !== "exile") ||
      (object.mayPlayFromLibrary === true && (zone.zoneType !== "library" || zone.visibility === "hidden" || zone.objects[0] !== object.handle)) ||
      (object.warpedOnTurn !== undefined && zone.zoneType !== "exile") ||
      (object.exiledFaceDown === true && zone.zoneType !== "exile") ||
      (object.bestowed && zone.zoneType !== "battlefield" && zone.zoneType !== "stack") ||
      (object.splitFaces !== undefined && !known.has(object.handle)) ||
      (object.adventureFace !== undefined && !known.has(object.handle)) ||
      (object.transformFace !== undefined && (!known.has(object.handle) || (object.transformFace.backFaceUp && zone.zoneType !== "battlefield" && zone.zoneType !== "stack"))) ||
      ((object.faceDownOrder !== undefined) !== (object.faceDown !== undefined || object.foretoldOnTurn !== undefined || object.exiledFaceDown === true)) ||
      (Boolean(object.faceUpOptions?.length) && (object.faceDown === undefined || object.controllerSeatId !== v.viewerSeatId || !known.has(object.handle) || zone.zoneType !== "battlefield")) ||
      (object.publicProperties !== null &&
        !object.publicProperties.creatureTypes.every((x) =>
          f.creatureTypeMembers.includes(x),
        )) ||
      (object.attachedTo !== null &&
        !playerTargetIn(object.attachedTo, objects, stack, f.roster))
    )
      return false;
    if (
      object.identity.kind === "known"
        ? !known.has(object.handle)
        : known.has(object.handle) || f.authorizedFullDisclosure
    )
      return false;
  }
  for (const player of v.players) {
    const counts: readonly [string, string][] = [
      ["hand", player.handCount],
      ["library", player.libraryCount],
    ];
    for (const [kind, count] of counts)
      if (
        !v.zones.some(
          (z) =>
            z.zoneType === kind &&
            z.ownerSeatId === player.seatId &&
            zoneCount(z) === BigInt(count),
        )
      )
        return false;
  }
  if (v.turn !== null && !validPlayerTurn(v.turn, f.roster)) return false;
  for (const entry of v.stack)
    if (
      !f.roster.includes(entry.controllerSeatId) ||
      (entry.copyOf !== undefined && (entry.copyOf === entry.handle || !stack.has(entry.copyOf))) ||
      (entry.visibleContributors?.some((v) => !objects.has(v)) ?? false) ||
      new Set(entry.visibleContributors).size !== (entry.visibleContributors?.length ?? 0) ||
      (entry.sourceObject !== null && !objects.has(entry.sourceObject)) ||
      !entry.targets.every((t) => playerTargetIn(t, objects, stack, f.roster))
    )
      return false;
  if (v.combat !== undefined) {
    if (
      (v.combat.attackers ?? []).some(
        (entry) =>
          !objects.has(entry.attacker) ||
          !playerTargetIn(entry.defender, objects, stack, f.roster),
      ) ||
      (v.combat.blockers ?? []).some(
        (entry) =>
          !objects.has(entry.blocker) ||
          entry.attackers.some((attacker) => !objects.has(attacker)),
      )
    )
      return false;
  }
  if (
    v.landPlayOffers !== undefined &&
    (!uniquePlayerValues(v.landPlayOffers, (handle) => handle) ||
      v.landPlayOffers.some((handle) => !objects.has(handle)))
  )
    return false;
  const validSlots = (slots: readonly PlayerCastSlotOffer[] | undefined, grouped = false) =>
    slots === undefined ||
    slots.every((slot, index) =>
      (!slot.requireEachOf || index === 0) &&
      !(slot.division?.requireOneOf && slots[0]?.requireEachOf) &&
      [slot.division?.requireOneOf, ...(slot.requireEachOf ?? [])].every(row =>
        !row || row.every(t =>
          slots.some(other => other.targets.some(v => playerTargetKey(v) === playerTargetKey(t))))) &&
      (!slot.division || (!slot.tuples?.length && (slots.length === 1 || (grouped &&
        slots.every((other, j) => other.group !== undefined && !other.tuples?.length &&
          (index === j || (!other.division && other.group !== slot.group))))))) &&
      slot.targets.every((t) => playerTargetIn(t, objects, stack, f.roster)) &&
      (!slot.tuples?.length || (index === 0 && slot.tuples.every(row =>
        row.length === slots.length && row.every((t, i) =>
          slots[i]!.targets.some(candidate => playerTargetKey(candidate) === playerTargetKey(t)))))),

    );
  const validTaps = (offer: PlayerCastOffer) => !offer.taps?.length ||
    (offer.taps.length === offer.paySources?.length &&
      offer.taps.every((tap, index) => tap.source === offer.paySources?.[index] &&
        v.visibleObjects.some((obj) => obj.handle === tap.source &&
          obj.abilities.some((ability) => ability.handle === tap.ability && ability.kind === "mana"))));
  for (const obj of v.visibleObjects) {
    for (const ability of obj.abilities) {
      if (ability.canActivate === false && (ability.activation || ability.manaColor)) return false;
      if (ability.canActivate && (ability.exhausted || ability.kind === "triggered" || ability.kind === "continuous")) return false;
      if (ability.manaColor && ability.kind !== "mana") return false;
      if (ability.objectCostSteps && (!ability.canActivate || !ability.activation ||
        !["activated", "activated-untargeted"].includes(ability.kind) ||
        ability.objectCostSteps.reduce((n, step) => n + step.count, 0) > PLAYER_ITEMS ||
        ability.objectCostSteps.some(step => step.count > step.candidates.length ||
          !uniquePlayerValues(step.candidates, h => h) ||
          step.candidates.some(h => !objects.has(h))))) return false;
      if (ability.powerCost && (!ability.canActivate ||
        !["crew", "saddle", "station"].includes(ability.kind) ||
        ability.powerCost.contributors.some(row => !objects.has(row.source)))) return false;
      const offer = ability.activation;
      if (!validAbilityGroup(ability) || !validSlots(offer?.slots)) return false;
      if (offer && (offer.source !== obj.handle || offer.cost !== "" ||
        offer.xResources || offer.xChoices?.some(x => x.slots) || offer.targetPlans?.some(plan => plan.length !== offer.targetPlans?.[0]?.length ||
          (!offer.useSlotTargets && plan.length !== 1) ||
          plan.some(group => group.some(t => !playerTargetIn(t, objects, stack, f.roster)))) ||
        (offer.taps?.length ?? 0) !== (offer.paySources?.length ?? 0) || !validTaps(offer) ||
        offer.targets?.length === 0 || offer.targets?.some((t) => !playerTargetIn(t, objects, stack, f.roster))))
        return false;
    }
  }
  for (const { action, taps, objectCandidates, objectCostSteps, sacrificeToTurnUp } of v.actionOffers ?? []) {
    if (objectCostSteps) {
      if (action.kind !== "turn-face-up" || objectCandidates || !action.selectedObjects) return false;
      let offset = 0;
      const spent = new Set<string>();
      for (const step of objectCostSteps) {
        const picks = action.selectedObjects.slice(offset, offset + step.count);
        if (picks.length !== step.count || !uniquePlayerValues(picks, h => h) ||
            !uniquePlayerValues(step.candidates, h => h) ||
            step.candidates.some(h => !objects.has(h)) ||
            picks.some(h => spent.has(h) || !step.candidates.includes(h))) return false;
        if (step.kind !== "reveal") for (const h of picks) spent.add(h);
        offset += step.count;
      }
      if (offset !== action.selectedObjects.length) return false;
    }
    if (sacrificeToTurnUp && (action.kind !== "turn-face-up" || !objectCandidates)) return false;
    if (objectCandidates) {
      const sample = action.kind === "activate-mana-with-cost-objects" ? action.objects
        : action.kind === "turn-face-up" ? action.selectedObjects : null;
      if (!sample?.length || !uniquePlayerValues(sample, h => h) || !uniquePlayerValues(objectCandidates, h => h) ||
          objectCandidates.some(h => !objects.has(h)) ||
          sample.some(h => !objectCandidates.includes(h))) return false;
    }
    if (action.kind === "activate-emblem" && (!action.payment ||
      v.players.find(p => p.seatId === v.viewerSeatId)?.emblems?.[action.emblemIndex]?.kind !== "sacrifice-creature-gain-life-draw")) return false;
    const source = "card" in action ? action.card : "creature" in action ? action.creature : action.source;
    if (!objects.has(source) || !validTaps({ source, cost: "", taps, paySources: taps?.map(t => t.source) }) ||
        !uniquePlayerValues(taps ?? [], t => t.source)) return false;
    if ("ability" in action && action.kind !== "turn-face-up" && action.kind !== "activate-modal-ability" && action.kind !== "pay-to-ignore-static") {
      if (taps?.length || !v.visibleObjects.some(o => o.handle === source &&
        o.abilities.some(a => a.kind === "mana" && a.handle === action.ability))) return false;
      if (action.kind === "activate-mana-for-player" && !f.roster.includes(action.recipientSeatId)) return false;
      if (action.kind === "activate-mana-with-cost-objects" && action.objects.some(h => !objects.has(h))) return false;
    }
    if (action.kind === "turn-face-up" && action.selectedObjects?.some(handle => !objects.has(handle))) return false;
    if (action.kind === "augment" && !objects.has(action.host)) return false;
    if (action.kind === "activate-modal-ability" &&
        (!v.visibleObjects.some(o => o.handle === source && o.abilities.some(a => a.handle === action.ability)) ||
          action.modes.some(mode => [mode.target, ...(mode.targets ?? [])].some(t =>
            t && !playerTargetIn(t, objects, stack, f.roster))))) return false;
  }
  if (v.castOffers !== undefined) {
    if (!uniquePlayerValues(v.castOffers, (offer) => offer.source))
      return false;
    for (const offer of v.castOffers) {
      if (
        [offer, ...offer.xChoices ?? [], ...offer.costOptions ?? []].some(row =>
          !validCompactGroup(row) || row.slots?.some(slot =>
            (slot.maximum !== undefined || slot.secondTargetMasks || (slot.minimum ?? 0) > 8) &&
            !playerCastSlotOfferSchema.safeParse(slot).success) ||
          row.targetPlans?.some(plan => plan.length !== row.targetPlans?.[0]?.length ||
            (!row.useSlotTargets && plan.length !== 1) ||
            plan.some(group => group.some(t => !playerTargetIn(t, objects, stack, f.roster))))) ||
        !objects.has(offer.source) ||
        (offer.xResources && (offer.resources?.length || offer.costOptions || !offer.xChoices?.length ||
          offer.xChoices.some(choice => choice.x > offer.xResources!.length) ||
          !uniquePlayerValues(offer.xResources, r => r.source) ||
          offer.xResources.some(r => r.kind !== "exile-graveyard-card-for-spell" || !objects.has(r.source)))) ||
        !validTaps(offer) ||
        !(offer.paySources ?? []).every((handle) => objects.has(handle)) ||
        !(offer.targets ?? []).every((t) =>
          playerTargetIn(t, objects, stack, f.roster),
        ) ||
        !validSlots(offer.slots, offer.useSlotTargets) ||
        offer.xChoices?.some(x => !validSlots(x.slots, x.useSlotTargets) ||
          x.targets?.some(t => !playerTargetIn(t, objects, stack, f.roster)) ||
          !validTaps({ ...x, source: offer.source })) ||
        !(offer.resources ?? []).every((r) => objects.has(r.source)) ||
        !(offer.costOptions ?? []).every(
          (opt) =>
            (opt.x === undefined || (offer.xChoices?.some(row => row.x === opt.x) ?? (!!opt.face || !!opt.adventure))) &&
            (!opt.intent?.lifeSource || objects.has(opt.intent.lifeSource)) &&
            !opt.intent?.extraLifeSources?.some(h => !objects.has(h)) &&
            !opt.intent?.extraCounterPayments?.some(([h]) => !objects.has(h)) &&
            (!opt.intent?.counterSource || objects.has(opt.intent.counterSource)) &&
            (!opt.intent?.assistantSeatId || (opt.intent.assistantSeatId !== v.viewerSeatId && f.roster.includes(opt.intent.assistantSeatId))) &&
            (!opt.giftRecipientSeatId || (opt.giftRecipientSeatId !== v.viewerSeatId && f.roster.includes(opt.giftRecipientSeatId))) &&
            (opt.paySources ?? []).every((handle) => objects.has(handle)) &&
            (opt.resources ?? []).every((r) => objects.has(r.source)) &&
            (opt.candidates ?? []).every(h => objects.has(h)) &&
            (opt.targets ?? []).every((t) =>
              playerTargetIn(t, objects, stack, f.roster),
            ) &&
            validSlots(opt.slots, opt.useSlotTargets),
        )
      )
        return false;
    }
  }
  if (
    v.movements !== undefined &&
    !validPlayerMovementBatch(
      v.movements,
      v.throughEventSequence,
      objects,
      stack,
      f.roster,
    )
  )
    return false;
  if (!uniquePlayerValues(v.decisions, (x) => x.decision)) return false;
  return v.decisions.every(
    (d: PlayerDecision) =>
      validPlayerDecision(
        d,
        v.basis,
        f.viewer,
        f.roster,
        f.authorizedFullDisclosure,
      ) && playerDecisionReferences(d, objects, stack, f.roster),
  );
}
