/** A list longer than this gets a filter, so nobody scrolls 200 creature types. */
export const UNFILTERED_CHOICES = 8;

const fold = (text: string) =>
  text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim();

/** Names starting with the query lead, then later words, then any other match. */
function rank(label: string, query: string): number {
  const at = label.indexOf(query);
  if (at <= 0) return at;
  return label.split(/[\s\-/,]+/).some((word) => word.startsWith(query)) ? 1 : 2;
}

export function filterChoices<T extends { label: string }>(
  choices: readonly T[],
  query: string,
): readonly T[] {
  const wanted = fold(query);
  if (!wanted) return choices;
  return choices
    .map((choice) => ({ choice, order: rank(fold(choice.label), wanted) }))
    .filter(({ order }) => order >= 0)
    .sort((a, b) => a.order - b.order)
    .map(({ choice }) => choice);
}