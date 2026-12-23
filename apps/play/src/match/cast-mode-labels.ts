function printedEffects(rules: string) {
  return rules.split(/\r?\n/).flatMap((line) => {
    const text = /^\s*•\s+(.+?)\s*$/.exec(line)?.[1];
    return text ? [text] : [];
  });
}

/** An immediate cast prompt numbers options by printed position. Missing
 * numbers are legal. Never infer an index from the compact offer order. */
export function promptModeLabels(
  rules: string | undefined,
  options: readonly { label: string }[],
): readonly string[] | undefined {
  if (!rules || !options.length) return;
  // Multiple independent lists cannot be matched to a single prompt.
  if (rules.split(/\r?\n/).filter((line, i, lines) =>
    /^\s*•/.test(line) && !/^\s*•/.test(lines[i - 1] ?? ""),
  ).length !== 1) return;
  const effects = printedEffects(rules);
  const names = options.map(({ label }) => {
    const printed = /^Mode ([1-9]\d*)$/.exec(label)?.[1];
    return printed ? effects[Number(printed) - 1] : undefined;
  });
  if (new Set(options.map((o) => o.label)).size !== names.length) return;
  return names.every((name): name is string => !!name) ? names : undefined;
}

/** Use printed effects only for a complete, unambiguous set of bullet points.
 * Offers can be reordered or omit modes. Never infer a partial mapping. */
export function printedModeLabels(
  rules: string | undefined,
  modes: readonly { index: number }[] | undefined,
): ReadonlyMap<number, string> {
  if (!rules || !modes?.length) return new Map();
  const effects = printedEffects(rules);
  if (
    effects.length !== modes.length ||
    modes.some(({ index }) => !effects[index]) ||
    new Set(modes.map(({ index }) => index)).size !== modes.length
  )
    return new Map();
  return new Map(effects.map((effect, index) => [index, effect]));
}
