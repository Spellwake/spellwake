import { manaSymbols } from "./seat-counters";

const symbols = Object.values(manaSymbols);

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
