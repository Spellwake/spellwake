import { TYPE_GROUPS } from "../../data/deck-draft";
import { cardTypeIcon } from "../CardIcon";

/** Color, cost and custom group labels don't have a card-type symbol. */
export function DeckGroupIcon({ label }: { label: string }) {
  const group = TYPE_GROUPS.find(([, plural]) => plural === label);
  return group ? cardTypeIcon(group[0]) : null;
}
