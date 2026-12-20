import type { PlayerObject } from "@spellwake/application-contracts";
import { hasFaceDownReminder } from "./face-down-art";

export const sectorNames = ["Alpha", "Beta", "Gamma"] as const;

export function battlefieldDesignations(card: PlayerObject): string[] {
  const facts: string[] = [];
  if (card.ringBearer) facts.push("Ring-bearer");
  if (card.goaded) facts.push("Goaded");
  if (card.spaceSector !== undefined) facts.push(`Sector ${sectorNames[card.spaceSector]}`);
  return facts;
}

/** The face-down ordinal identifies a public back, never its private face. */
export function inspectionFacts(
  card: PlayerObject,
  onBattlefield: boolean,
  seatNames?: ReadonlyMap<string, string>,
): string[] {
  const facts = onBattlefield ? battlefieldDesignations(card) : [];
  if (card.faceDownOrder) facts.push(`${card.faceDown === "cloak" ? "Cloak" : "Face down"} #${card.faceDownOrder}`);
  if (card.identity.kind === "concealed") return facts;
  if (!onBattlefield) {
    if (card.freeExileTypes?.length) facts.push("Unused types for a free cast: " + card.freeExileTypes.join(", "));
    if (card.exileMana) facts.push(card.exileMana === "any-type"
      ? "Spend mana as though it were any type" : "Spend mana as though it were any color");
    return facts;
  }

  const props = card.publicProperties;
  const protector = card.protectorSeatId && seatNames?.get(card.protectorSeatId);
  if (protector) facts.push(`Protected by ${protector}`);
  if (props?.chosenCreatureType) facts.push(`Chosen type · ${props.chosenCreatureType}`);
  if (props?.renowned) facts.push("Renowned");
  if (card.saddled) facts.push("Saddled");
  if (card.bestowed) facts.push("Bestowed");
  if (card.timesMutated) facts.push(`Mutated ×${card.timesMutated}`);
  return facts;
}

function tone(current: string, printed: string | null) {
  if (printed === null || !/^-?\d+$/.test(printed) || current === printed) return "normal";
  return BigInt(current) > BigInt(printed) ? "buffed" : "reduced";
}

/** Counters and continuous effects are already included. Only the display
 * subtracts marked damage. Combat and inspection keep the rules values. */
export function battlefieldStats(
  card: PlayerObject,
  bakedPt?: { bakedPower: string | null; bakedToughness: string | null } | null,
) {
  const props = card.publicProperties;
  if (
    !props?.cardTypes.includes("creature") ||
    props.power === null ||
    props.toughness === null
  ) {
    return null;
  }
  const { power, toughness } = props;
  const damaged = card.damageMarked !== "0";
  // Suppress the baseline only if the reminder overlay already shows 2/2.
  if (card.faceDown) {
    if (!damaged && power === "2" && toughness === "2" && hasFaceDownReminder(card.faceDown)) return null;
    return {
      power,
      toughness: damaged
        ? String(BigInt(toughness) - BigInt(card.damageMarked))
        : toughness,
      powerTone: tone(power, "2"),
      toughnessTone: damaged ? "reduced" : tone(toughness, "2"),
      description:
        `${power}/${toughness}` +
        (damaged ? `, ${card.damageMarked} damage marked` : ""),
    };
  }
  if (card.identity.kind !== "known") return null;
  const baselinePower =
    bakedPt?.bakedPower !== undefined && bakedPt.bakedPower !== null
      ? bakedPt.bakedPower
      : card.identity.characteristics.printedPower;
  const baselineToughness =
    bakedPt?.bakedToughness !== undefined && bakedPt.bakedToughness !== null
      ? bakedPt.bakedToughness
      : card.identity.characteristics.printedToughness;
  if (!damaged && baselinePower === power && baselineToughness === toughness) return null;
  return {
    power,
    toughness: damaged ? String(BigInt(toughness) - BigInt(card.damageMarked)) : toughness,
    powerTone: tone(power, baselinePower),
    toughnessTone: damaged ? "reduced" : tone(toughness, baselineToughness),
    description: `${power}/${toughness}` + (damaged ? `, ${card.damageMarked} damage marked` : ""),
  };
}

/** The count is a quantity of counters, never a second stat adjustment. */
function counterDelta(value: string) {
  const amount = BigInt(value.replace("−", "-"));
  return {
    value: value.replace("-", "−"),
    tone: amount === 0n ? "normal" : amount > 0n ? "buffed" : "reduced",
  };
}

export function battlefieldCounters(card: PlayerObject) {
  const types = card.publicProperties?.cardTypes;
  const valueName = types?.includes("planeswalker") ? "loyalty"
    : types?.includes("battle") ? "defense" : null;
  const value = valueName ? card.counters.find(c => c.name === valueName)?.count ?? "0" : null;
  const marks = card.counters.filter(c => c.name !== valueName).map(({ name, count }) => {
    const positive = name === "+1/+1";
    const negative = name === "-1/-1";
    const pair = !positive && !negative ? /^([+−-]\d+)\/([+−-]\d+)$/.exec(name) : null;
    const delta = pair ? { power: counterDelta(pair[1]!), toughness: counterDelta(pair[2]!) } : null;
    return {
      name, count, delta,
      text: positive ? "+" + count : negative ? "−" + count
        : delta ? (count === "1" ? "" : count + "× ") + delta.power.value + "/" + delta.toughness.value
        : `${count} ${name}`,
      tone: positive ? "buffed" : negative ? "reduced" : "normal",
    };
  });
  const descriptions = card.counters.map(({name, count}) =>
    `${count} ${name} counter${count === "1" ? "" : "s"}`);
  if (value === "0" && !card.counters.some(c => c.name === valueName)) descriptions.push(`0 ${valueName}`);
  return { value, valueName, marks, description: descriptions.join(", ") };
}
