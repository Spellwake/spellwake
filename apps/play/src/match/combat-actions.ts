export interface MatchAction {
  label: string;
  onActivate: () => void;
  disabled?: boolean;
  pending?: boolean;
}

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
}): {
  primary: MatchAction;
  secondary: MatchAction | null;
  skip?: MatchAction | null;
} {
  const attacking = kind === "attackers";
  const noun = attacking ? "Attacker" : "Blocker";
  const cancel = {
    label: attacking ? "Cancel" : "Cancel Blocks",
    disabled: busy,
    onActivate: onClear,
  };
  const declare = {
    label: count
      ? `${count} ${noun}${count === 1 ? "" : "s"}`
      : attacking
        ? "Attack"
        : "Block",
    disabled: busy || !count || !canDeclare,
    pending: busy,
    onActivate: onDeclare,
  };
  // The round button submits zero attackers for this step, even after a
  // selection. It must never arm turn-wide yielding or bypass a requirement.
  if (attacking) {
    const skip =
      !choosing && onSkip
        ? { label: "Skip attacking", disabled: busy, onActivate: onSkip }
        : null;
    const primary = choosing
      ? cancel
      : !count && onAll
        ? { label: "All Attack", disabled: busy, onActivate: onAll }
        : declare;
    return { primary, secondary: null, skip };
  }
  if (count) return { primary: declare, secondary: cancel };
  // A click while aiming must never submit an empty declaration.
  if (choosing) return { primary: cancel, secondary: null };
  const skip = onSkip && {
    label: "No Blocks",
    pending: busy,
    onActivate: onSkip,
  };
  return {
    primary: skip ?? declare,
    secondary: null,
  };
}
