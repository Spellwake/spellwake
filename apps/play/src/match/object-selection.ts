import type { PlayerObject } from "@spellwake/application-contracts";
import type { PromptSubDomain } from "./decision-drafts";

type Prompt = PromptSubDomain<"objects">;

// A multitype card may use any one of its types. Give an earlier card a
// different type when a later card has only that one possibility.
function assignDistinctTypes(types: readonly (readonly string[])[]): boolean {
  const assigned = new Map<string, number>();
  function assign(index: number, visited: Set<string>): boolean {
    for (const type of types[index]!) {
      if (visited.has(type)) continue;
      visited.add(type);
      const other = assigned.get(type);
      if (other === undefined || assign(other, visited)) {
        assigned.set(type, index);
        return true;
      }
    }
    return false;
  }
  return types.every((_, index) => assign(index, new Set()));
}

function sum(values: readonly string[]) {
  return values.reduce((total, value) => total + BigInt(value), 0n);
}

/** A minimum can be reached later, and a negative power can reduce a total.
 * Only block a partial group for conflicts that more picks cannot repair. */
export function canSelectObject(
  prompt: Prompt,
  selected: readonly string[],
  handle: string,
  objects: ReadonlyMap<string, PlayerObject>,
) {
  if (selected.includes(handle)) return true;
  const max = Number(prompt.maximum);
  if (!max || (max > 1 && selected.length >= max)) return false;
  if (!prompt.rules?.length || prompt.hidden) return true;
  const next = max === 1 ? [handle] : [...selected, handle];
  const complete = next.length === max || next.length === prompt.candidates.length;
  return selectionRules(prompt, next, objects, !complete).valid;
}

/** Check only disclosed facts. A private choice must never become a way
 * to probe hidden card identities via disabled buttons or changing totals. */
export function selectionRules(
  prompt: Prompt,
  selected: readonly string[],
  objects: ReadonlyMap<string, PlayerObject>,
  partial = false,
) {
  if (!prompt.rules?.length) return { valid: true, label: "" };
  const cards = prompt.hidden ? [] : selected.map(handle => objects.get(handle));
  const types = cards.flatMap(card => card?.publicProperties ? [card.publicProperties.cardTypes] : []);
  const powers = cards.flatMap(card => {
    const power = card?.publicProperties?.power;
    return power == null ? [] : [power];
  });
  const totalPower = powers.length === selected.length ? sum(powers) : null;
  const count = selected.length;
  let valid = true;
  const labels = prompt.rules.map(rule => {
    switch (rule.kind) {
      case "distinct-names": {
        const seen = new Set<string>();
        for (const card of cards) {
          if (card?.identity.kind !== "known") continue;
          for (const name of card.identity.currentNames) {
            if (seen.has(name)) valid = false;
            seen.add(name);
          }
        }
        return "Different names";
      }
      case "distinct-powers":
        if (new Set(powers).size !== powers.length) valid = false;
        return "Different powers";
      case "shared-card-type":
        if (types.length > 1 && !types[0]!.some(type => types.every(row => row.includes(type)))) valid = false;
        return "Share a card type";
      case "distinct-card-types":
        if (types.length > 1 && !assignDistinctTypes(types)) valid = false;
        return "One different card type per card";
      case "min-distinct-card-types": {
        const distinct = new Set(types.flat()).size;
        if (!partial && count && types.length === count && distinct < rule.minimum) valid = false;
        return "At least " + rule.minimum + " card types";
      }
      case "distinct-mana-values":
      case "max-total-mana-value": {
        const values = prompt.hidden ? [] : selected.flatMap(handle => {
          const value = rule.values[prompt.candidates.indexOf(handle)];
          return value === undefined ? [] : [value];
        });
        if (rule.kind === "distinct-mana-values") {
          if (new Set(values).size !== values.length) valid = false;
          return "Different mana values";
        }
        const total = values.length === count ? sum(values) : null;
        if (total !== null && total > BigInt(rule.maximum)) valid = false;
        return "Mana value " + (total === null ? "" : total + " · ") + "max " + rule.maximum;
      }
      case "min-total-power":
        if (!partial && totalPower !== null && totalPower < BigInt(rule.minimum)) valid = false;
        return "Power " + (totalPower === null ? "" : totalPower + " · ") + "min " + rule.minimum;
      case "max-total-power":
        if (count && totalPower !== null && totalPower > BigInt(rule.maximum)) {
          const canReduce = partial && prompt.candidates.some(handle => {
            if (selected.includes(handle)) return false;
            const power = objects.get(handle)?.publicProperties?.power;
            return power == null || BigInt(power) < 0n;
          });
          if (!canReduce) valid = false;
        }
        return "Power " + (totalPower === null ? "" : totalPower + " · ") + "max " + rule.maximum;
    }
  });
  return { valid, label: labels.join(" · ") };
}
