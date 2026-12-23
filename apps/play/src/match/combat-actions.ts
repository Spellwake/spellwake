export interface MatchAction {
  label: string;
  onActivate: () => void;
  disabled?: boolean;
  pending?: boolean;
  cancelOnly?: boolean;
}

/** The back shortcut follows the round button, but must never submit a skip. */
export function railActions({
  primary, secondary, skip,
}: {
  primary?: MatchAction | null | undefined;
  secondary?: MatchAction | null | undefined;
  skip?: MatchAction | null | undefined;
}) {
  const back = skip ? null : secondary ?? (primary?.cancelOnly ? primary : null);
  return {
    action: primary?.cancelOnly ? null : primary,
    side: skip ?? back,
    undo: back && !back.disabled && !back.pending ? back.onActivate : null,
  };
}

/** Count creatures, even when one blocker has several links. */
export function combatActions({
  kind,
  count,
  choosing,
  busy,
  canDeclare,
  onAll,
  onUndo,
  onDeclare,
  onSkip,
}: {
  kind: "attackers" | "blockers";
  count: number;
  choosing: boolean;
  busy: boolean;
  canDeclare: boolean;
  onAll?: (() => void) | null;
  onUndo: () => void;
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
    cancelOnly: true,
    label: "Undo",
    disabled: busy,
    onActivate: onUndo,
  };
  const disabled = busy || !count || !canDeclare;
  const declare = {
    label: count
      ? `${count} ${noun}${count === 1 ? "" : "s"}`
      : attacking
        ? "Attack"
        : "Block",
    disabled,
    pending: busy,
    onActivate: disabled ? () => {} : onDeclare,
  };
  // Never let a tentative selection turn Back into an empty submission.
  if (attacking) {
    const skip =
      !choosing && !count && onSkip
        ? { label: "Skip attacking", disabled: busy, onActivate: onSkip }
        : null;
    const primary = choosing
      ? cancel
      : !count && onAll
        ? { label: "All Attack", disabled: busy, onActivate: onAll }
        : declare;
    return { primary, secondary: !choosing && count ? cancel : null, skip };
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
