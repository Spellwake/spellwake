import { useState } from "react";
import {
  playerTargetKey,
  type PlayerDecision,
  type PlayerObject,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { resolveObjectZoneType } from "../../match/action-wiring";
import type { ReadyMatch } from "../../match/match-sources";
import {
  targetListView,
  toggleTargetRow,
  type TargetDraft,
} from "../../match/target-list";
import type { CombatUi, CardMark, SeatMark } from "./combat";

type Selection = { id: string; draft: TargetDraft };

/** Use the table only when every possible answer can be reached on it.
 * Ordered clauses, divisions and dependent lists keep their full workspace. */
export function useTableChoice(
  decision: PlayerDecision | null,
  source: ReadyMatch,
  objects: ReadonlyMap<string, PlayerObject>,
) {
  const [selection, setSelection] = useState<Selection | null>(null);
  const { snapshot, commandPending: pending } = source;
  const domain = decision?.domain;
  if (
    !decision ||
    !snapshot.turn ||
    !domain ||
    (domain.kind !== "targets" && domain.kind !== "target-list") ||
    (domain.kind === "target-list" &&
      (domain.targetSlots || domain.secondaryTargets?.length))
  )
    return null;

  const offered = new Map(domain.targets.map((t) => [playerTargetKey(t), t]));
  if (
    !offered.size ||
    domain.targets.some((t) => {
      if (t.kind === "seat") return !source.seatNames.has(t.seatId);
      if (t.kind === "stack")
        return !snapshot.stack.some((entry) => entry.handle === t.handle);
      const card = objects.get(t.handle);
      return !card || resolveObjectZoneType(snapshot, card) !== "battlefield";
    })
  )
    return null;
  const id = decision.decision;
  const selected = (
    selection?.id === id ? (selection.draft.chosen[0] ?? []) : []
  ).filter((t) => offered.has(playerTargetKey(t)));
  const draft = { chosen: [selected] };
  const response =
    domain.kind === "target-list"
      ? targetListView(domain, draft).reply
      : selected[0]
        ? { kind: "target" as const, target: selected[0] }
        : null;
  const active = new Set(selected.map(playerTargetKey));
  const marks = new Map<string, CardMark>();
  const seatMarks = new Map<string, SeatMark>();
  const ids = new Set<string>();
  for (const [key, target] of offered) {
    if (target.kind === "object")
      marks.set(target.handle, active.has(key) ? "gold" : "linked");
    else if (target.kind === "seat")
      seatMarks.set(target.seatId, active.has(key) ? "assigned" : "target");
    else ids.add(target.handle);
  }
  function choose(target: PlayerTarget) {
    const key = playerTargetKey(target);
    if (pending || !offered.has(key)) return false;
    setSelection({
      id,
      draft:
        domain?.kind === "target-list"
          ? toggleTargetRow(domain, draft, 0, target)
          : { chosen: [active.has(key) ? [] : [target]] },
    });
    return true;
  }
  const min = domain.kind === "targets" ? 1 : Number(domain.minimum);
  const max = domain.kind === "targets" ? 1 : Number(domain.maximum);
  const count = min === max ? String(min) : min + "–" + max;
  const prompt =
    (
      {
        "opponent-choice": "Choose an opponent",
        "token-defender": "Choose a defender",
        "reselect-attack-defender": "Choose a defender",
        "myriad-defender": "Choose a defender",
        "replacement-chooser": "Choose a player",
        "damage-recipient": "Choose a damage recipient",
        proliferate: "Choose what to proliferate",
        "linked-aura-choice": "Choose what to enchant",
      } as Partial<Record<PlayerDecision["kind"], string>>
    )[decision.kind] ??
    (min === 1 && max === 1
      ? "Choose a target"
      : "Choose " + count + " targets");
  const picked = max === 1 && selected.length === 1;
  const ui: CombatUi = {
    marks,
    seatMarks,
    offeredSeats: new Set(seatMarks.keys()),
    lines: [],
    onCard: (card) => choose({ kind: "object", handle: card.handle }),
    onSeat: (seatId) => choose({ kind: "seat", seatId }),
    primary: {
      label: "Confirm",
      pending,
      disabled: !response,
      onActivate: () => {
        if (response && !pending)
          void source.sendAction({ kind: "choose", decision: id, response });
      },
    },
    secondary: selected.length
      ? {
          label: "Undo",
          disabled: pending,
          onActivate: () =>
            setSelection({ id, draft: { chosen: [selected.slice(0, -1)] } }),
        }
      : null,
    status: picked ? null : [
      decision.subjectLabel,
      prompt === "Choose a target" && domain.targets.every((target) => target.kind === "seat")
        ? "Choose a player"
        : prompt,
      max > 1 ? selected.length + " selected" : null,
    ]
      .filter(Boolean)
      .join(" · "),
  };
  return {
    ui,
    stack: ids.size
      ? { ids, choose: (handle: string) => choose({ kind: "stack", handle }) }
      : undefined,
  };
}
