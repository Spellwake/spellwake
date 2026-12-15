/**
 * Canonical unlimited basic land printings.
 *
 * Every account has unlimited deckbuilding access to these exact six nonfoil
 * printings. They are non-tradeable and non-listable on the Market. Every
 * other printing, artwork, or foil version of a basic land remains a limited
 * collectible that can be owned, traded, and listed.
 */
export type UnlimitedBasicLandName =
  | "Plains"
  | "Island"
  | "Swamp"
  | "Mountain"
  | "Forest"
  | "Wastes";

export type UnlimitedBasicLandPrinting = {
  readonly name: UnlimitedBasicLandName;
  readonly setCode: string;
  readonly collectorNumber: string;
  readonly finish: "nonfoil";
};

export const UNLIMITED_BASIC_LAND_PRINTINGS: readonly UnlimitedBasicLandPrinting[] =
  [
    { name: "Plains", setCode: "FDN", collectorNumber: "273", finish: "nonfoil" },
    { name: "Island", setCode: "FDN", collectorNumber: "274", finish: "nonfoil" },
    { name: "Swamp", setCode: "FDN", collectorNumber: "276", finish: "nonfoil" },
    {
      name: "Mountain",
      setCode: "FDN",
      collectorNumber: "278",
      finish: "nonfoil",
    },
    { name: "Forest", setCode: "FDN", collectorNumber: "281", finish: "nonfoil" },
    {
      name: "Wastes",
      setCode: "OGW",
      collectorNumber: "183a",
      finish: "nonfoil",
    },
  ] as const;

const normalize = (value: string | null | undefined): string =>
  (value ?? "").trim().toLowerCase();

/**
 * Returns true strictly when a printing matches one of the six canonical
 * unlimited nonfoil basic land printings. Foil versions or alternate sets and
 * collector numbers return false.
 */
export function isUnlimitedBasicLandPrinting(printing: {
  setCode: string | null | undefined;
  collectorNumber: string | null | undefined;
  finish?: string | null | undefined;
}): boolean {
  const finish = normalize(printing.finish ?? "nonfoil");
  if (finish !== "nonfoil") return false;
  const setCode = normalize(printing.setCode);
  const collectorNumber = normalize(printing.collectorNumber);
  if (!setCode || !collectorNumber) return false;
  return UNLIMITED_BASIC_LAND_PRINTINGS.some(
    (entry) =>
      entry.setCode.toLowerCase() === setCode &&
      entry.collectorNumber.toLowerCase() === collectorNumber,
  );
}

/** Looks up the canonical unlimited printing for a basic land name, or null. */
export function unlimitedBasicLandForName(
  name: string,
): UnlimitedBasicLandPrinting | null {
  const needle = normalize(name);
  return (
    UNLIMITED_BASIC_LAND_PRINTINGS.find(
      (entry) => entry.name.toLowerCase() === needle,
    ) ?? null
  );
}
