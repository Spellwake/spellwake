import { isKnownManaSymbolToken } from "@spellwake/card-renderer/mana-symbols";
import { manaSymbols } from "./seat-counters";

const symbols = Object.values(manaSymbols);

/** Use printed cost notation for the mana portion and words for life.
 * Keep unusually large taxes bounded even if the prompt cannot be paid. */
export function attackCostLabel(generic: number, white: number, life: number) {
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
