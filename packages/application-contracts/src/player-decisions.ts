/** Public choice descriptors and structural wire checks (engine owns MTG rules legality). */
import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import {
  nativeRevisionSchema,
  playerBasisSchema,
  playerHandleSchema,
  rulesCountSchema,
  divisionAmountSchema,
  rulesIntegerSchema,
  type PlayerBasis,
  playerDisplayTextSchema,
} from "./player-primitives.ts";
import {
  PLAYER_ITEMS,
  playerPromptNameSchema,
  playerAttackerAssignmentSchema,
  playerBlockerAssignmentSchema,
  playerCounterQuantitiesSchema,
  playerManaSpendSchema,
  playerPaymentSchema,
  playerManaColorSchema,
  playerTargetSchema,
  playerTargetKey,
  uniquePlayerValues,
  type PlayerChoice,
  type PlayerCommand,
  type PlayerTarget,
} from "./player-actions.ts";
export const playerOptionSchema = z.strictObject({
  takeEffect: z.boolean().optional(),
  optionObject: playerHandleSchema.optional(),
  copyChoice: z.discriminatedUnion("kind", [
    z.strictObject({ kind: z.literal("retain") }),
    z.strictObject({ kind: z.literal("change"), target: playerTargetSchema }),
  ]).optional(),
  handle: playerHandleSchema,
  label: playerDisplayTextSchema(1024).refine((v) => v.length > 0),
});
const handles = z
  .array(playerHandleSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, (x) => x));
const untapConstraints = z.strictObject({
  optionalObjects: handles.optional(),
  defaultKeepTapped: handles.optional(),
  untapCaps: z.array(z.strictObject({
    candidates: handles,
    maxUntap: rulesCountSchema,
  })).max(PLAYER_ITEMS).optional(),
  untapTypeChoices: z.array(z.strictObject({
    governed: handles,
    typeGroups: z.array(handles).min(1).max(PLAYER_ITEMS),
  })).max(PLAYER_ITEMS).optional(),
});
const targets = z
  .array(playerTargetSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, playerTargetKey));
const options = z
  .array(playerOptionSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, (x) => x.handle));
const spend = z
  .array(playerManaSpendSchema)
  .max(6)
  .refine((xs) => uniquePlayerValues(xs, (x) => x.color));
const legend = z.strictObject({
  conflict: playerHandleSchema,
  objects: handles.refine((xs) => xs.length > 0),
});
const bandQuality = z.union([
  z.enum(["legendary-creatures", "creatures-named-wolves-of-the-hunt"]),
  z.strictObject({ "creature-subtype": z.string().trim().min(1).max(128) }),
]);
const combatPrice = {
  generic: rulesCountSchema,
  whitePhyrexian: rulesCountSchema,
  life: rulesCountSchema.optional(),
  extraCosts: z.array(z.strictObject({
    kind: z.enum(["sacrifice", "return-to-hand", "tap"]),
    candidates: z.array(playerHandleSchema).max(PLAYER_ITEMS)
      .refine(ids => new Set(ids).size === ids.length).optional(),
    count: z.number().int().min(1).max(255),
  })).max(PLAYER_ITEMS).optional(),
};
const attackPrice = z.strictObject({ defender: playerTargetSchema, ...combatPrice });
const attackPrices = z.array(attackPrice)
  .max(PLAYER_ITEMS)
  .refine(prices => uniquePlayerValues(prices, p => playerTargetKey(p.defender)) &&
    prices.every(p => hasCombatCost(p) && !p.extraCosts?.some(cost => cost.candidates !== undefined)))
  .optional();
const attacker = z.strictObject({
  prices: attackPrices,
  bandQualities: z.array(bandQuality).max(PLAYER_ITEMS).optional(),
  bandsWithOther: z.array(bandQuality).max(PLAYER_ITEMS).optional(),
  banding: z.boolean().optional(),
  attacker: playerHandleSchema,
  defenders: targets.refine(
    (xs) => xs.length > 0 && xs.every((t) => t.kind !== "stack"),
  ),
});
const blocker = z
  .strictObject({
    blocker: playerHandleSchema,
    attackers: handles,
    freeSingleBlock: playerHandleSchema.optional(),
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
  })
  .refine(
    (v) =>
      BigInt(v.minimum) <= BigInt(v.maximum) &&
      BigInt(v.maximum) <= BigInt(v.attackers.length) &&
      (!v.freeSingleBlock || (BigInt(v.maximum) > 0n && v.attackers.includes(v.freeSingleBlock))),
  );
const damage = z.strictObject({
  source: playerHandleSchema,
  targets,
  total: rulesCountSchema,
  singleRecipientOnly: z.boolean().optional(),
  alternative: z.strictObject({
    ordinary: targets,
    unblocked: targets,
    loyalty: rulesCountSchema.optional(),
  }).optional(),
  defendingObject: playerHandleSchema.optional(),
  trampleLethal: z
    .array(
      z.strictObject({
        blocker: playerHandleSchema,
        amount: rulesCountSchema,
      }),
    )
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x.blocker))
    .optional(),
});

const prevention = z.strictObject({
  attempt: playerHandleSchema,
  maximum: rulesCountSchema,
  label: playerDisplayTextSchema(1024).refine((value) => value.length > 0),
});
const playerTargetSlotDomainSchema = z.strictObject({
  slotIndex: z.number().int().min(0).max(255),
  minimum: z.number().int().min(0).max(65535),
  maximum: z.number().int().min(0).max(65535),
  targets,
  perPlayerSeatId: identifierSchema.optional(),
  divisionTotal: divisionAmountSchema.optional(),
});
const playerSecondaryTargetsSchema = z.strictObject({
  primary: playerTargetSchema,
  targets,
});
const coloredManaSchema = playerManaColorSchema.exclude(["colourless"]);
const playerManaSpendRuleSchema = z
  .strictObject({
    from: z
      .array(coloredManaSchema)
      .min(1)
      .max(5)
      .refine((xs) => uniquePlayerValues(xs, (x) => x)),
    to: z
      .array(coloredManaSchema)
      .max(5)
      .refine((xs) => uniquePlayerValues(xs, (x) => x))
      .optional(),
    colorlessOnly: z.boolean().optional(),
  })
  .refine((r) => !r.colorlessOnly || (r.to?.length ?? 0) === 0);
