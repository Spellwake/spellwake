/** Public choice descriptors and pure contextual checks, not source authorization. */
import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import {
  nativeRevisionSchema,
  playerBasisSchema,
  playerHandleSchema,
  rulesCountSchema,
  rulesIntegerSchema,
  type PlayerBasis,
  playerDisplayTextSchema,
} from "./player-primitives.ts";
import {
  PLAYER_ITEMS,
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

/** A kept permanent must be optional, blocked by a full cap, or excluded by a chosen type. */
export function untapSelectionIssue(
  constraints: z.infer<typeof untapConstraints>,
  selected: readonly string[],
): "cap" | "type" | "required" | null {
  const kept = new Set(selected);
  const required = new Set(selected);
  for (const handle of constraints.optionalObjects ?? []) required.delete(handle);
  for (const { candidates, maxUntap } of constraints.untapCaps ?? []) {
    const count = candidates.filter((handle) => !kept.has(handle)).length;
    if (BigInt(count) > BigInt(maxUntap)) return "cap";
    if (BigInt(count) === BigInt(maxUntap)) {
      for (const handle of candidates) required.delete(handle);
    }
  }
  // Each restriction chooses a group independently. Keep only minimal sets of
  // permanents still needing a reason to stay tapped after each choice.
  let remaining = [required];
  for (const { governed, typeGroups } of constraints.untapTypeChoices ?? []) {
    const untapping = governed.filter((handle) => !kept.has(handle));
    const next: Set<string>[] = [];
    for (const group of typeGroups) {
      const allowed = new Set(group);
      if (!untapping.every((handle) => allowed.has(handle))) continue;
      for (const previous of remaining) {
        const needed = new Set(previous);
        for (const handle of governed) if (!allowed.has(handle)) needed.delete(handle);
        if (next.some((s) => [...s].every((id) => needed.has(id)))) continue;
        for (let i = next.length - 1; i >= 0; i--) {
          if ([...needed].every((id) => next[i]!.has(id))) next.splice(i, 1);
        }
        next.push(needed);
      }
    }
    if (!next.length) return "type";
    remaining = next;
  }
  return remaining.some((s) => !s.size) ? null : "required";
}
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
    count: z.number().int().min(1).max(255),
  })).max(PLAYER_ITEMS).optional(),
};
const attacker = z.strictObject({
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
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
  })
  .refine(
    (v) =>
      BigInt(v.minimum) <= BigInt(v.maximum) &&
      BigInt(v.maximum) <= BigInt(v.attackers.length),
  );
