import type { ReactElement } from "react";
import { ConfirmationDialog } from "@spellwake/ui";
import type { Departure } from "../../lobby/lobby-sources";

/**
 * Leaving the lobby, or closing it as host: confirm, then the pending and
 * unresolved states, as approved. Nothing navigates away before the room
 * accepts the departure; an unknown outcome only offers Check status.
 */
export function DepartureDialog({
  departure,
  isHost,
  onCancel,
  onConfirm,
  onCheck,
}: {
  departure: Departure;
  isHost: boolean;
  onCancel: () => void;
  onConfirm: () => void;
  onCheck: () => void;
}): ReactElement {
  const verb = isHost ? "Close" : "Leave";
  const copy = {
    confirm: {
      title: `${verb} lobby?`,
      text: isHost
        ? "This lobby will close for everyone."
        : "You’ll leave this lobby. Everyone else stays.",
    },
    pending: {
      title: isHost ? "Closing lobby…" : "Leaving lobby…",
      text: isHost
        ? "This closes the lobby for everyone."
        : "You’re leaving this lobby.",
    },
    unconfirmed: {
      title: isHost ? "Closure unconfirmed" : "Departure unconfirmed",
      text: isHost
        ? "The lobby closure is not confirmed."
        : "Leaving the lobby is not confirmed.",
    },
    rejected: {
      title: isHost ? "Lobby not closed" : "Still in lobby",
      text: isHost ? "The lobby remains open." : "You’re still in this lobby.",
    },
  }[departure.stage];

  const isPending =
    departure.stage === "pending" ||
    (departure.stage === "unconfirmed" && departure.isChecking);
  const isUnconfirmed = departure.stage === "unconfirmed";
  const isCheckAction = isUnconfirmed || departure.stage === "rejected";

  const cancelLabel =
    departure.stage === "rejected"
      ? "Back to lobby"
      : isUnconfirmed
        ? `${verb} lobby`
        : "Cancel";
  const confirmLabel =
    departure.stage === "pending"
      ? isHost
        ? "Closing…"
        : "Leaving…"
      : isCheckAction
        ? "Check status"
        : `${verb} lobby`;

  return (
    <ConfirmationDialog
      open
      title={copy.title}
      description={copy.text}
      tone={isCheckAction ? "gold" : "danger"}
      pending={isPending}
      locked={isUnconfirmed}
      cancelLabel={cancelLabel}
      confirmLabel={confirmLabel}
      onCancel={onCancel}
      onConfirm={isCheckAction ? onCheck : onConfirm}
    />
  );
}