export const playerManaSpendPolicySchema = z
  .strictObject({
    anyColor: z.boolean().optional(),
    conversions: z.array(playerManaSpendRuleSchema).max(PLAYER_ITEMS).optional(),
  })
  .refine(
    (p) => p.anyColor !== undefined || (p.conversions?.length ?? 0) > 0,
  );
export type PlayerManaSpendRule = z.infer<typeof playerManaSpendRuleSchema>;
export type PlayerManaSpendPolicy = z.infer<typeof playerManaSpendPolicySchema>;

const rawDomain = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("trigger-modes"),
    source: playerHandleSchema.optional(),
    minimum: z.number().int().min(0).max(255),
    maximum: z.number().int().min(0).max(255),
    distinctTargets: z.boolean(),
    allowRepeat: z.boolean().optional(),
    optional: z.boolean().optional(),
    modes: z.array(z.strictObject({
      index: z.number().int().min(0).max(255),
      label: playerDisplayTextSchema(1024).refine(text => text.trim().length > 0).optional(),
      targetRequired: z.boolean(),
      multiple: z.tuple([z.number().int().nonnegative(), z.number().int().nonnegative()]).optional(),
      targets,
    })).max(PLAYER_ITEMS),
  }),
  z.strictObject({kind:z.literal("madness-cast"),targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),allowsX:z.boolean().optional(),xManaSymbols:z.number().int().min(0).max(255).optional(),spell:playerHandleSchema,targetRequired:z.boolean(),targets,generic:rulesCountSchema,genericOffset:rulesIntegerSchema.optional(),minimumTotal:rulesCountSchema.optional(),
    required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color)),manaSpend:playerManaSpendPolicySchema.optional()}),
  z.strictObject({kind:z.literal("impulse-cast"),spell:playerHandleSchema,targetRequired:z.boolean(),targets,generic:rulesCountSchema,genericOffset:rulesIntegerSchema.optional(),minimumTotal:rulesCountSchema.optional(),
    allowsX:z.boolean().optional(),xManaSymbols:z.number().int().min(0).max(255).optional(),allowsAlternative:z.boolean().optional(),alternativeTargetless:z.boolean().optional(),alternativePrice:z.strictObject({xManaSymbols:z.number().int().min(0).max(255).optional(),generic:rulesCountSchema,genericOffset:rulesIntegerSchema.optional(),required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color))}).optional(),
    hybridSymbols:z.array(z.strictObject({first:playerManaColorSchema,alternateColor:playerManaColorSchema.nullable(),phyrexian:z.boolean().optional(),secondIsLife:z.boolean().optional()}).refine(s=>(!s.secondIsLife || s.alternateColor === null) && s.first!=="colourless" && s.alternateColor!=="colourless" && s.alternateColor!==s.first && (!s.phyrexian || s.alternateColor !== null))).max(PLAYER_ITEMS).optional(),
    fixedTargets:z.array(targets).max(PLAYER_ITEMS).optional(),
    permanentTargets:z.strictObject({minimum:z.number().int().min(0).max(65535),maximum:z.number().int().min(0).max(65535),targets,divisionTotal:divisionAmountSchema.optional()}).optional(),
    targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),
    modes:z.strictObject({entwineIndex:z.number().int().nonnegative().max(65535).optional(),entwinePrice:z.strictObject({xManaSymbols:z.number().int().min(0).max(255).optional(),generic:rulesCountSchema,required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color))}).optional(),minimum:z.number().int().min(0).max(255),maximum:z.number().int().min(0).max(255),allowRepeat:z.boolean(),
      modes:z.array(z.strictObject({label:playerDisplayTextSchema(1024).refine(text=>text.trim().length>0).optional(),multiple:z.tuple([z.number().int().min(0),z.number().int().min(0)]).optional(),index:z.number().int().min(0).max(255),targetRequired:z.boolean(),targets})).max(PLAYER_ITEMS)}).refine(m=>(m.entwinePrice!==undefined)===(m.entwineIndex!==undefined)&&m.entwinePrice?.xManaSymbols===undefined).optional(),
    required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color)),manaSpend:playerManaSpendPolicySchema.optional()}),
  z.strictObject({kind:z.enum(["suspended-cast","rebound-cast","cascade-cast"]),targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),allowsX:z.boolean().optional(),spell:playerHandleSchema,targetRequired:z.boolean(),targets}),
  z.strictObject({
    kind: z.literal("library-search"),
    castOffers: z.array(z.strictObject({
      source: playerHandleSchema,
      label: playerDisplayTextSchema(1024),
      payment: playerPaymentSchema.nullable(),
    })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.source)).optional(),
    restriction: z.strictObject({
      kind: z.enum(["different-names", "different-powers"]),
      groups: z.array(z.array(z.number().int().nonnegative().max(4294967295)).max(PLAYER_ITEMS).refine((row) => uniquePlayerValues(row, String))).max(PLAYER_ITEMS),
    }).optional(),
    sharedLandType: z.boolean().optional(),
    forestAndPlains: z.boolean().optional(),
    distinctLandTypes: z
      .tuple([
        playerDisplayTextSchema(64).refine((text) => text.trim().length > 0),
        playerDisplayTextSchema(64).refine((text) => text.trim().length > 0),
      ])
      .optional(),
    maximum: z.number().int().nonnegative().optional(),
    mode: z.enum(["single", "look-top", "explore", "divide-pile", "battlefield-then-hand", "battlefield-or-hand", "battlefield-timestamp-order", "hand-batch", "exile-batch", "hand-graveyard"]).optional(),
    entryColorOffers: z.array(z.strictObject({
      object: playerHandleSchema,
      colors: z.array(playerManaColorSchema.exclude(["colourless"])).min(1).max(5).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    })).max(PLAYER_ITEMS).refine((xs) => uniquePlayerValues(xs, (x) => x.object)).optional(),
    entryRevealOffers: z.array(z.strictObject({ object: playerHandleSchema, cards: handles })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.object)).optional(),
    required:z.boolean().optional(),
    inspected: z
      .array(playerDisplayTextSchema(1024).refine((name) => name.length > 0))
      .max(PLAYER_ITEMS),
    eligible: options,
  }),
  z.strictObject({
    kind: z.literal("library-top"),
    inspected: options.refine((xs) => xs.length > 0),
  }),
  z.strictObject({
    kind: z.literal("options"),
    options,
    query: playerHandleSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("objects"),
    untapConstraints: untapConstraints.optional(),
    priorChoices:z.array(z.strictObject({seatId:identifierSchema,object:playerHandleSchema})).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.seatId)).optional(),
    priorVotes:z.array(z.strictObject({seatId:identifierSchema,object:playerHandleSchema})).max(PLAYER_ITEMS).optional(),
    objects: handles,
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
  }),
  z.strictObject({
    kind: z.literal("ordering"),
    oldestFirst: z.boolean().optional(),
    objects: handles,
    // Non-object references, such as token previews and trigger instances,
    // need source descriptions without becoming phantom physical objects.
    labels: z.array(playerOptionSchema.extend({
      sourceObject: playerHandleSchema.optional(),
      oracleText: playerDisplayTextSchema(8192).refine((v) => v.length > 0).optional(),
    })).max(PLAYER_ITEMS).refine((xs) => uniquePlayerValues(xs, (x) => x.handle)),
  }),
  z.strictObject({
    kind: z.literal("number"),
    minimum: rulesIntegerSchema,
    maximum: rulesIntegerSchema,
    manaSplit: z.tuple([playerManaColorSchema, playerManaColorSchema]).optional(),
    piles: z.tuple([handles, handles]).optional(),
  }),
  z.strictObject({
    kind: z.literal("target-list"),
    targets,
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
    secondaryTargets: z.array(playerSecondaryTargetsSchema).max(PLAYER_ITEMS).optional(),
    targetSlots: z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),
  }),
  z.strictObject({
    kind: z.literal("counter-removal"),
    permanent: playerHandleSchema,
    maximum: z.number().int().min(1).max(255),
    available: playerCounterQuantitiesSchema,
  }),
  z.strictObject({
    kind: z.literal("targets"),
    targets: targets.refine((xs) => xs.length > 0),
  }),
  z.strictObject({
    kind: z.literal("legend"),
    conflicts: z
      .array(legend)
      .min(1)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.conflict)),
  }),
  z.strictObject({
    kind: z.literal("payment"),
    payerSeatId: identifierSchema.optional(),
    minimumSpend: spend,
    maximumSpend: spend,
    total: rulesCountSchema,
    allowDecline: z.boolean(),
    upTo: z.boolean().optional(),
    manaSpend: playerManaSpendPolicySchema.optional(),
  }),
  z.strictObject({
    kind: z.literal("distribution"),
    targets,
    required: rulesCountSchema,
    minimumPerTarget: rulesCountSchema,
  }),
  z.strictObject({
    kind: z.literal("attack-cost"),
    ...combatPrice,
    lifeBudget: rulesCountSchema.optional(),
    activations: z.array(z.strictObject({
      id: z.number().int().nonnegative(),
      source: playerHandleSchema.nullable(),
      reversible: z.boolean(),
      dependsOn: z.array(z.number().int().nonnegative()).max(PLAYER_ITEMS),
    })).max(PLAYER_ITEMS).optional(),
    manaSpend: playerManaSpendPolicySchema.optional(),
  }),
  z.strictObject({
    kind: z.literal("attackers"),
    prices: attackPrices,
    cappedDefenders: z.array(identifierSchema).max(6).refine(xs=>uniquePlayerValues(xs,id=>id)).optional(),
    attackLimits: z.array(z.strictObject({
      defender: playerTargetSchema,
      maximum: z.number().int().min(0).max(65535),
    })).max(PLAYER_ITEMS).optional(),
    singleAttacker: z.boolean().optional(),
    maxAttackers: z.number().int().min(0).max(65535).optional(),
    forbidOddAttackCount: z.boolean().optional(),
    requiresAttack: z.boolean().optional(),
    stagedPlan: z.array(playerAttackerAssignmentSchema)
      .max(PLAYER_ITEMS)
      .refine(xs => uniquePlayerValues(xs, x => x.attacker))
      .optional(),
    allowRestart: z.boolean().optional(),
    choices: z
      .array(attacker)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.attacker)),
    required: handles,
  }),
  z.strictObject({
    kind: z.literal("blockers"),
    defendingSeatId: identifierSchema.optional(),
    singleBlocker: z.boolean().optional(),
    maxBlockers: z.number().int().min(0).max(65535).optional(),
    stagedAttackers: handles.optional(),
    stagedPlan: z.array(playerBlockerAssignmentSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.blocker))
      .optional(),
    atMostOneBlocker: handles.optional(),
    blockLimits: z.array(z.strictObject({
      attacker: playerHandleSchema, maximum: z.number().int().min(2).max(255),
    })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.attacker)).optional(),
    requiresBlock: z.boolean().optional(),
    allowRestart: z.boolean().optional(),
    choices: z
      .array(blocker)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.blocker)),
    required: handles,
    minimumIfBlocked: z
      .array(
        z.strictObject({
          attacker: playerHandleSchema,
          minimum: rulesCountSchema,
        }),
      )
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.attacker))
      .optional(),
  }),
  z.strictObject({
    kind: z.literal("combat-damage"),
    sources: z
      .array(damage)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.source)),
  }),
  z.strictObject({
    kind: z.literal("prevention"),
    attempts: z
      .array(prevention)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.attempt)),
    required: rulesCountSchema,
  }),
]);
type RawDomain = z.infer<typeof rawDomain>;
function hasCombatCost(cost: Omit<z.infer<typeof attackPrice>, "defender">) {
  return BigInt(cost.generic) + BigInt(cost.whitePhyrexian) + BigInt(cost.life ?? "0") > 0n ||
    !!cost.extraCosts?.length;
}
/** Structural wire invariants only (bounds & uniqueness); engine owns MTG rules legality. */
function validDomain(v: RawDomain): boolean {
  switch (v.kind) {
    case "trigger-modes":
      return (
        v.minimum <= v.maximum &&
        (v.maximum <= v.modes.length || (!!v.allowRepeat && v.modes.length > 0)) &&
        uniquePlayerValues(v.modes, (m) => String(m.index))
      );
    case "impulse-cast":
      return (
        (!v.targetSlots || v.targetSlots.every((slot) => slot.minimum <= slot.maximum)) &&
        (!v.permanentTargets || v.permanentTargets.minimum <= v.permanentTargets.maximum) &&
        (!v.modes ||
          (v.modes.minimum <= v.modes.maximum &&
            uniquePlayerValues(v.modes.modes, (m) => String(m.index))))
      );
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast":
      return !v.targetSlots || v.targetSlots.every((slot) => slot.minimum <= slot.maximum);
    case "library-search":
      return !v.restriction || v.restriction.groups.length === v.eligible.length;
    case "options":
      return v.options.length > 0 || v.query !== null;
    case "target-list":
      return (
        BigInt(v.minimum) <= BigInt(v.maximum) &&
        (!v.targetSlots || v.targetSlots.every((slot) => slot.minimum <= slot.maximum))
      );
    case "objects":
      return (
        BigInt(v.minimum) <= BigInt(v.maximum) &&
        BigInt(v.maximum) <= BigInt(v.objects.length) &&
        (!v.untapConstraints ||
          ((v.untapConstraints.optionalObjects ?? []).every((h) => v.objects.includes(h)) &&
            (v.untapConstraints.defaultKeepTapped ?? []).every((h) => v.objects.includes(h)) &&
            (v.untapConstraints.untapCaps ?? []).every((cap) =>
              cap.candidates.every((h) => v.objects.includes(h)),
            ) &&
            (v.untapConstraints.untapTypeChoices ?? []).every(
              (tc) =>
                tc.governed.every((h) => v.objects.includes(h)) &&
                tc.typeGroups.every((g) => g.every((h) => v.objects.includes(h))),
            )))
      );
    case "ordering":
      return (
        v.labels.length === v.objects.length &&
        v.labels.every((entry) => v.objects.includes(entry.handle))
      );
    case "counter-removal":
      return v.available.length > 0;
    case "number":
      return (
        BigInt(v.minimum) <= BigInt(v.maximum) &&
        (!v.piles ||
          (v.minimum === "1" &&
            v.maximum === "2" &&
            uniquePlayerValues([...v.piles[0], ...v.piles[1]], (x) => x)))
      );
    case "attack-cost":
      return hasCombatCost(v);
    case "attackers":
      return uniquePlayerValues(v.attackLimits ?? [], (row) => playerTargetKey(row.defender));
    default:
      return true;
  }
}
const singleDomain = rawDomain.refine(validDomain);
const castFace = singleDomain.refine((d): d is Extract<RawDomain, { spell: string }> =>
  ["impulse-cast", "madness-cast", "cascade-cast", "rebound-cast", "suspended-cast"].includes(d.kind));
