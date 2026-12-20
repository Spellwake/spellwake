import { isKnownManaSymbolToken } from "@spellwake/card-renderer/mana-symbols";
import type { PlayerDomain } from "@spellwake/application-contracts";
import { manaSymbols } from "./seat-counters";

const symbols = Object.values(manaSymbols);

/** Use printed cost notation for the mana portion and words for life.
 * Keep unusually large taxes bounded even if the prompt cannot be paid. */
export function attackCostLabel(generic: number, white: number, life: number | bigint) {
  const token = `{${generic}}`;
  const genericCost = generic === 0
    ? ""
    : isKnownManaSymbolToken(token) ? token : `${generic} generic mana`;
  const whiteCost = white > 10 ? `${white} × {W}` : "{W}".repeat(white);
  const parts = genericCost.endsWith("}") && whiteCost.startsWith("{")
    ? [genericCost + whiteCost]
    : [genericCost, whiteCost].filter(Boolean);
  if (life > 0) parts.push(`${life} life`);
  const cost = parts.length === 3 ? `${parts[0]}, ${parts[1]}, and ${parts[2]}` : parts.join(" and ");
  return `Pay ${cost || "{0}"}`;
}

type CombatCost = Extract<PlayerDomain, { kind: "attack-cost" }>;

export function combatPaymentLabel(domain: CombatCost, paid: number): string {
  const generic = Number(domain.generic);
  const white = Number(domain.whitePhyrexian) - paid;
  const life = BigInt(domain.life ?? "0") + BigInt(paid) * 2n;
  const labels = generic || white || life ? [attackCostLabel(generic, white, life)] : [];
  for (const { kind, count } of domain.extraCosts ?? []) {
    const permanents = count === 1 ? "a permanent" : `${count} permanents`;
    labels.push(kind === "tap" ? `Tap ${permanents}`
      : kind === "sacrifice" ? `Sacrifice ${permanents}`
        : `Return ${permanents} to hand`);
  }
  return labels.join(" · ");
}

/** Undoing a source must also undo later activations that spent its mana.
 * Keeping an activation keeps all of its dependencies. */
export function toggleReversal(domain: CombatCost, selected: number[], id: number): number[] | null {
  const issued = domain.activations ?? [];
  if (!issued[id]?.reversible) return null;
  const next = new Set(selected);
  if (next.has(id)) {
    next.delete(id);
    for (let i = issued.length - 1; i >= 0; i--) {
      if (!next.has(i)) for (const dependency of issued[i]!.dependsOn) next.delete(dependency);
    }
  } else {
    next.add(id);
    for (const activation of issued) {
      if (activation.dependsOn.some((dependency) => next.has(dependency))) {
        if (!activation.reversible) return null;
        next.add(activation.id);
      }
    }
  }
  return [...next].sort((a, b) => a - b);
}

/** Look up a server color or its printed symbol in canonical WUBRG order. */
export function decisionMana(color: string) {
  return symbols.find(
    (m) =>
      m.symbol === color.toUpperCase() ||
      m.label.toLowerCase() ===
        color.toLowerCase().replace("colourless", "colorless") + " mana",
  );
}

export function manaOrder(a: string, b: string) {
  return (
    symbols.findIndex((m) => m === decisionMana(a)) -
    symbols.findIndex((m) => m === decisionMana(b))
  );
}

/** Only the first *offered* color is sent. Display order never changes the response. */
export function splitManaRows(
  colors: readonly string[],
  value: string,
  minimum: string,
  maximum: string,
) {
  const first = BigInt(value);
  const low = BigInt(minimum);
  const total = BigInt(maximum);
  return colors
    .map((color, index) => {
      const amount = index === 0 ? first : total - first;
      function change(delta: 1 | -1) {
        const result = first + BigInt(index === 0 ? delta : -delta);
        return result < low || result > total ? null : result.toString();
      }
      return { color, index, amount, less: change(-1), more: change(1) };
    })
    .sort((a, b) => manaOrder(a.color, b.color));
}

export function decisionManaCost(color: string, amount = 1) {
  const symbol = "{" + decisionMana(color)?.symbol + "}";
  return amount > 10 ? amount + " × " + symbol : symbol.repeat(amount);
}
