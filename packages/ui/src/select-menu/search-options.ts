import type { SelectOption } from "./SelectMenu";

/** For growing lists, count choices without catch-all rows or commands. */
export function isLongOptionList(choiceCount: number): boolean {
  return choiceCount >= 10;
}

function normalize(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/['’]/g, "")
    .replace(/[^\p{L}\p{M}\p{N}]+/gu, " ")
    .trim();
}

/** Search display text and explicit aliases only. Values can be opaque IDs. */
export function filterSelectOptions(
  options: readonly SelectOption[],
  query: string,
): readonly SelectOption[] {
  const needle = normalize(query);
  if (!needle) return options;
  const compact = needle.replaceAll(" ", "");
  const tokens = needle.split(" ");
  const matches: { option: SelectOption; score: number }[] = [];
  const actions: SelectOption[] = [];

  for (const option of options) {
    if (option.action) {
      actions.push(option);
      continue;
    }
    const label = normalize(option.label);
    const aliases = normalize(option.keywords ?? "");
    const flatLabel = label.replaceAll(" ", "");
    const flat = flatLabel + " " + aliases.replaceAll(" ", "");
    if (
      !tokens.every((token) => flat.includes(token)) &&
      !(compact.length >= 3 && flat.includes(compact))
    )
      continue;

    const score =
      flatLabel === compact
        ? 4
        : aliases === needle
          ? 3
          : flatLabel.startsWith(compact)
            ? 2
            : flatLabel.includes(compact)
              ? 1
              : 0;
    matches.push({ option, score });
  }
  return [
    ...matches.sort((a, b) => b.score - a.score).map(({ option }) => option),
    ...actions,
  ];
}