export const playerPromptCategorySchema = z.enum([
  "source-chosen-permanent",
  "life-redistribution",
  "guess",
  "generic",
  "modal",
  "villainous-choice",
  "dilemma",
  "vote",
  "pile-split",
  "search",
  "tribute",
  "clash",
  "tabletop-honor-system",
  "subgame",
  "physical-flip",
  "custom",
]);
const selectionRule = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("distinct-names") }),
  z.strictObject({ kind: z.literal("distinct-powers") }),
  z.strictObject({ kind: z.literal("distinct-mana-values"), values: z.array(rulesIntegerSchema).max(PLAYER_ITEMS) }),
  z.strictObject({ kind: z.literal("shared-card-type") }),
  z.strictObject({ kind: z.literal("distinct-card-types") }),
  z.strictObject({ kind: z.literal("min-distinct-card-types"), minimum: z.number().int().min(0).max(255) }),
  z.strictObject({
    kind: z.literal("max-total-mana-value"), maximum: z.number().int().min(0).max(65535),
    values: z.array(rulesIntegerSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({ kind: z.literal("min-total-power"), minimum: rulesIntegerSchema }),
  z.strictObject({ kind: z.literal("max-total-power"), maximum: rulesIntegerSchema }),
]);
export const playerPromptDomainSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("objects"),
    candidates: z.array(playerHandleSchema).max(PLAYER_ITEMS).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
    hidden: z.boolean(),
    rules: z.array(selectionRule).max(3).optional(),
  }).refine(p => BigInt(p.minimum) <= BigInt(p.maximum) &&
    (p.rules?.every(r => !("values" in r) || !r.values.length ||
      (!p.hidden && r.values.length === p.candidates.length)) ?? true)),
  z.strictObject({
    kind: z.literal("players"),
    seats: z.array(identifierSchema).max(6).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    minimum: z.number().int().min(0).max(6),
    maximum: z.number().int().min(0).max(6),
  }).refine(p => p.minimum <= p.maximum),
  z.strictObject({
    kind: z.literal("options"),
    perPlayerSeatId: identifierSchema.optional(),
    options,
    minimum: z.number().int().min(0).max(255),
    maximum: z.number().int().min(0).max(255),
    allowRepeat: z.boolean(),
  }).refine(p => p.minimum <= p.maximum),
  z.strictObject({
    kind: z.literal("number"),
    minimum: rulesIntegerSchema,
    maximum: rulesIntegerSchema,
  }).refine(p => BigInt(p.minimum) <= BigInt(p.maximum)),
  z.strictObject({
    kind: z.literal("card-name"),
    nonlandOnly: z.boolean(),
    creatureOnly: z.boolean().optional(),
    suggestedName: playerPromptNameSchema.optional(),
    nameFilter: z.strictObject({
      sameCostAsHost: z.boolean().optional(),
      allowedNames: z.array(playerPromptNameSchema).min(1).max(PLAYER_ITEMS).optional(),
      required: z.array(z.string().regex(/^[A-Za-z]{1,32}$/)).max(32),
      alternatives: z.array(z.string().regex(/^[A-Za-z]{1,32}$/)).max(32),
      excluded: z.array(z.string().regex(/^[A-Za-z]{1,32}$/)).max(32),
      manaValue: rulesIntegerSchema.optional(),
    }).optional(),
  }).refine(p => !(p.nonlandOnly && p.creatureOnly)),
  z.strictObject({
    kind: z.literal("partition"),
    candidates: z.array(playerHandleSchema).max(PLAYER_ITEMS).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    pileCount: z.number().int().min(2).max(16),
    minPerPile: z.number().int().min(0).max(255),
  }),
  z.strictObject({
    kind: z.literal("distribute"),
    candidates: z.array(playerHandleSchema).max(PLAYER_ITEMS).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    total: z.number().int().min(0).max(65535),
  }),
  z.strictObject({
    kind: z.literal("text"),
    prompt: playerDisplayTextSchema(1024).refine((v) => v.length > 0),
  }),
  z.strictObject({
    kind: z.literal("artist"),
  }),
  z.strictObject({
    kind: z.literal("artist-excluding"),
    excluded: playerDisplayTextSchema(256).refine((v) => v.trim().length > 0),
  }),
  z.strictObject({
    kind: z.literal("targets"),
    candidates: z
      .array(playerTargetSchema)
      .max(256)
      .refine((xs) => uniquePlayerValues(xs, playerTargetKey)),
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
  }).refine((v) => BigInt(v.minimum) <= BigInt(v.maximum)),
]);
export const playerDomainSchema = z.union([singleDomain,z.strictObject({
  kind:z.literal("split-cast"),left:castFace.nullable(),right:castFace,
}).refine(d=>d.left===null || (d.left.kind===d.right.kind && d.left.spell===d.right.spell)), z.strictObject({
  kind: z.literal("adventure-cast"), normal: castFace.nullable(), adventure: castFace,
}).refine(d => d.normal === null || (d.normal.kind === d.adventure.kind &&
  "spell" in d.normal && "spell" in d.adventure && d.normal.spell === d.adventure.spell)),
  z.strictObject({
    kind: z.literal("prompt-choice"),
    category: playerPromptCategorySchema,
    prompt: playerPromptDomainSchema,
  }),
]);
export const playerDecisionKindSchema = z.enum([
  "library-search",
  "scry",
  "surveil",
  "select-resolution",
  "entry-reveal",
  "linked-return-order",
  "linked-aura-choice",
  "cast-recovery",
  "order-resolution-graveyard",
  "optional-effect",
  "zone-replacement",
  "resolution-payment",
  "transform-order",
  "timestamp-order",
  "discard",
  "order-graveyard",
  "return-commanders",
  "keep-legend",
  "order-triggers",
  "planeswalker-type",
  "attack-direction",
  "opponent-choice",
  "replacement-chooser",
  "damage-recipient",
  "damage-source",
  "entry-players",
  "myriad-defender",
  "reselect-attack-defender",
  "token-defender",
  "trigger-target",
  "proliferate",
  "counter-removal",
  "declare-attackers",
  "declare-blockers",
  "assign-combat-damage",
  "mulligan",
  "bottom",
  "copy-targets",
  "damage-order",
  "allocate-prevention",
  "mana-color",
  "creature-type",
  "modes",
  "card-name",
  "number",
  "distribution",
  "prompt-choice",
]);
const utcMicrosecond = z.string().refine((v) => {
  if (
    v.length !== 27 ||
    v.startsWith("0000") ||
    !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{6}Z$/.test(v)
  )
    return false;
  const date = new Date(v);
  return (
    Number.isFinite(date.getTime()) &&
    date.toISOString().slice(0, 19) === v.slice(0, 19)
  );
});
export const playerDecisionSchema = z.strictObject({
  decision: playerHandleSchema,
  subjectLabel: playerDisplayTextSchema(1024).refine((label) => label.length > 0).optional(),
  castingSource: playerHandleSchema.optional(),
  sectorSubject: playerHandleSchema.optional(),
  copyPreview: z.strictObject({
    source: playerHandleSchema,
    index: z.number().int().nonnegative(),
    targets: z.array(playerTargetSchema).min(1).max(PLAYER_ITEMS),
  }).refine(row => row.index < row.targets.length).optional(),
  basis: playerBasisSchema,
  respondingSeatIds: z
    .array(identifierSchema)
    .min(1)
    .max(6)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
  visibility: z.enum(["public", "responding-seat", "sealed-until-complete"]),
  kind: playerDecisionKindSchema,
  domain: playerDomainSchema,
  deadlineAt: utcMicrosecond.nullable(),
});
export type PlayerDecision = z.infer<typeof playerDecisionSchema>;
export type PlayerDomain = z.infer<typeof playerDomainSchema>;
export const playerChoiceQuerySchema = z.strictObject({
  basis: playerBasisSchema,
  decision: playerHandleSchema,
  query: playerHandleSchema,
  cursor: playerHandleSchema.nullable(),
  limit: nativeRevisionSchema.refine(
    (v) => BigInt(v) >= 1n && BigInt(v) <= 100n,
  ),
});
export const playerChoicePageSchema = z
  .strictObject({
    basis: playerBasisSchema,
    viewerSeatId: identifierSchema,
    decision: playerHandleSchema,
    query: playerHandleSchema,
    cursor: playerHandleSchema.nullable(),
    options: options.refine((xs) => xs.length <= 100),
    nextCursor: playerHandleSchema.nullable(),
  })
  .refine(
    (v) =>
      v.nextCursor === null ||
      (v.options.length > 0 && v.nextCursor !== v.cursor),
  );
