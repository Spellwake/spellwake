import { cardIcons } from "@spellwake/card-renderer/card-icons";
import { Crown, Swords } from "@spellwake/ui/icons";
import { CardIcon } from "../../components/CardIcon";
import type { CommanderDamageDirection } from "../../match/seat-counters";

export function CommanderDamageIcon({ direction, size }: {
  direction: CommanderDamageDirection | undefined;
  size: number;
}) {
  const dealt = direction === "dealt";
  const name = dealt ? "commander-dealt" : "commander-taken";
  if (cardIcons?.[name]) return <CardIcon name={name} size={size} />;

  const Fallback = dealt ? Swords : Crown;
  return <Fallback size={size} aria-hidden="true" />;
}