const damage = z
  .strictObject({
    source: playerHandleSchema,
    targets,
    total: rulesCountSchema,
    singleRecipientOnly: z.boolean().optional(),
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
  })
  .refine((v) => BigInt(v.total) === 0n || v.targets.length > 0)
  .refine(v => v.defendingObject === undefined ||
    (v.targets.some(t => t.kind === "object" && t.handle === v.defendingObject) &&
      !v.trampleLethal?.some(row => row.blocker === v.defendingObject)))
  .refine(
    (v) =>
      !v.trampleLethal?.length ||
      ((v.defendingObject !== undefined || v.targets.some(target => target.kind === "seat")) &&
        v.targets.every(target => target.kind !== "stack") &&
        v.trampleLethal.every((row) =>
          v.targets.some(
            (target) =>
              target.kind === "object" && target.handle === row.blocker,
          ),
        )),
  );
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
  divisionTotal: z.number().int().min(0).max(65535).optional(),
});
const playerSecondaryTargetsSchema = z.strictObject({
  primary: playerTargetSchema,
  targets,
});
const rawDomain = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("trigger-modes"),
    source: playerHandleSchema.optional(),
    minimum: z.number().int().min(0).max(255),
    maximum: z.number().int().min(0).max(255),
    distinctTargets: z.boolean(),
    allowRepeat: z.boolean().optional(),
    modes: z.array(z.strictObject({
      index: z.number().int().min(0).max(255),
      label: playerDisplayTextSchema(1024).refine(text => text.trim().length > 0).optional(),
      targetRequired: z.boolean(),
      multiple: z.tuple([z.number().int().nonnegative(), z.number().int().nonnegative()]).optional(),
      targets,
    })).max(PLAYER_ITEMS),
  }),
  z.strictObject({kind:z.literal("madness-cast"),targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),allowsX:z.boolean().optional(),xManaSymbols:z.number().int().min(0).max(255).optional(),spell:playerHandleSchema,targetRequired:z.boolean(),targets,generic:rulesCountSchema,
    required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color))}),
  z.strictObject({kind:z.literal("impulse-cast"),spell:playerHandleSchema,targetRequired:z.boolean(),targets,generic:rulesCountSchema,
    allowsX:z.boolean().optional(),xManaSymbols:z.number().int().min(0).max(255).optional(),allowsAlternative:z.boolean().optional(),alternativeTargetless:z.boolean().optional(),alternativePrice:z.strictObject({xManaSymbols:z.number().int().min(0).max(255).optional(),generic:rulesCountSchema,required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color))}).optional(),
    hybridSymbols:z.array(z.strictObject({first:playerManaColorSchema,alternateColor:playerManaColorSchema.nullable(),phyrexian:z.boolean().optional(),secondIsLife:z.boolean().optional()}).refine(s=>(!s.secondIsLife || s.alternateColor === null) && s.first!=="colourless" && s.alternateColor!=="colourless" && s.alternateColor!==s.first && (!s.phyrexian || s.alternateColor !== null))).max(PLAYER_ITEMS).optional(),
    fixedTargets:z.array(z.array(playerTargetSchema).max(PLAYER_ITEMS)).max(PLAYER_ITEMS).optional(),
    permanentTargets:z.strictObject({minimum:z.number().int().min(0).max(65535),maximum:z.number().int().min(0).max(65535),targets,divisionTotal:z.number().int().min(0).max(65535).optional()}).optional(),
    targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),
    modes:z.strictObject({entwineIndex:z.number().int().nonnegative().optional(),minimum:z.number().int().min(0).max(255),maximum:z.number().int().min(0).max(255),allowRepeat:z.boolean(),
      modes:z.array(z.strictObject({multiple:z.tuple([z.number().int().min(0),z.number().int().min(0)]).optional(),index:z.number().int().min(0).max(255),targetRequired:z.boolean(),targets})).max(PLAYER_ITEMS)}).optional(),
    required:z.array(playerManaSpendSchema).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.color))}),
  z.strictObject({kind:z.enum(["suspended-cast","rebound-cast","cascade-cast"]),targetSlots:z.array(playerTargetSlotDomainSchema).max(PLAYER_ITEMS).optional(),allowsX:z.boolean().optional(),spell:playerHandleSchema,targetRequired:z.boolean(),targets}),
  z.strictObject({
    kind: z.literal("library-search"),
    castOffers: z.array(z.strictObject({
      source: playerHandleSchema,
      label: playerDisplayTextSchema(1024),
      payment: playerPaymentSchema,
    })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.source)).optional(),
    restriction: z.strictObject({
      kind: z.enum(["different-names", "different-powers"]),
      groups: z.array(z.array(z.number().int().nonnegative().max(4294967295)).max(PLAYER_ITEMS)).max(PLAYER_ITEMS),
    }).optional(),
    sharedLandType: z.boolean().optional(),
    forestAndPlains: z.boolean().optional(),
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
    priorChoices:z.array(z.strictObject({seatId:z.uuid(),object:playerHandleSchema})).max(6).refine(xs=>uniquePlayerValues(xs,x=>x.seatId)).optional(),
    priorVotes:z.array(z.strictObject({seatId:z.uuid(),object:playerHandleSchema})).optional(),
    objects: handles,
    minimum: rulesCountSchema,
    maximum: rulesCountSchema,
  }),
  z.strictObject({
    kind: z.literal("ordering"),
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
    minimumSpend: spend,
    maximumSpend: spend,
    total: rulesCountSchema,
    allowDecline: z.boolean(),
    upTo: z.boolean().optional(),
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
    activations: z.array(z.strictObject({
      id: z.number().int().nonnegative(),
      source: playerHandleSchema.nullable(),
      reversible: z.boolean(),
      dependsOn: z.array(z.number().int().nonnegative()).max(PLAYER_ITEMS),
    })).max(PLAYER_ITEMS).optional(),
  }),
  z.strictObject({
    kind: z.literal("attackers"),
    prices: z.array(z.strictObject({ defender: playerTargetSchema, ...combatPrice })).max(PLAYER_ITEMS).optional(),
    cappedDefenders: z.array(identifierSchema).max(6).refine(xs=>uniquePlayerValues(xs,id=>id)).optional(),
    singleAttacker: z.boolean().optional(),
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
const total = (amounts: readonly string[]): bigint =>
  amounts.reduce((sum, x) => sum + BigInt(x), 0n);
const manaAmount = (
  xs: readonly z.infer<typeof playerManaSpendSchema>[],
  color: string,
): bigint => BigInt(xs.find((x) => x.color === color)?.amount ?? "0");
function hasCombatCost(cost: Omit<Extract<RawDomain, { kind: "attack-cost" }>, "kind" | "activations">) {
  return BigInt(cost.generic) + BigInt(cost.whitePhyrexian) + BigInt(cost.life ?? "0") > 0n ||
    !!cost.extraCosts?.length;
}
function validDomain(v: RawDomain): boolean {
  switch (v.kind) {
    case "trigger-modes":
      return v.minimum <= v.maximum
        && (v.maximum <= v.modes.length || (v.allowRepeat === true && v.modes.length > 0))
        && uniquePlayerValues(v.modes, (mode) => String(mode.index))
        && v.modes.every((mode) => {
          if (!mode.multiple) return mode.targetRequired === (mode.targets.length > 0);
          const [minimum, maximum] = mode.multiple;
          return mode.targetRequired && minimum <= maximum && maximum <= mode.targets.length;
        });
    case "impulse-cast": return (v.targetRequired ? (v.targets.length>0 || !!v.alternativeTargetless) : v.targets.length===0) && (!v.alternativeTargetless || !!v.allowsAlternative) && (!!v.alternativePrice === !!v.alternativeTargetless) && !(v.modes && v.permanentTargets) && (!v.fixedTargets || (!v.modes && !v.permanentTargets && !v.targetRequired && v.targets.length===0)) && (!v.targetSlots || (!v.modes && !v.permanentTargets && !v.fixedTargets && !v.targetRequired && v.targets.length===0 && v.targetSlots.length>0 && v.targetSlots.every(slot=>slot.minimum<=slot.maximum))) && (!v.permanentTargets || (!v.targetRequired && v.targets.length === 0 && v.permanentTargets.minimum <= v.permanentTargets.maximum)) && (!v.modes || (!v.targetRequired && v.targets.length === 0 && v.modes.minimum <= v.modes.maximum && uniquePlayerValues(v.modes.modes,x=>String(x.index)) && v.modes.modes.every(m=>m.targetRequired || m.targets.length===0)));
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast": return v.targetRequired === (v.targets.length > 0) &&
      (!v.targetSlots || (!v.targetRequired && v.targetSlots.length > 0 &&
        v.targetSlots.every(slot => slot.minimum <= slot.maximum)));
    case "library-search":
      return v.eligible.every((option) => v.inspected.includes(option.label)) &&
        (v.castOffers ?? []).every(offer => v.inspected.includes(offer.label)) &&
        (v.entryColorOffers ?? []).every((offer) => v.eligible.some((option) => option.handle === offer.object)) &&
        (v.entryRevealOffers ?? []).every((offer) => v.eligible.some((option) => option.handle === offer.object));
    case "options":
      return v.options.length > 0 || v.query !== null;
    case "target-list": {
      if (BigInt(v.minimum) > BigInt(v.maximum)) return false;
      const secondary = v.secondaryTargets ?? [];
      if (v.targetSlots !== undefined) {
        return (
          v.targetSlots.length > 0 &&
          v.targetSlots.every((slot) => slot.minimum <= slot.maximum) &&
          secondary.length === 0
        );
      }
      if (secondary.length === 0) {
        return BigInt(v.maximum) <= BigInt(v.targets.length);
      }
      return (
        BigInt(v.minimum) === 1n &&
        BigInt(v.maximum) <= 2n &&
        uniquePlayerValues(secondary, (group) => playerTargetKey(group.primary)) &&
        secondary.every((group) => hasTarget(v.targets, group.primary))
      );
    }
    case "objects": {
      const constraints = v.untapConstraints;
      if (constraints) {
        const known = new Set(v.objects);
        const offered = (h: string) => known.has(h);
        if (![
          ...(constraints.optionalObjects ?? []),
          ...(constraints.defaultKeepTapped ?? []),
        ].every(offered) ||
          constraints.untapCaps?.some((cap) => !cap.candidates.every(offered)) ||
          constraints.untapTypeChoices?.some((choice) => !choice.governed.every(offered) ||
            choice.typeGroups.some((group) => !group.every(offered)))) return false;
      }
      return (
        (v.priorVotes ?? []).every(vote=>v.objects.includes(vote.object)) &&
        BigInt(v.minimum) <= BigInt(v.maximum) &&
        BigInt(v.maximum) <= BigInt(v.objects.length)
      );
    }
    case "ordering":
      return (
        v.labels.length === v.objects.length &&
        v.labels.every((entry) => v.objects.includes(entry.handle))
      );
    case "counter-removal":
      return v.available.length > 0 && v.available.every((entry) => entry.count <= v.maximum);
    case "number":
      return BigInt(v.minimum) <= BigInt(v.maximum) &&
        (v.piles === undefined || (v.minimum === "1" && v.maximum === "2" &&
          uniquePlayerValues(v.piles.flat(), handle => handle))) &&
        (v.manaSplit === undefined || (v.manaSplit[0] !== v.manaSplit[1] && BigInt(v.minimum) === 0n && BigInt(v.maximum) > 0n));
    case "payment":
      return (
        v.minimumSpend.every(
          (x) => BigInt(x.amount) <= manaAmount(v.maximumSpend, x.color),
        ) &&
        total(v.minimumSpend.map((x) => x.amount)) <= BigInt(v.total) &&
        total(v.maximumSpend.map((x) => x.amount)) >= BigInt(v.total)
      );
    case "distribution":
      return (
        (v.targets.length > 0 || BigInt(v.required) === 0n) &&
        (BigInt(v.required) === 0n ||
          BigInt(v.minimumPerTarget) <= BigInt(v.required))
      );
    case "attack-cost": return hasCombatCost(v) &&
      (v.activations ?? []).every((a, i) => a.id === i && new Set(a.dependsOn).size === a.dependsOn.length &&
        a.dependsOn.every(id => id < a.id));
    case "attackers":
      return v.required.every((x) => v.choices.some((c) => c.attacker === x)) &&
        uniquePlayerValues(v.prices ?? [], price => playerTargetKey(price.defender)) &&
        (v.prices ?? []).every(price => hasCombatCost(price) &&
          v.choices.some(choice => hasTarget(choice.defenders, price.defender)));
    case "blockers":
      return (
        v.required.every((x) => v.choices.some((c) => c.blocker === x)) &&
        (v.minimumIfBlocked ?? []).every(
          (group) =>
            BigInt(group.minimum) > 1n &&
            BigInt(group.minimum) <=
              BigInt(
                v.choices.filter(
                  (row) =>
                    BigInt(row.maximum) > 0n &&
                    row.attackers.includes(group.attacker),
                ).length,
              ),
        )
      );
    case "prevention":
      return total(v.attempts.map((x) => x.maximum)) >= BigInt(v.required);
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
  }).refine(p => p.rules?.every(r => !("values" in r) || !r.values.length ||
    (!p.hidden && r.values.length === p.candidates.length)) ?? true),
  z.strictObject({
    kind: z.literal("players"),
    seats: z.array(identifierSchema).max(6).refine((xs) => uniquePlayerValues(xs, (x) => x)),
    minimum: z.number().int().min(0).max(6),
    maximum: z.number().int().min(0).max(6),
  }),
  z.strictObject({
    kind: z.literal("options"),
    options: z.array(playerOptionSchema).max(PLAYER_ITEMS),
    minimum: z.number().int().min(0).max(255),
    maximum: z.number().int().min(0).max(255),
    allowRepeat: z.boolean(),
  }),
  z.strictObject({
    kind: z.literal("number"),
    minimum: rulesIntegerSchema,
    maximum: rulesIntegerSchema,
  }),
  z.strictObject({
    kind: z.literal("card-name"),
    nonlandOnly: z.boolean(),
  }),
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
const hasTarget = (xs: readonly PlayerTarget[], x: PlayerTarget): boolean =>
  xs.some((t) => playerTargetKey(t) === playerTargetKey(x));
/** Members must share a defender and satisfy one banding rule together. */
export function validAttackBand(
  choices: readonly z.infer<typeof attacker>[],
  members: readonly { attacker: string; defender: PlayerTarget }[],
): boolean {
  const first = members[0];
  if (!first || !members.every(m => playerTargetKey(m.defender) === playerTargetKey(first.defender))) return false;
  const attackers = choices.filter(c => members.some(m => m.attacker === c.attacker));
  if (attackers.length !== members.length) return false;
  const banders = attackers.filter(c => c.banding).length;
  if (banders && members.length - banders <= 1) return true;
  const key = (quality: z.infer<typeof bandQuality>) =>
    typeof quality === "string" ? quality : "subtype:" + quality["creature-subtype"];
  return attackers.some(leader => leader.bandsWithOther?.some(quality =>
    attackers.every(c => c.bandQualities?.some(match => key(match) === key(quality)))));
}

/** Expanded slots of the same divided clause share one total. */
export function validTargetSlots(
  slots: readonly z.infer<typeof playerTargetSlotDomainSchema>[],
  selected: readonly PlayerTarget[][],
  shares: readonly number[],
): boolean {
  if (slots.length !== selected.length) return false;
  let divided = 0;
  let total = 0;
  for (const [i, slot] of slots.entries()) {
    const chosen = selected[i]!;
    if (chosen.length < slot.minimum || chosen.length > slot.maximum ||
        !uniquePlayerValues(chosen, playerTargetKey) ||
        !chosen.every((target) => hasTarget(slot.targets, target))) return false;
    if (slot.divisionTotal !== undefined) {
      divided += chosen.length;
      total = slot.divisionTotal;
    }
  }
  return shares.length === divided && (!divided || (shares.every(n => Number.isSafeInteger(n) && n > 0) &&
    shares.reduce((sum, n) => sum + n, 0) === total));
}

function allows(
  d: PlayerDomain,
  r: PlayerChoice,
  extra: readonly string[],
): boolean {
  switch (d.kind) {
    case "prompt-choice": {
      if (r.kind !== "prompt-choice") return false;
      const p = d.prompt;
      const rep = r.reply;
      if (p.kind === "objects" && rep.kind === "objects") {
        return BigInt(rep.objects.length) >= BigInt(p.minimum) && BigInt(rep.objects.length) <= BigInt(p.maximum)
          && uniquePlayerValues(rep.objects, (x) => x)
          && rep.objects.every((h) => p.candidates.includes(h));
      }
      if (p.kind === "players" && rep.kind === "players") {
        return rep.seats.length >= p.minimum && rep.seats.length <= p.maximum
          && uniquePlayerValues(rep.seats, (x) => x)
          && rep.seats.every((s) => p.seats.includes(s));
      }
      if (p.kind === "options" && rep.kind === "options") {
        return rep.options.length >= p.minimum && rep.options.length <= p.maximum
          && (p.allowRepeat || uniquePlayerValues(rep.options, (x) => x))
          && rep.options.every((h) => p.options.some((o) => o.handle === h));
      }
      if (p.kind === "number" && rep.kind === "number") {
        return BigInt(rep.value) >= BigInt(p.minimum) && BigInt(rep.value) <= BigInt(p.maximum);
      }
      if (p.kind === "card-name" && rep.kind === "card-name") {
        return rep.name.trim().length > 0;
      }
      if ((p.kind === "text" || p.kind === "artist") && rep.kind === "text") {
        return rep.value.trim().length > 0;
      }
      if (p.kind === "artist-excluding" && rep.kind === "text") {
        const trimmed = rep.value.trim();
        return trimmed.length > 0 && trimmed.toLowerCase() !== p.excluded.trim().toLowerCase();
      }
      if (p.kind === "partition" && rep.kind === "partition") {
        if (rep.piles.length !== p.pileCount) return false;
        if (!rep.piles.every((pile) => pile.length >= p.minPerPile)) return false;
        const flat = rep.piles.flat();
        return flat.length === p.candidates.length
          && uniquePlayerValues(flat, (x) => x)
          && flat.every((h) => p.candidates.includes(h));
      }
      if (p.kind === "distribute" && rep.kind === "distribution") {
        let sum = 0;
        const seen = new Set<string>();
        for (const [handle, share] of rep.allocations) {
          if (!p.candidates.includes(handle) || seen.has(handle)) return false;
          seen.add(handle);
          sum += share;
        }
        return sum === p.total;
      }
      if (p.kind === "targets" && rep.kind === "targets") {
        return BigInt(rep.targets.length) >= BigInt(p.minimum)
          && BigInt(rep.targets.length) <= BigInt(p.maximum)
          && uniquePlayerValues(rep.targets, playerTargetKey)
          && rep.targets.every((t) => hasTarget(p.candidates, t));
      }
      return false;
    }
    case "split-cast": {
      if (r.kind==="decline") return true;
      const face="face" in r && r.face==="split-right" ? d.right : d.left;
      return face!==null && allows(face,r,extra);
    }
    case "adventure-cast": {
      if (r.kind === "decline") return true;
      const face = "adventure" in r && r.adventure ? d.adventure : d.normal;
      return face !== null && allows(face, r, extra);
    }
    case "trigger-modes":
      if (r.kind !== "trigger-modes" || r.modes.length < d.minimum || r.modes.length > d.maximum) return false;
      return (Boolean(d.allowRepeat) || uniquePlayerValues(r.modes, (choice) => String(choice.mode)))
        && (!d.distinctTargets || uniquePlayerValues(r.modes.flatMap((mode) => mode.target === null ? (mode.targets ?? []) : [mode.target]), playerTargetKey))
        && r.modes.every((choice) => {
          const mode = d.modes.find((offered) => offered.index === choice.mode);
          if (!mode) return false;
          const selected = choice.targets ?? [];
          if (mode.multiple) {
            const [minimum, maximum] = mode.multiple;
            return choice.target === null && selected.length >= minimum && selected.length <= maximum
              && uniquePlayerValues(selected, playerTargetKey)
              && selected.every((value) => hasTarget(mode.targets, value));
          }
          return selected.length === 0 && (choice.target === null ? !mode.targetRequired : mode.targetRequired && hasTarget(mode.targets, choice.target));
        });
    case "impulse-cast": {
      if (r.kind === "decline") return true;
      if (r.kind !== "impulse-cast" || (r.chosenX !== undefined && !d.allowsX) || (r.useAlternative && !d.allowsAlternative)) return false;
      const modes = r.modes ?? [];
      const permanentTargets = r.permanentTargets ?? [];
      const fixedTargets = r.fixedTargets ?? [];
      const slotTargets = r.slotTargets ?? [];
      const targetDivision = r.targetDivision ?? [];
      const permDivTotal = d.permanentTargets?.divisionTotal;
      if (permDivTotal !== undefined) {
        if (
          targetDivision.length !== permanentTargets.length ||
          targetDivision.some((share) => share === 0) ||
          targetDivision.reduce((sum, share) => sum + share, 0) !== permDivTotal
        ) {
          return false;
        }
      } else if (!d.targetSlots && targetDivision.length > 0) {
        return false;
      }
      const hybridChoices = r.hybridChoices ?? [];
      const hybridSymbols = d.hybridSymbols ?? [];
      if (
        hybridChoices.length > 0 &&
        (r.useAlternative ||
          hybridChoices.length !== hybridSymbols.length ||
          hybridChoices.some(
            (choice, i) => choice === "third" && !hybridSymbols[i]?.phyrexian,
          ))
      ) {
        return false;
      }
      if (r.useAlternative && d.alternativeTargetless) return r.target === null && modes.length === 0 && permanentTargets.length === 0 && fixedTargets.length === 0 && slotTargets.length === 0 && targetDivision.length === 0;
      if (d.targetSlots) {
        return (
          r.target === null &&
          modes.length === 0 &&
          permanentTargets.length === 0 &&
          fixedTargets.length === 0 &&
          validTargetSlots(d.targetSlots, slotTargets, targetDivision)
        );
      }
      if (slotTargets.length > 0) return false;
      if (d.fixedTargets) return r.target === null && modes.length === 0 && permanentTargets.length === 0 && fixedTargets.length === d.fixedTargets.length && fixedTargets.every((target,i)=>hasTarget(d.fixedTargets![i]!, target));
      if (fixedTargets.length > 0) return false;
      if (d.permanentTargets) return r.target === null && modes.length === 0 && permanentTargets.length >= d.permanentTargets.minimum && permanentTargets.length <= d.permanentTargets.maximum && uniquePlayerValues(permanentTargets,playerTargetKey) && permanentTargets.every(target=>hasTarget(d.permanentTargets!.targets,target));
      if (permanentTargets.length > 0) return false;
      if (!d.modes) return modes.length === 0 && (r.target === null ? !d.targetRequired : d.targetRequired && hasTarget(d.targets,r.target));
      const entwined = (r.additional ?? []).some((cost) => cost.index === d.modes?.entwineIndex && BigInt(cost.times) === 1n);
      const min = entwined ? d.modes.modes.length : d.modes.minimum;
      const max = entwined ? d.modes.modes.length : d.modes.maximum;
      if (r.target !== null || modes.length < min || modes.length > max || (!d.modes.allowRepeat && !uniquePlayerValues(modes,x=>String(x.mode)))) return false;
      return modes.every(choice => { const mode = d.modes?.modes.find(m=>m.index===choice.mode); if (!mode) return false; const selected=choice.targets ?? [];
        if (mode.multiple) return choice.target===null && selected.length>=mode.multiple[0] && selected.length<=mode.multiple[1] && selected.every((target)=>hasTarget(mode.targets,target));
        return selected.length===0 && (choice.target===null ? !mode.targetRequired : mode.targetRequired && hasTarget(mode.targets,choice.target)); });
    }
    case "madness-cast":
    case "cascade-cast":
    case "rebound-cast":
    case "suspended-cast":
      if (r.kind === "decline") return true;
      if (r.kind !== "madness-cast" && r.kind !== "suspend-cast" &&
          r.kind !== "cascade-cast" && r.kind !== "rebound-cast") return false;
      return r.kind === (d.kind === "suspended-cast" ? "suspend-cast" : d.kind) &&
        (r.chosenX === undefined || !!d.allowsX) &&
        (r.target === null ? !d.targetRequired : d.targetRequired && hasTarget(d.targets, r.target)) &&
        validTargetSlots(d.targetSlots ?? [], r.slotTargets ?? [], r.targetDivision ?? []);
    case "library-search": {
      if (d.mode === "hand-graveyard") {
        if (r.kind !== "search-hand-graveyard") return false;
        const chosen = [r.hand, r.graveyard].filter((value): value is string => value !== null);
        return chosen.length === Math.min(2, d.eligible.length) && (chosen.length === 0 || r.hand !== null) && uniquePlayerValues(chosen, (value) => value) && chosen.every((value) => d.eligible.some((option) => option.handle === value));
      }
      if (d.mode === "battlefield-or-hand") {
        if (r.kind !== "search-to-destination") return false;
        return r.object === null
          ? !d.required && !r.battlefield
          : d.eligible.some((option) => option.handle === r.object);
      }
      if (r.kind !== "objects" && r.kind !== "search-with-entry-colors" && r.kind !== "search-with-entry-choices") return false;
      const colors = r.kind === "objects" ? [] : r.colors;
      const reveals = r.kind === "search-with-entry-choices" ? r.reveals : [];
      const entering = d.mode === "battlefield-then-hand" ? r.objects.slice(0, 1) : r.objects;
      const offers = d.entryColorOffers ?? [];
      const revealOffers = d.entryRevealOffers ?? [];
      return (!d.required || r.objects.length > 0) &&
        r.objects.length <= (d.mode === "divide-pile" ? 5 : (d.mode === "hand-batch" || d.mode === "exile-batch") ? (d.maximum ?? 3) : d.mode && d.mode !== "single" && d.mode !== "look-top" && d.mode !== "explore" ? 2 : 1) &&
        r.objects.every((h) => d.eligible.some((option) => option.handle === h)) &&
        colors.every((choice) => entering.includes(choice.object) && offers.some((offer) => offer.object === choice.object && offer.colors.some((color) => color === choice.color))) &&
        reveals.every((choice) => entering.includes(choice.object) && revealOffers.some((offer) => offer.object === choice.object && (choice.card === null || offer.cards.includes(choice.card))));
    }
    case "library-top": {
      if (r.kind === "scry") {
        const all = [...r.top, ...r.bottom];
        return all.length === d.inspected.length
          && uniquePlayerValues(all, (x) => x)
          && all.every((h) => d.inspected.some((option) => option.handle === h));
      }
      if (r.kind === "surveil") {
        const all = [...r.top, ...r.graveyard];
        return all.length === d.inspected.length
          && uniquePlayerValues(all, (x) => x)
          && all.every((h) => d.inspected.some((option) => option.handle === h));
      }
      return false;
    }
    case "options":
      return (
        r.kind === "option" &&
        (d.options.some((x) => x.handle === r.option) ||
          (d.query !== null && extra.includes(r.option)))
      );
    case "objects":
      return (
        r.kind === "objects" &&
        BigInt(r.objects.length) >= BigInt(d.minimum) &&
        BigInt(r.objects.length) <= BigInt(d.maximum) &&
        r.objects.every((x) => d.objects.includes(x)) &&
        (!d.untapConstraints || untapSelectionIssue(d.untapConstraints, r.objects) === null)
      );
    case "ordering":
      return (
        r.kind === "ordering" &&
        r.ordered.length === d.objects.length &&
        r.ordered.every((x) => d.objects.includes(x))
      );
    case "counter-removal":
      return r.kind === "counter-removal"
        && r.counters.reduce((total, entry) => total + entry.count, 0) <= d.maximum
        && r.counters.every((entry) => d.available.some((available) => available.kind === entry.kind && available.count >= entry.count));
    case "number":
      return (
        r.kind === "number" &&
        BigInt(r.value) >= BigInt(d.minimum) &&
        BigInt(r.value) <= BigInt(d.maximum)
      );
    case "target-list": {
      if (r.kind !== "target-list") return false;
      const slotTargets = r.slotTargets ?? [];
      if (d.targetSlots !== undefined) {
        return !r.targets.length && validTargetSlots(d.targetSlots, slotTargets, r.targetDivision ?? []);
      }
      if (slotTargets.length || r.targetDivision?.length) return false;
      if (
        BigInt(r.targets.length) < BigInt(d.minimum) ||
        BigInt(r.targets.length) > BigInt(d.maximum)
      ) {
        return false;
      }
      const secondary = d.secondaryTargets ?? [];
      if (secondary.length === 0) {
        return (
          uniquePlayerValues(r.targets, playerTargetKey) &&
          r.targets.every((value) => hasTarget(d.targets, value))
        );
      }
      const first = r.targets[0];
      if (!first || !hasTarget(d.targets, first)) return false;
      const rest = r.targets.slice(1);
      return (
        rest.length === 0 ||
        secondary.some(
          (group) =>
            playerTargetKey(group.primary) === playerTargetKey(first) &&
            rest.every((value) => hasTarget(group.targets, value)),
        )
      );
    }
    case "targets":
      return r.kind === "target" && hasTarget(d.targets, r.target);
    case "legend":
      return (
        r.kind === "legend" &&
        d.conflicts.some(
          (x) => x.conflict === r.conflict && x.objects.includes(r.keep),
        )
      );
    case "attack-cost": {
      if (r.kind === "decline" || r.kind === "redeclare-keeping-mana") return true;
      if (r.kind === "redeclare-reversing-mana") {
        const issued = d.activations ?? [];
        const selected = new Set(r.activations);
        return selected.size === r.activations.length && r.activations.every(id => issued[id]?.reversible) &&
          issued.every(a => selected.has(a.id) || a.dependsOn.every(id => !selected.has(id)));
      }
      if (r.kind !== "pay-attack-cost") return false;
      const white=BigInt(d.whitePhyrexian) - BigInt(r.lifeSymbols);
      return white >= 0n && manaAmount(r.payment.spend,"white") >= white && total(r.payment.spend.map(x=>x.amount)) === BigInt(d.generic) + white;
    }
    case "payment":
      return r.kind === "decline"
        ? d.allowDecline
        : r.kind === "pay" &&
            (d.upTo ? total(r.payment.spend.map(x=>x.amount)) <= BigInt(d.total) : total(r.payment.spend.map(x=>x.amount)) === BigInt(d.total)) &&
            d.minimumSpend.every(
              (x) => manaAmount(r.payment.spend, x.color) >= BigInt(x.amount),
            ) &&
            r.payment.spend.every(
              (x) => BigInt(x.amount) <= manaAmount(d.maximumSpend, x.color),
            );
    case "distribution":
      return (
        r.kind === "distribution" &&
        total(r.allocations.map((x) => x.amount)) === BigInt(d.required) &&
        r.allocations.every(
          (x) =>
            hasTarget(d.targets, x.target) &&
            (BigInt(x.amount) === 0n ||
              BigInt(x.amount) >= BigInt(d.minimumPerTarget)),
        )
      );
    case "attackers":
      if (r.kind === "decline") return d.allowRestart === true;
      return (
        r.kind === "attackers" &&
        [...new Set(r.assignments.flatMap(a => a.band === undefined ? [] : [a.band]))].every(band => {
          const members = r.assignments.filter(a => a.band === band);
          return validAttackBand(d.choices, members);
        }) &&
        (d.cappedDefenders ?? []).every(id=>r.assignments.filter(a=>a.defender.kind === "seat" && a.defender.seatId === id).length<=1) &&
        (d.singleAttacker
          ? r.assignments.length <= 1 && (d.required.length === 0 || r.assignments.some((a) => d.required.includes(a.attacker)))
          : d.required.every((x) => r.assignments.some((a) => a.attacker === x))) &&
        r.assignments.every((a) =>
          d.choices.some(
            (c) =>
              c.attacker === a.attacker && hasTarget(c.defenders, a.defender),
          ),
        )
      );
    case "blockers":
      if (r.kind === "decline") return d.allowRestart === true;
      return (
        r.kind === "blockers" &&
        (!d.singleBlocker || r.assignments.filter((a) => a.attackers.length > 0).length <= 1) &&
        d.required.every((x) => r.assignments.some((a) => a.blocker === x)) &&
        (d.minimumIfBlocked ?? []).every((group) => {
          const assigned = r.assignments.filter((row) =>
            row.attackers.includes(group.attacker),
          ).length;
          return assigned === 0 || BigInt(assigned) >= BigInt(group.minimum);
        }) &&
        r.assignments.every((a) =>
          d.choices.some(
            (c) =>
              c.blocker === a.blocker &&
              BigInt(a.attackers.length) >= BigInt(c.minimum) &&
              BigInt(a.attackers.length) <= BigInt(c.maximum) &&
              a.attackers.every((x) => c.attackers.includes(x)),
          ),
        )
      );
    case "combat-damage":
      return (
        r.kind === "combat-damage" &&
        r.assignments.every((a) =>
          d.sources.some(
            (s) => s.source === a.source && hasTarget(s.targets, a.target),
          ),
        ) &&
        d.sources.every((s) => {
          const assigned = r.assignments.filter(
            (row) => row.source === s.source,
          );
          return (
            total(assigned.map((row) => row.amount)) === BigInt(s.total) &&
            (!s.singleRecipientOnly || assigned.length <= 1) &&
            (!assigned.some(
              ({ target, amount }) => BigInt(amount) > 0n && (target.kind === "seat" ||
                (target.kind === "object" && target.handle === s.defendingObject)),
            ) ||
              (s.trampleLethal ?? []).every(
                (minimum) =>
                  BigInt(minimum.amount) === 0n ||
                  assigned.some(
                    (row) =>
                      row.target.kind === "object" &&
                      row.target.handle === minimum.blocker &&
                      BigInt(row.amount) >= BigInt(minimum.amount),
                  ),
              ))
          );
        })
      );
    case "prevention":
      return (
        r.kind === "prevention" &&
        total(r.allocations.map((x) => x.amount)) === BigInt(d.required) &&
        r.allocations.every((a) =>
          d.attempts.some(
            (s) =>
              s.attempt === a.attempt && BigInt(a.amount) <= BigInt(s.maximum),
          ),
        )
      );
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
        case "targets":
          return d.domain.prompt.candidates.every(target);
        default:
          return true;
      }
    default:
      return true;
  }
}
