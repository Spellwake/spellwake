import { usesResolutionCasting } from "./decision-routing";
import type {
  PlayerDomain,
  PlayerDecision,
  PlayerObject,
  PlayerTarget,
} from "@spellwake/application-contracts";
import {
  modeRange,
  castFacePrice,
  type castFaceReply,
  type ResolutionCastDraft,
  type CastFaceDomain,
} from "./decision-drafts";
import type { TargetDraft } from "./target-list";
import type { DecisionManaSource } from "./action-wiring";

/** Use only this decision's visible spell. A singleton object choice alone
 * can also mean sacrifice, return, reveal or another unrelated action. */
export function immediateSpell(
  { castingSource, domain }: Pick<PlayerDecision, "castingSource" | "domain">,
  objects: readonly PlayerObject[],
) {
  if (!castingSource || domain.kind !== "prompt-choice") return;
  const prompt = domain.prompt;
  if (prompt.kind === "objects") {
    if (domain.category !== "generic" || prompt.hidden || prompt.candidates.length !== 1 ||
        prompt.candidates[0] !== castingSource || prompt.minimum !== "0" || prompt.maximum !== "1") return;
  } else if (prompt.kind !== "targets" && prompt.kind !== "options") return;
  const card = objects.find(object => object.handle === castingSource);
  if (card?.identity.kind !== "known" || card.faceDown || card.exiledFaceDown ||
      card.foretoldOnTurn !== undefined) return;
  return { handle: castingSource, face: card.identity.characteristics, offer: prompt.kind === "objects" };
}

type List = Extract<PlayerDomain, { kind: "target-list" }>;
type Slot = NonNullable<List["targetSlots"]>[number];

/** Adapt a resolution offer to the ordered picker without losing empty slots or
 * repeated modes. Only the reply adapter needs to know which field to send. */
export function resolutionTargets(
  face: CastFaceDomain,
  draft: ResolutionCastDraft,
) {
  const single = (targets: PlayerTarget[], slotIndex: number): Slot => ({
    slotIndex,
    minimum: 1,
    maximum: 1,
    targets,
  });
  const impulse = face.kind === "impulse-cast" ? face : null;
  if (draft.useAlternative && impulse?.alternativeTargetless) return null;
  let slots: Slot[];
  let chosen: PlayerTarget[][];
  if (face.targetSlots) {
    slots = face.targetSlots;
    chosen = draft.slotTargets;
  } else if (impulse?.fixedTargets) {
    slots = impulse.fixedTargets.map(single);
    chosen = draft.fixedTargets.map((target) => (target ? [target] : []));
  } else if (impulse?.permanentTargets) {
    slots = [{ slotIndex: 0, ...impulse.permanentTargets }];
    chosen = [draft.permanentTargets];
  } else if (impulse?.modes) {
    slots = draft.modes.map(({ mode }, slotIndex) => {
      const option = impulse.modes!.modes.find(
        (entry) => entry.index === mode,
      )!;
      const [minimum, maximum] = modeRange(option);
      return { slotIndex, minimum, maximum, targets: option.targets };
    });
    chosen = draft.modes.map((entry) => [...entry.targets]);
  } else if (face.targetRequired) {
    slots = [single(face.targets, 0)];
    chosen = [draft.target ? [draft.target] : []];
  } else return null;
  if (!slots.some((slot) => slot.maximum > 0)) return null;
  const domain: List = {
    kind: "target-list",
    targets: [],
    targetSlots: slots,
    minimum: String(slots.reduce((sum, row) => sum + row.minimum, 0)),
    maximum: String(slots.reduce((sum, row) => sum + row.maximum, 0)),
  };
  const selection: TargetDraft = {
    chosen,
    ...(draft.targetDivision.length && { shares: draft.targetDivision }),
  };
  function update(
    picks: PlayerTarget[][],
    targetDivision: ResolutionCastDraft["targetDivision"],
  ): ResolutionCastDraft {
    if (face.targetSlots)
      return { ...draft, slotTargets: picks, targetDivision };
    if (impulse?.fixedTargets)
      return { ...draft, fixedTargets: picks.map((row) => row[0] ?? null) };
    if (impulse?.permanentTargets)
      return { ...draft, permanentTargets: picks[0] ?? [], targetDivision };
    if (impulse?.modes)
      return {
        ...draft,
        modes: draft.modes.map((entry, i) => ({
          ...entry,
          targets: picks[i] ?? [],
        })),
      };
    return { ...draft, target: picks[0]?.[0] ?? null };
  }
  return { domain, selection, update };
}