export type PlayerChoiceQuery = z.infer<typeof playerChoiceQuerySchema>;
export type PlayerChoicePage = z.infer<typeof playerChoicePageSchema>;
export function samePlayerBasis(a: PlayerBasis, b: PlayerBasis): boolean {
  return (
    a.gameId === b.gameId &&
    a.contextId === b.contextId &&
    a.epoch === b.epoch &&
    a.revision === b.revision
  );
}
function supports(domain: PlayerDomain, kind: PlayerDecision["kind"]): boolean {
  switch (domain.kind) {
    case "split-cast": case "adventure-cast": return kind === "optional-effect";
    case "trigger-modes":
      return kind === "modes";
    case "impulse-cast":
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast": return kind==="optional-effect";
    case "library-search":
      return kind === "library-search";
    case "library-top":
      return kind === "scry" || kind === "surveil";
    case "options":
      return [
        "planeswalker-type",
        "attack-direction",
        "optional-effect",
  "zone-replacement",
        "mulligan",
        "copy-targets",
        "damage-order",
        "damage-source",
        "mana-color",
        "creature-type",
        "modes",
        "card-name",
      ].includes(kind);
    case "target-list": return kind === "entry-players" || kind === "myriad-defender" || kind === "reselect-attack-defender" || kind === "trigger-target" || kind === "proliferate";
    case "objects":
      return kind === "trigger-target" || (
        (kind === "return-commanders" && domain.minimum === "0" && domain.objects.length > 0 && BigInt(domain.maximum) === BigInt(domain.objects.length)) ||
        kind === "discard" ||
        (kind === "entry-reveal" && BigInt(domain.maximum) === BigInt(Math.min(1, domain.objects.length))) ||
        (kind === "bottom" && domain.minimum === domain.maximum) ||
        (kind === "select-resolution" && BigInt(domain.maximum) > 0n)
      );
    case "ordering":
      return (
        ["transform-order","timestamp-order", "order-graveyard", "order-triggers", "linked-return-order"].includes(
          kind,
        ) ||
        (kind === "order-resolution-graveyard" && domain.objects.length > 1)
      );
    case "number":
      return kind === "number";
    case "counter-removal":
      return kind === "counter-removal";
    case "targets":
      return kind === "trigger-target" || kind === "token-defender" || kind === "opponent-choice" || kind === "replacement-chooser" || kind === "damage-recipient" || kind === "linked-aura-choice";
    case "legend":
      return kind === "keep-legend";
    case "payment":
      return kind === "resolution-payment" || kind === "cast-recovery";
    case "distribution":
      return kind === "distribution";
    case "prompt-choice":
      return kind === "prompt-choice";
    case "attack-cost":
      return kind === "declare-attackers" || kind === "declare-blockers";
    case "attackers":
      return kind === "declare-attackers";
    case "blockers":
      return kind === "declare-blockers";
    case "combat-damage":
      return kind === "assign-combat-damage";
    case "prevention":
      return kind === "allocate-prevention";
  }
}
/** Check parsed offered facts only; a boolean cannot establish their native provenance. */
export function validPlayerDecision(
  v: PlayerDecision,
  basis: PlayerBasis,
  viewer: string,
  roster: readonly string[],
  authorizedFullDisclosure = false,
): boolean {
  return (
    (v.sectorSubject === undefined || v.kind === "modes") &&
    (v.copyPreview === undefined || v.kind === "copy-targets") &&
    (v.castingSource === undefined || v.kind === "prompt-choice") &&
    roster.length >= 1 &&
    roster.length <= 6 &&
    uniquePlayerValues(roster, (x) => x) &&
    roster.every((x) => identifierSchema.safeParse(x).success) &&
    samePlayerBasis(v.basis, basis) &&
    roster.includes(viewer) &&
    v.respondingSeatIds.every((x) => roster.includes(x)) &&
    (v.domain.kind !== "payment" || v.domain.payerSeatId === undefined || roster.includes(v.domain.payerSeatId)) &&
    (![
      "library-search",
      "select-resolution",
      "entry-reveal",
      "order-resolution-graveyard",
    ].includes(v.kind) ||
      v.respondingSeatIds.length === 1) &&
    (!["library-search", "entry-reveal"].includes(v.kind) || v.visibility === "responding-seat") &&
    supports(v.domain, v.kind) &&
    (authorizedFullDisclosure ||
      v.visibility === "public" ||
      v.respondingSeatIds.includes(viewer))
  );
}
export function validPlayerChoicePage(
  v: PlayerChoicePage,
  q: PlayerChoiceQuery,
  viewer: string,
): boolean {
  return (
    samePlayerBasis(v.basis, q.basis) &&
    v.viewerSeatId === viewer &&
    v.decision === q.decision &&
    v.query === q.query &&
    v.cursor === q.cursor &&
    v.options.length <= Number(q.limit) &&
    (v.nextCursor === null || v.options.length === Number(q.limit))
  );
}
/** Structural domain-kind <-> response-kind & offered-handle/bounds wire check.
 * Engine (`crates/engine`) is the sole authority for MTG rules legality. */
