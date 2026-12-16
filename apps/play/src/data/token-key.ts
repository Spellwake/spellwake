/** Same key for a materialized token template and its English Scryfall face.
 * The engine appends "Token" to generated names and orders types separately. */
export function tokenKey(name: string, typeLine: string, colors: readonly string[],
  power: string | null, toughness: string | null) {
  const normalize = (s: string) => s.trim().toLowerCase().replaceAll("’", "'");
  const types = normalize(typeLine).split(/\s+—\s+/).map(part =>
    part.split(/\s+/).filter(t => t !== "token").sort().join(" ")).join(":");
  return [normalize(name).replace(/ token$/, ""), types, [...colors].sort().join(""),
    power ?? "", toughness ?? ""].join("|");
}