type Route = {
  id: string;
  label: string;
  face: CastFaceDomain;
  variant?: Parameters<typeof castFaceReply>[3];
};

export function resolutionRoutes(
  domain: PlayerDomain,
  faceOf: (id: string) => { name: string } | null,
): Route[] {
  if (!usesResolutionCasting(domain)) return [];
  if (domain.kind === "split-cast") {
    const names = faceOf(domain.right.spell)?.name.split(" // ");
    const result: Route[] = [];
    if (domain.left)
      result.push({
        id: "left",
        label: names?.[1] ? names[0]! : "Left half",
        face: domain.left,
        variant: { face: "split-left" },
      });
    result.push({
      id: "right",
      label: names?.[1] ?? "Right half",
      face: domain.right,
      variant: { face: "split-right" },
    });
    return result;
  }
  if (domain.kind === "adventure-cast") {
    const names = faceOf(domain.adventure.spell)?.name.split(" // ");
    const result: Route[] = [];
    if (domain.normal)
      result.push({
        id: "normal",
        label: names?.[0] ?? "Main spell",
        face: domain.normal,
      });
    result.push({
      id: "adventure",
      label: names?.[1] ?? "Adventure",
      face: domain.adventure,
      variant: { adventure: true },
    });
    return result;
  }
  switch (domain.kind) {
    case "impulse-cast":
    case "madness-cast":
    case "suspended-cast":
    case "rebound-cast":
    case "cascade-cast":
      return [
        {
          id: "cast",
          face: domain,
          label: "Cast " + (faceOf(domain.spell)?.name ?? "spell"),
        },
      ];
  }
}

type Stage =
  "cost" | "x" | "modes" | "payment" | { symbol: number } | { row: number };
export function resolutionStages(face: CastFaceDomain, draft: ResolutionCastDraft): Stage[] {
  const result: Stage[] = [];
  const impulse = face.kind === "impulse-cast" ? face : null;
  if (impulse?.allowsAlternative) result.push("cost");
  if (!draft.useAlternative)
    impulse?.hybridSymbols?.forEach((_, symbol) => result.push({ symbol }));
  if (face.allowsX) result.push("x");
  if (
    impulse?.modes &&
    !(draft.useAlternative && impulse.alternativeTargetless)
  )
    result.push("modes");
  resolutionTargets(face, draft)?.domain.targetSlots?.forEach((slot, row) => {
    if (slot.maximum) result.push({ row });
  });
  if (castFacePrice(face, draft)) result.push("payment");
  return result;
}

export function resolutionManaOptions(sources: readonly DecisionManaSource[]) {
  return sources.flatMap(src => (src.castMana ?? []).map((output, i) => ({
    ...src, output, id: JSON.stringify([src.source, src.ability, i]),
  })));
}

type ManaOption = ReturnType<typeof resolutionManaOptions>[number];

/** The same permanent cannot both pay its first colour and its second one.
 * The order of the player's choices is the order of the atomic activations. */
export function toggleResolutionMana(
  sources: readonly ManaOption[], taps: readonly string[], choice: string,
) {
  const selected = sources.find(option => option.id === choice);
  if (!selected) return taps;
  const rest = taps.filter(id =>
    sources.some(option => option.id === id && option.source !== selected.source));
  return taps.includes(choice) ? rest : [...rest, choice];
}

/** Upper bound only. The actual payment must still meet colour requirements. */
export function resolutionXLimit(
  face: CastFaceDomain, draft: ResolutionCastDraft,
  pool: readonly {amount: number}[], sources: readonly ManaOption[],
) {
  const price = (x: string) => {
    const cost = castFacePrice(face, { ...draft, chosenX: x });
    return cost ? cost.generic + cost.required.reduce((sum, [, n]) => sum + n, 0) : 0;
  };
  const fixed = price("0");
  const multiplier = price("1") - fixed;
  if (multiplier <= 0) return Number.MAX_SAFE_INTEGER;
  const outputs = new Map<string, number>();
  for (const option of sources) {
    const amount = option.output.produces.reduce((n, item) => n + Number(item.amount), 0);
    outputs.set(option.source, Math.max(outputs.get(option.source) ?? 0, amount));
  }
  let available = pool.reduce((n, item) => n + item.amount, 0);
  for (const output of outputs.values()) available += output;
  return Math.max(0, Math.floor((Math.min(Number.MAX_SAFE_INTEGER, available) - fixed) / multiplier));
}