function allows(
  d: PlayerDomain,
  r: PlayerChoice,
  extra: readonly string[],
): boolean {
  const hasTarget = (xs: readonly PlayerTarget[], t: PlayerTarget) =>
    xs.some((x) => playerTargetKey(x) === playerTargetKey(t));
  const within = (n: number, min: string, max: string) =>
    BigInt(min) <= BigInt(n) && BigInt(n) <= BigInt(max);
  switch (d.kind) {
    case "prompt-choice": {
      if (r.kind !== "prompt-choice") return false;
      const p = d.prompt;
      const rep = r.reply;
      switch (p.kind) {
        case "objects":
          return (
            rep.kind === "objects" &&
            within(rep.objects.length, p.minimum, p.maximum) &&
            uniquePlayerValues(rep.objects, (x) => x) &&
            rep.objects.every((h) => p.candidates.includes(h))
          );
        case "players":
          return (
            rep.kind === "players" &&
            rep.seats.length >= p.minimum &&
            rep.seats.length <= p.maximum &&
            uniquePlayerValues(rep.seats, (x) => x) &&
            rep.seats.every((s) => p.seats.includes(s))
          );
        case "options":
          return (
            rep.kind === "options" &&
            rep.options.length >= p.minimum &&
            rep.options.length <= p.maximum &&
            (p.allowRepeat || uniquePlayerValues(rep.options, (x) => x)) &&
            rep.options.every((h) => p.options.some((o) => o.handle === h))
          );
        case "number":
          return (
            rep.kind === "number" &&
            BigInt(rep.value) >= BigInt(p.minimum) &&
            BigInt(rep.value) <= BigInt(p.maximum)
          );
        case "card-name":
          return rep.kind === "card-name" && rep.name.trim().length > 0;
        case "text":
        case "artist":
          return rep.kind === "text" && rep.value.trim().length > 0;
        case "artist-excluding": {
          if (rep.kind !== "text") return false;
          const trimmed = rep.value.trim();
          return (
            trimmed.length > 0 &&
            trimmed.toLowerCase() !== p.excluded.trim().toLowerCase()
          );
        }
        case "partition": {
          if (rep.kind !== "partition" || rep.piles.length !== p.pileCount)
            return false;
          if (!rep.piles.every((pile) => pile.length >= p.minPerPile))
            return false;
          const flat = rep.piles.flat();
          return (
            flat.length === p.candidates.length &&
            uniquePlayerValues(flat, (x) => x) &&
            flat.every((h) => p.candidates.includes(h))
          );
        }
        case "distribute": {
          if (rep.kind !== "distribution") return false;
          const seen = new Set<string>();
          let sum = 0;
          for (const [handle, share] of rep.allocations) {
            if (!p.candidates.includes(handle) || seen.has(handle)) return false;
            seen.add(handle);
            sum += share;
          }
          return sum === p.total;
        }
        case "targets":
          return (
            rep.kind === "targets" &&
            within(rep.targets.length, p.minimum, p.maximum) &&
            uniquePlayerValues(rep.targets, playerTargetKey) &&
            rep.targets.every((t) => hasTarget(p.candidates, t))
          );
      }
      return false;
    }
    case "split-cast":
      if (r.kind === "decline") return true;
      return allows(
        "face" in r && r.face === "split-right" ? d.right : (d.left ?? d.right),
        r,
        extra,
      );
    case "adventure-cast":
      if (r.kind === "decline") return true;
      return allows(
        "adventure" in r && r.adventure ? d.adventure : (d.normal ?? d.adventure),
        r,
        extra,
      );
    case "trigger-modes":
      return r.kind === "trigger-modes";
    case "impulse-cast":
      return r.kind === "decline" || r.kind === "impulse-cast";
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast": {
      if (r.kind === "decline") return true;
      const expectedKind = d.kind === "suspended-cast" ? "suspend-cast" : d.kind;
      if (r.kind !== expectedKind) return false;
      if (d.targetSlots) return true;
      return d.targetRequired
        ? r.target !== null && hasTarget(d.targets, r.target)
        : r.target === null;
    }
    case "library-search":
      return (
        r.kind === "objects" ||
        r.kind === "search-with-entry-colors" ||
        r.kind === "search-with-entry-choices" ||
        r.kind === "search-hand-graveyard" ||
        r.kind === "search-to-destination"
      );
    case "library-top":
      return r.kind === "scry" || r.kind === "surveil";
    case "options":
      return (
        r.kind === "option" &&
        (d.options.some((x) => x.handle === r.option) ||
          (d.query !== null && extra.includes(r.option)))
      );
    case "objects":
      return (
        r.kind === "objects" &&
        within(r.objects.length, d.minimum, d.maximum) &&
        uniquePlayerValues(r.objects, (x) => x) &&
        r.objects.every((x) => d.objects.includes(x))
      );
    case "ordering":
      return (
        r.kind === "ordering" &&
        r.ordered.length === d.objects.length &&
        uniquePlayerValues(r.ordered, (x) => x) &&
        r.ordered.every((x) => d.objects.includes(x))
      );
    case "counter-removal":
      return r.kind === "counter-removal";
    case "number":
      return (
        r.kind === "number" &&
        BigInt(r.value) >= BigInt(d.minimum) &&
        BigInt(r.value) <= BigInt(d.maximum)
      );
    case "target-list":
      return r.kind === "target-list";
    case "targets":
      return r.kind === "target" && hasTarget(d.targets, r.target);
    case "legend":
      return (
        r.kind === "legend" &&
        d.conflicts.some(
          (c) => c.conflict === r.conflict && c.objects.includes(r.keep),
        )
      );
    case "attack-cost":
      return (
        r.kind === "decline" ||
        r.kind === "redeclare-keeping-mana" ||
        r.kind === "redeclare-reversing-mana" ||
        r.kind === "pay-attack-cost"
      );
    case "payment": {
      if (r.kind === "decline") return d.allowDecline;
      if (r.kind !== "pay") return false;
      const paid = r.payment.spend.reduce((acc, x) => acc + BigInt(x.amount), 0n);
      const cap = BigInt(d.total);
      return d.upTo ? paid <= cap : paid === cap;
    }
    case "distribution":
      return r.kind === "distribution";
    case "attackers":
      return r.kind === "attackers" || r.kind === "decline";
    case "blockers":
      return r.kind === "blockers" || r.kind === "decline";
    case "combat-damage":
      return r.kind === "combat-damage";
    case "prevention": {
      if (r.kind !== "prevention") return false;
      let total = 0n;
      for (const entry of r.allocations) {
        const offered = d.attempts.find((a) => a.attempt === entry.attempt);
        if (!offered || BigInt(entry.amount) > BigInt(offered.maximum))
          return false;
        total += BigInt(entry.amount);
      }
      return total === BigInt(d.required);
    }
  }
}
/** Validate only independently supplied frozen descriptor and page facts. */
export function validPlayerChoice(
  v: PlayerDecision,
  command: PlayerCommand,
  viewer: string,
  roster: readonly string[],
  pages: readonly PlayerChoicePage[] = [],
): boolean {
  if (
    command.action.kind !== "choose" ||
    !validPlayerDecision(v, command.basis, viewer, roster) ||
    !v.respondingSeatIds.includes(viewer) ||
    v.decision !== command.action.decision ||
    pages.length > 100
  )
    return false;
  const query = v.domain.kind === "options" ? v.domain.query : null;
  if (
    !pages.every(
      (p) =>
        samePlayerBasis(p.basis, v.basis) &&
        p.viewerSeatId === viewer &&
        p.decision === v.decision &&
        p.query === query,
    )
  )
    return false;
  if ("face" in command.action.response && command.action.response.face==="split-right" && v.domain.kind!=="split-cast") return false;
  if ("adventure" in command.action.response && command.action.response.adventure && v.domain.kind !== "adventure-cast") return false;
  return allows(
    v.domain,
    command.action.response,
    pages.flatMap((p) => p.options.map((x) => x.handle)),
  );
}

