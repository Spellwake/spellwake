import type { PlayerDecision } from "@spellwake/application-contracts";
import type { MatchPrints } from "./match-prints";

type Kind = PlayerDecision["kind"];

/** Only a disclosed label may supply a missing image. Never guess a face
 * from a concealed handle, a library index or a previous incarnation. */
export function disclosedPrints(
  prints: MatchPrints | undefined,
  names: readonly string[],
): Map<string, string> {
  const result = new Map<string, string>();
  if (!prints || !names.length) return result;
  const offered = new Set(names);
  for (const { cardName, url } of prints.values()) {
    if (cardName && url && offered.has(cardName) && !result.has(cardName))
      result.set(cardName, url);
  }
  return result;
}

export type ViewerFace = {
  name: string;
  src?: string | undefined;
  backFaceUrl?: string | undefined;
  visualId?: string | undefined;
  sourceHandle?: string | undefined;
  faceDown?: boolean | undefined;
  print?: import("@spellwake/booster-pack/table-foil").TablePrint | undefined;
  rulesText?: string | undefined;
  inHand?: boolean | undefined;
  inspectedLibraryCard?: boolean | undefined;
};

type NamePrompt = Extract<
  Extract<PlayerDecision["domain"], { kind: "prompt-choice" }>["prompt"],
  { kind: "card-name" }
>;
export type NameFilter = NamePrompt["nameFilter"];

export function namePromptTitle(filter: NonNullable<NameFilter>): string {
  const terms = [...filter.required, filter.alternatives.join(" or ")].filter(Boolean);
  const words = terms.join(" ").toLowerCase();
  const article = /^[aeiou]/.test(words) ? "an" : "a";
  const name = "Name " + article + (words ? " " + words : "") + " card";
  const except = filter.excluded.length
    ? " excluding " + filter.excluded.map((term) => term.toLowerCase() + " cards").join(" and ")
    : "";
  if (filter.sameCostAsHost) return name + except + " with the same mana cost";
  return name + except + (filter.manaValue === undefined ? "" : " with mana value " + filter.manaValue);
}

/** The service can supply an exact list for constraints (e.g. identical mana
 * symbols) that a deck search result cannot represent. Keep exact matches
 * ahead of substring hits so even late matches can be selected immediately. */
export function offeredNameChoices(allowed: readonly string[], value: string) {
  const query = value.trim().toLowerCase();
  const hits = allowed.filter((label) => label.toLowerCase().includes(query));
  const exact = hits.findIndex((label) => label.toLowerCase() === query);
  if (exact > 0) hits.unshift(...hits.splice(exact, 1));
  return hits.map((label) => ({ label, excluded: false }));
}

/** A card name is a face name. Combining the faces of an MDFC into a
 * single type line would incorrectly exclude the spell on a spell/land. */
export function nameChoices(
  name: string,
  typeLine: string | null | undefined,
  nonlandOnly: boolean,
  creatureOnly = false,
  filter?: NameFilter,
  manaValue?: number | null,
) {
  const types = typeLine?.split(" // ") ?? [];
  return name.split(" // ").map((label, index) => {
    const line = types[index]?.split("—")[0]?.trim();
    const words = line?.split(/\s+/);
    const has = (word: string) => words?.includes(word);
    // The summary for a split card carries a combined value. The server
    // checks each printed face against the frozen catalogue on submission.
    const excluded = !!line && ((nonlandOnly && /\bland\b/i.test(line)) ||
      (creatureOnly && !/\bcreature\b/i.test(line)) ||
      !!filter && (!filter.required.every(has) || filter.excluded.some(has) ||
        (filter.alternatives.length > 0 && !filter.alternatives.some(has)))) ||
      (filter?.manaValue !== undefined && manaValue != null &&
        !name.includes(" // ") && String(manaValue) !== filter.manaValue);
    return { label, excluded };
  });
}

/** The actor may know private faces through their hand or an explicit
 * library look. Never use a print lookup to fill in a blind choice. */
export function secretCandidate(known: ViewerFace | null, index: number): ViewerFace {
  return known?.inHand || known?.inspectedLibraryCard
    ? known
    : { name: `Hidden card ${index + 1}`, faceDown: true };
}

/** Convert between visual order and engine order. Trigger pushes are
 * bottom-first. Physical library and graveyard orders are top-first. */
export function decisionOrder(kind: Kind, handles: readonly string[], oldestFirst = false): string[] {
  return kind === "order-triggers" && !oldestFirst ? [...handles].reverse() : [...handles];
}

/** Names belong to the offered objects, positions belong to the current draft. */
export function timestampNames(
  handles: readonly string[],
  nameOf: (handle: string) => string,
) {
  const counts = new Map<string, number>();
  const names = handles.map(nameOf);
  for (const name of names) counts.set(name, (counts.get(name) ?? 0) + 1);
  const seen = new Map<string, number>();
  return new Map(handles.map((handle, i) => {
    const name = names[i]!;
    const number = (seen.get(name) ?? 0) + 1;
    seen.set(name, number);
    return [handle, counts.get(name)! > 1 ? `${name} #${number}` : name];
  }));
}

/** Keep selected slots visible and in reply order, even during a library search. */
export function orderedSearchChoices<T extends { handle: string; label: string }>(
  choices: readonly T[],
  selected: readonly string[],
  filter: string,
) {
  const byHandle = new Map(choices.map(o => [o.handle, o]));
  const query = filter.trim().toLowerCase();
  return [
    ...selected.flatMap(handle => byHandle.get(handle) ?? []),
    ...choices.filter(o => !selected.includes(o.handle) && o.label.toLowerCase().includes(query)),
  ];
}

export function orderTitle(kind: Kind, instruction?: string): string {
  if (instruction) return instruction;
  switch (kind) {
    case "order-triggers": return "Order your triggers";
    case "order-graveyard":
    case "order-resolution-graveyard": return "Order cards in your graveyard";
    case "timestamp-order": return "Choose timestamp order";
    case "transform-order": return "Choose transformation order";
    default: return "Choose the order";
  }
}
