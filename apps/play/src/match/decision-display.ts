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
  rulesText?: string | undefined;
  inHand?: boolean | undefined;
};

/** A card name is a face name. Combining the faces of an MDFC into a
 * single type line would incorrectly exclude the spell on a spell/land. */
export function nameChoices(
  name: string,
  typeLine: string | null | undefined,
  nonlandOnly: boolean,
) {
  const types = typeLine?.split(" // ") ?? [];
  return name.split(" // ").map((label, index) => ({
    label,
    excluded: nonlandOnly && /\bland\b/i.test(types[index]?.split("—")[0] ?? ""),
  }));
}

/** A secret answer may concern the responder's own, known hand. The
 * player's object projection is the only authority for showing that face. */
export function secretCandidate(known: ViewerFace | null, index: number): ViewerFace {
  return known?.inHand ? known : { name: `Hidden card ${index + 1}` };
}

/** Convert between visual order and engine order. Trigger pushes are
 * bottom-first. Physical library and graveyard orders are top-first. */
export function decisionOrder(kind: Kind, handles: readonly string[]): string[] {
  return kind === "order-triggers" ? [...handles].reverse() : [...handles];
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
