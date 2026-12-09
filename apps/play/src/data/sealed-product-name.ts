/**
 * Removes a redundant leading set name from a sealed product name when the set
 * name is already shown separately (e.g. "Shards of Alara Draft Booster" with
 * set "Shards of Alara" -> "Draft Booster", while "Welcome Deck Green" with
 * set "Star Trek" stays "Welcome Deck Green").
 */
export function stripLeadingSetName(
  setName: string,
  productName: string,
): string {
  const trimmedSet = setName.trim();
  const trimmedProduct = productName.trim();
  if (!trimmedSet || !trimmedProduct) return trimmedProduct;
  if (trimmedProduct.length <= trimmedSet.length) return trimmedProduct;
  if (
    !trimmedProduct.toLowerCase().startsWith(trimmedSet.toLowerCase())
  ) {
    return trimmedProduct;
  }
  const nextChar = trimmedProduct.charAt(trimmedSet.length);
  // Require a word/punctuation boundary so partial word matches (e.g. "Ice" vs "Iceberg") are never stripped.
  if (!/[\s\-–—:/·,]/.test(nextChar)) {
    return trimmedProduct;
  }
  const remainder = trimmedProduct
    .slice(trimmedSet.length)
    .replace(/^[\s\-–—:/·,]+/, "")
    .trim();
  return remainder || trimmedProduct;
}
