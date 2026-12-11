/** Supplied by the play build from the packaged 60 by 70 SVG. */
declare const __SPELLWAKE_PATHS__: readonly [string, string, string, string] | null;

function createPaths() {
  if (!__SPELLWAKE_PATHS__) return null;
  const [upper, upperEdge, lower, lowerEdge] = __SPELLWAKE_PATHS__;
  return {
    upper: new Path2D(upper),
    upperEdge: new Path2D(upperEdge),
    lower: new Path2D(lower),
    lowerEdge: new Path2D(lowerEdge),
  };
}

let paths: ReturnType<typeof createPaths> | undefined;

/** Share the same geometry across the color, metallic, roughness and dice passes. */
export function spellwakePaths(): ReturnType<typeof createPaths> {
  if (paths === undefined) paths = createPaths();
  return paths;
}
