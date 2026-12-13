import type { MatchAction } from "@spellwake/ui";

/** Count creatures, even when one blocker has several links. */
export function combatActions({
  kind,
  count,
  choosing,
  busy,
  canDeclare,
  onAll,
  onClear,
  onDeclare,
  onSkip,
}: {
  kind: "attackers" | "blockers";
  count: number;
  choosing: boolean;
  busy: boolean;
  canDeclare: boolean;
  onAll?: (() => void) | null;
  onClear: () => void;
  onDeclare: () => void;
  onSkip: (() => void) | null;
}): { primary: MatchAction; secondary: MatchAction | null } {
  const attacking = kind === "attackers";
  const noun = attacking ? "Attacker" : "Blocker";
  const plural = attacking ? "Attacks" : "Blocks";
  const cancel = {
    label: `Cancel ${plural}`,
    disabled: busy,
    onActivate: onClear,
  };
  if (count) {
    return {
      primary: {
        label: `${count} ${noun}${count === 1 ? "" : "s"}`,
        disabled: busy || !canDeclare,
        pending: busy,
        onActivate: onDeclare,
      },
      secondary: cancel,
    };
  }
  // A click while aiming must never submit an empty declaration.
  if (choosing) return { primary: cancel, secondary: null };
  const skip = onSkip && {
    label: `No ${plural}`,
    pending: busy,
    onActivate: onSkip,
  };
  if (attacking && onAll) {
    return {
      primary: { label: "All Attack", disabled: busy, onActivate: onAll },
      secondary: skip,
    };
  }
  return {
    primary: skip ?? {
      label: attacking ? "Attack" : "Block",
      disabled: true,
      onActivate: onDeclare,
    },
    secondary: null,
  };
}
