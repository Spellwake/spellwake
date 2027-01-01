import { useDecisionHistory } from "./use-decision-history";
import {
  playerTargetKey,
  type PlayerDecision,
  type PlayerObject,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  promptObjectsReady,
  promptObjectsReply,
  promptPlayersReply,
  promptTargetsReply,
} from "../../match/decision-drafts";
import { canSelectObject, selectionRules } from "../../match/object-selection";
import { resolveObjectZoneType } from "../../match/action-wiring";
import type { ReadyMatch } from "../../match/match-sources";
import {
  targetListView,
  toggleTargetRow,
  type TargetDraft,
} from "../../match/target-list";
import type { CombatUi, CardMark, SeatMark } from "./combat";

type Selection = { id: string; draft: TargetDraft };

export function reachableTarget(
  source: ReadyMatch,
  target: PlayerTarget,
  objects?: ReadonlyMap<string, PlayerObject>,
) {
  if (target.kind === "seat") return source.seatNames.has(target.seatId);
  if (target.kind === "stack")
    return source.snapshot.stack.some(
      (entry) => entry.handle === target.handle,
    );
  const card = objects
    ? objects.get(target.handle)
    : source.snapshot.visibleObjects.find(
        (obj) => obj.handle === target.handle,
      );
  return (
    !!card && resolveObjectZoneType(source.snapshot, card) === "battlefield"
  );
}

/** Bind a table click to its issued reply without relying on a card name, a
 * seat number, or the order in which the server enumerated the choices. */
/** Replacing a target preserves earlier choices, later occurrences and duplicates. */
export function copyTargets(preview: NonNullable<PlayerDecision["copyPreview"]>, target?: PlayerTarget) {
  return preview.targets.map((original, index) => index === preview.index && target ? target : original);
}

export function tableOptions(decision: Pick<PlayerDecision, "domain" | "kind"> | null) {
  if (!decision || (decision.kind !== "copy-targets" && decision.kind !== "modes") ||
      decision.domain.kind !== "options" || decision.domain.query)
    return null;
  const targets: PlayerTarget[] = [];
  const replies = new Map<string, string>();
  let retain: string | undefined;
  for (const { handle, copyChoice, optionObject } of decision.domain.options) {
    if (decision.kind === "copy-targets" && copyChoice?.kind === "retain") {
      if (retain) return null;
      retain = handle;
      continue;
    }
    const target = decision.kind === "modes"
      ? optionObject && { kind: "object" as const, handle: optionObject }
      : copyChoice?.kind === "change" && copyChoice.target;
    if (!target) return null;
    const key = playerTargetKey(target);
    if (replies.has(key)) return null;
    replies.set(key, handle);
    targets.push(target);
  }
  return {
    targets,
    retain,
    reply(target?: PlayerTarget) {
      const option = target ? replies.get(playerTargetKey(target)) : retain;
      return option ? { kind: "option" as const, option } : null;
    },
  };
}

/** Keep physical permanents separate when the reply requires exact handles. */
export function permanentChoices(decision: Pick<PlayerDecision, "kind" | "domain"> | null) {
  const legend = decision?.kind === "keep-legend" && decision.domain.kind === "legend"
    ? decision.domain.conflicts[0] : undefined;
  const trigger = decision?.kind === "trigger-target" && decision.domain.kind === "objects"
    ? decision.domain : undefined;
  const objects = legend?.objects ?? trigger?.objects;
  if (!objects) return null;
  return {
    objects,
    domain: {
      kind: "target-list" as const,
      targets: objects.map(handle => ({ kind: "object" as const, handle })),
      minimum: trigger?.minimum ?? "1", maximum: trigger?.maximum ?? "1",
    },
    reply(handles: string[]) {
      if (legend) return handles.length === 1 && objects.includes(handles[0]!)
        ? { kind: "legend" as const, conflict: legend.conflict, keep: handles[0]! } : null;
      return { kind: "objects" as const, objects: handles };
    },
  };
}

/** Use the table only when every possible answer can be reached on it.
 * Ordered clauses, divisions and dependent lists keep their full workspace. */