/** Check typed target/visible-object references without interpreting native rules. */
export function playerDecisionReferences(
  d: PlayerDecision,
  objects: ReadonlySet<string>,
  stack: ReadonlySet<string>,
  roster: readonly string[],
): boolean {
  if (d.domain.kind === "payment" && d.domain.payerSeatId !== undefined &&
      !roster.includes(d.domain.payerSeatId)) return false;
  if (d.castingSource !== undefined && !objects.has(d.castingSource)) return false;
  const target = (t: PlayerTarget): boolean =>
    t.kind === "seat"
      ? roster.includes(t.seatId)
      : t.kind === "stack"
        ? stack.has(t.handle)
        : objects.has(t.handle);
  if (d.sectorSubject && !objects.has(d.sectorSubject)) return false;
  if (d.copyPreview && (!stack.has(d.copyPreview.source) || !d.copyPreview.targets.every(target))) return false;
  switch (d.domain.kind) {
    case "options":
      return d.domain.options.every(({ copyChoice, optionObject, takeEffect }) =>
        (takeEffect === undefined || d.kind === "optional-effect") &&
        (optionObject === undefined || (d.kind === "modes" && objects.has(optionObject))) &&
        (copyChoice === undefined || (d.kind === "copy-targets" &&
          (copyChoice.kind === "retain" || target(copyChoice.target)))));
    case "number":
      return d.domain.piles?.every(pile => pile.every(handle => objects.has(handle))) ?? true;
    case "split-cast": return (!d.domain.left || playerDecisionReferences({...d,domain:d.domain.left},objects,stack,roster)) && playerDecisionReferences({...d,domain:d.domain.right},objects,stack,roster);
    case "adventure-cast": return (!d.domain.normal || playerDecisionReferences({...d, domain:d.domain.normal}, objects, stack, roster))
      && playerDecisionReferences({...d, domain:d.domain.adventure}, objects, stack, roster);
    case "counter-removal":
      return objects.has(d.domain.permanent);
    case "trigger-modes":
      return (d.domain.source === undefined || objects.has(d.domain.source)) &&
        d.domain.modes.every((mode) => mode.targets.every(target));
    case "impulse-cast": return objects.has(d.domain.spell) && d.domain.targets.every(target) && (d.domain.fixedTargets?.every(values=>values.every(target)) ?? true) && (d.domain.modes?.modes.every(mode=>mode.targets.every(target)) ?? true) && (d.domain.permanentTargets?.targets.every(target) ?? true) && (d.domain.targetSlots?.every(slot=>(slot.perPlayerSeatId===undefined || roster.includes(slot.perPlayerSeatId)) && slot.targets.every(target)) ?? true);
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast": return objects.has(d.domain.spell) && d.domain.targets.every(target) &&
      (d.domain.targetSlots?.every(slot => (slot.perPlayerSeatId === undefined ||
        roster.includes(slot.perPlayerSeatId)) && slot.targets.every(target)) ?? true);
    case "target-list":
      return (
        d.domain.targets.every(target) &&
        (d.domain.secondaryTargets?.every(
          (group) => target(group.primary) && group.targets.every(target),
        ) ??
          true) &&
        (d.domain.targetSlots?.every(
          (slot) =>
            (slot.perPlayerSeatId === undefined ||
              roster.includes(slot.perPlayerSeatId)) &&
            slot.targets.every(target),
        ) ??
          true)
      );
    case "targets":
    case "distribution":
      return d.domain.targets.every(target);
    case "objects":
      return (d.domain.priorChoices ?? []).every(row=>roster.includes(row.seatId) && objects.has(row.object)) && d.domain.objects.every((x) => objects.has(x)) && (d.domain.priorVotes ?? []).every(vote=>roster.includes(vote.seatId));
    case "ordering":
      return d.domain.labels.every(row => !row.sourceObject ||
        (d.kind === "order-triggers" && objects.has(row.sourceObject))) && (
        !["order-graveyard", "order-resolution-graveyard"].includes(d.kind) ||
        d.domain.objects.every((x) => objects.has(x))
      );
    case "legend":
      return d.domain.conflicts.every((x) =>
        x.objects.every((o) => objects.has(o)),
      );
    case "attackers":
      return (d.domain.cappedDefenders ?? []).every(id=>roster.includes(id)) && d.domain.choices.every(
        (x) => objects.has(x.attacker) && x.defenders.every(target),
      );
    case "blockers":
      return (d.domain.defendingSeatId === undefined || roster.includes(d.domain.defendingSeatId)) && d.domain.choices.every(
        (x) =>
          objects.has(x.blocker) && x.attackers.every((o) => objects.has(o)),
      );
    case "combat-damage":
      return d.domain.sources.every(
        (x) => objects.has(x.source) && x.targets.every(target),
      );
    case "prompt-choice":
      switch (d.domain.prompt.kind) {
        case "objects":
          return (
            d.domain.prompt.hidden ||
            d.domain.prompt.candidates.every((h) => objects.has(h))
          );
        case "partition":
        case "distribute":
          return d.domain.prompt.candidates.every((h) => objects.has(h));
        case "players":
          return d.domain.prompt.seats.every((s) => roster.includes(s));
        case "options":
          return d.domain.prompt.perPlayerSeatId === undefined ||
            roster.includes(d.domain.prompt.perPlayerSeatId);
        case "targets":
          return d.domain.prompt.candidates.every(target);
        default:
          return true;
      }
    default:
      return true;
  }
}
