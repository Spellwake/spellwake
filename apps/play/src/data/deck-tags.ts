import { z } from "zod";
import type { DeckLine } from "./deck-draft";

export type DeckTags = Readonly<Record<string, readonly string[]>>;
const schema = z.record(z.string(), z.array(z.string().trim().min(1).max(40)));

/** Keep a card's organization across printing changes and moves between sections. */
export function tagKey(line: DeckLine): string {
  if (line.customCardRevisionId) return "custom:" + line.customCardRevisionId;
  if (line.card) return "official:" + line.card.definitionId;
  return "name:" + line.name.toLowerCase();
}

export function updateTags(
  tags: DeckTags,
  lines: readonly DeckLine[],
  remove: readonly string[],
  add: readonly string[],
): DeckTags {
  const next = { ...tags };
  for (const line of lines) {
    const key = tagKey(line);
    const values = new Set([
      ...(next[key] ?? []).filter((t) => !remove.includes(t)),
      ...add,
    ]);
    if (values.size) next[key] = [...values];
    else delete next[key];
  }
  return next;
}

// The deck API stores playable entries only. Keep annotations scoped to the owner and deck.
function storageKey(owner: string, id: string) {
  return `spellwake:deck-tags:v1:${owner}:${id}`;
}

export function readDeckTags(owner: string, id: string): DeckTags {
  try {
    const raw = localStorage.getItem(storageKey(owner, id));
    return raw ? schema.parse(JSON.parse(raw)) : {};
  } catch {
    return {};
  }
}

export function writeDeckTags(
  owner: string,
  id: string,
  tags: DeckTags,
  lines: readonly DeckLine[],
): boolean {
  const keys = new Set(lines.map(tagKey));
  const retained = Object.fromEntries(
    Object.entries(tags).filter(([key]) => keys.has(key)),
  );
  try {
    if (Object.keys(retained).length)
      localStorage.setItem(storageKey(owner, id), JSON.stringify(retained));
    else localStorage.removeItem(storageKey(owner, id));
    return true;
  } catch {
    return false;
  }
}