export function useTableChoice(
  decision: PlayerDecision | null,
  source: ReadyMatch,
  objects: ReadonlyMap<string, PlayerObject>,
  onTargetChosen?: () => void,
) {
  const decisionId = decision?.decision ?? "";
  const [selection, editSelection, undo, reset] = useDecisionHistory<Selection>(
    () => ({ id: decisionId, draft: { chosen: [[]] } }),
  );
  if (selection.id !== decisionId) reset({ id: decisionId, draft: { chosen: [[]] } });
  const { snapshot, commandPending: pending } = source;
  if (decision?.kind === "optional-effect" && decision.domain.kind === "options" &&
      !decision.domain.query && decision.domain.options.length === 2 &&
      snapshot.stack.at(-1)?.oracleText?.trim()) {
    const take = decision.domain.options.find(o => o.takeEffect === true);
    const skip = decision.domain.options.find(o => o.takeEffect === false);
    if (take && skip) {
      const answer = (option: string) => {
        if (!pending) void source.sendAction({
          kind: "choose", decision: decision.decision, response: { kind: "option", option },
        });
      };
      const ui: CombatUi = {
        marks: new Map(), seatMarks: new Map(), lines: [],
        onCard: () => false, onSeat: () => false,
        primary: { label: "Use effect", pending, onActivate: () => answer(take.handle) },
        secondary: null,
        skip: { label: "Skip effect", disabled: pending, onActivate: () => answer(skip.handle) },
        status: null,
      };
      return { ui };
    }
  }
  const choice =
    decision?.domain.kind === "prompt-choice" ? decision.domain.prompt : null;
  // Public groups can be picked in place. Mixed zones and private prompts
  // retain the workspace so every candidate stays reachable.
  const group = choice?.kind === "objects" && !choice.hidden && choice.rules?.length
    ? choice : null;
  const permanents = permanentChoices(decision);
  const options = tableOptions(decision);
  const copy = decision?.kind === "copy-targets" ? options : null;
  const domain: PlayerDecision["domain"] | undefined =
    permanents ? permanents.domain : group ? {
      kind: "target-list",
      targets: group.candidates.map(handle => ({ kind: "object" as const, handle })),
      minimum: group.minimum,
      maximum: group.maximum,
    } : options ? { kind: "targets", targets: options.targets } :
    choice?.kind === "targets" || choice?.kind === "players"
      ? {
          kind: "target-list",
          targets:
            choice.kind === "targets"
              ? choice.candidates
              : choice.seats.map((seatId) => ({
                  kind: "seat" as const,
                  seatId,
                })),
          minimum: String(choice.minimum),
          maximum: String(choice.maximum),
        }
      : decision?.domain;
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
    (!offered.size && !copy?.retain) ||
    domain.targets.some((t) => !reachableTarget(source, t, objects))
  )
    return null;
  const id = decision.decision;
  const selected = (
    selection.id === id ? (selection.draft.chosen[0] ?? []) : []
  ).filter((t) => offered.has(playerTargetKey(t)));
  const draft = { chosen: [selected] };
  const reply =
    domain.kind === "target-list"
      ? targetListView(domain, draft).reply
      : selected[0]
        ? { kind: "target" as const, target: selected[0] }
        : null;
  const handles = selected.flatMap(t => t.kind === "object" ? [t.handle] : []);
  const rules = group && selectionRules(group, handles, objects);
  const response = group
    ? promptObjectsReady(group, handles) && rules?.valid ? promptObjectsReply(handles) : null
    : options ? options.reply(selected[0]) : !reply
    ? null
    : permanents ? permanents.reply(handles)
    : choice?.kind === "players"
      ? promptPlayersReply(
          selected.flatMap((t) => (t.kind === "seat" ? [t.seatId] : [])),
        )
      : choice?.kind === "targets"
        ? promptTargetsReply(selected)
        : reply;
  const active = new Set(selected.map(playerTargetKey));
  const marks = new Map<string, CardMark>();
  const seatMarks = new Map<string, SeatMark>();
  const ids = new Set<string>();
  for (const [key, target] of offered) {
    if (target.kind === "object") {
      if (!group || canSelectObject(group, handles, target.handle, objects))
        marks.set(target.handle, active.has(key) ? "gold" : "linked");
    }
    else if (target.kind === "seat")
      seatMarks.set(target.seatId, active.has(key) ? "assigned" : "target");
    else ids.add(target.handle);
  }
  function choose(target: PlayerTarget) {
    const key = playerTargetKey(target);
    if (pending || !offered.has(key)) return false;
    if (group && (target.kind !== "object" || !marks.has(target.handle))) return false;
    if (!active.has(key)) onTargetChosen?.();
    editSelection(() => ({
      id,
      draft:
        domain?.kind === "target-list"
          ? toggleTargetRow(domain, draft, 0, target)
          : { chosen: [active.has(key) ? [] : [target]] },
    }));
    return true;
  }
  const min = domain.kind === "targets" ? 1 : Number(domain.minimum);
  const max = domain.kind === "targets" ? 1 : Number(domain.maximum);
  const count = min === max ? String(min) : min + "–" + max;
  const prompt =
    (
      {
        modes: decision.subjectLabel ? "" : "Choose a permanent",
        "copy-targets": decision.copyPreview && decision.copyPreview.targets.length > 1
          ? `Target ${decision.copyPreview.index + 1} of ${decision.copyPreview.targets.length}`
          : copy?.targets.length ? "Choose a target for the copy" : "Spell copy",
        "opponent-choice": seatMarks.has(snapshot.viewerSeatId) ? "Choose a player" : "Choose an opponent",
        "token-defender": "Choose a defender",
        "reselect-attack-defender": "Choose a defender",
        "myriad-defender": "Choose a defender",
        "replacement-chooser": domain.targets.every(t => t.kind === "seat")
          ? "Choose a player"
          : decision.subjectLabel ? "" : "Choose the first replacement effect",
        "damage-recipient": "Choose a damage recipient",
        proliferate: "Choose what to proliferate",
        "linked-aura-choice": "Choose what to enchant",
      } as Partial<Record<PlayerDecision["kind"], string>>
    )[decision.kind] ??
    (choice?.kind === "players"
      ? "Choose " + count + (max === 1 ? " player" : " players")
      : min === 1 && max === 1
        ? "Choose a target"
        : "Choose " + count + " targets");
  const picked = max === 1 && selected.length === 1;
  const redistribution = decision.domain.kind === "prompt-choice" &&
    decision.domain.category === "life-redistribution" && choice?.kind === "players"
    ? choice.seats.map((recipient, i) => {
        const donor = selected[i];
        const name = source.seatNames.get(recipient) ?? "Player";
        if (!donor || donor.kind !== "seat") return i === selected.length ? "Choose life for " + name : null;
        const life = snapshot.players.find(p => p.seatId === donor.seatId)?.life;
        return name + " gets " + life + " from " + source.seatNames.get(donor.seatId);
      }).filter(Boolean).join(" \u00b7 ")
    : null;
  const ui: CombatUi = {
    marks,
    seatMarks,
    offeredSeats: new Set(seatMarks.keys()),
    lines: [],
    onCard: (card) => choose({ kind: "object", handle: card.handle }),
    onSeat: (seatId) => choose({ kind: "seat", seatId }),
    primary: {
      label: copy?.retain && !selected.length ? "Keep target" : "Confirm",
      pending,
      disabled: !response,
      onActivate: () => {
        if (response && !pending)
          void source.sendAction({ kind: "choose", decision: id, response });
      },
    },
    secondary: undo
      ? {
          label: "Undo",
          disabled: pending,
          onActivate: undo,
        }
      : null,
    status: decision.kind === "keep-legend" ? "Choose a legendary permanent to keep"
      : permanents && min === 0 && max === offered.size
      ? selected.length + " selected"
      : group
      ? [decision.subjectLabel, rules?.label,
          min === 0 && max >= group.candidates.length
            ? selected.length + " selected" : selected.length + " selected of " + count]
        .filter(Boolean).join(" · ")
      : redistribution ?? (picked || (decision.castingSource && choice?.kind === "targets" && min === 1 && max === 1)
      ? null
      : [
          decision.subjectLabel,
          prompt === "Choose a target" &&
          domain.targets.every((target) => target.kind === "seat")
            ? "Choose a player"
            : prompt,
          max > 1 ? selected.length + " selected" : null,
        ]
          .filter(Boolean)
          .join(" · ")),
  };
  return {
    ui,
    individualCards: permanents ? new Set(permanents.objects) : group ? new Set(group.candidates) : undefined,
    previewTargets: copy && decision.copyPreview
      ? { source: decision.copyPreview.source, targets: copyTargets(decision.copyPreview, selected[0]) }
      : (copy || decision.kind === "trigger-target") && selected.length
        ? { source: snapshot.stack.at(-1)?.handle, targets: selected } : undefined,
    castingTargets: decision.castingSource && choice?.kind === "targets"
      ? { locked: selected, cursor: selected.length < max }
      : undefined,
    stack: ids.size
      ? { ids, choose: (handle: string) => choose({ kind: "stack", handle }) }
      : undefined,
  };
}
