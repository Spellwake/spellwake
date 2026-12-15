/** Use printed effects only for a complete, unambiguous set of bullet points.
 * Offers can be reordered or omit modes. Never infer a partial mapping. */
export function printedModeLabels(
  rules: string | undefined,
  modes: readonly { index: number }[] | undefined,
): ReadonlyMap<number, string> {
  if (!rules || !modes?.length) return new Map();
  const effects = rules.split(/\r?\n/).flatMap((line) => {
    const text = /^\s*•\s+(.+?)\s*$/.exec(line)?.[1];
    return text ? [text] : [];
  });
  if (
    effects.length !== modes.length ||
    modes.some(({ index }) => !effects[index]) ||
    new Set(modes.map(({ index }) => index)).size !== modes.length
  )
    return new Map();
  return new Map(effects.map((effect, index) => [index, effect]));
}
