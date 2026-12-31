import { useState, type ReactElement } from "react";
import { playerTargetKey } from "@spellwake/application-contracts";

import {
  modeRange,
  modesReady,
  modesReply,
  modeTargetOpen,
  removedMode,
  toggledMode,
  toggledModeTarget,
  type ModesDraft,
} from "../../match/decision-drafts";
import { range, type Domain, type Names, type Shared } from "./DecisionCard";
import { DecisionStage, type StageChoice } from "./DecisionStage";

type Trigger = Domain<"trigger-modes">;
type Mode = Trigger["modes"][number];

function question({ minimum, maximum, optional }: Trigger): string {
  const count = (n: number) =>
    ["zero", "one", "two", "three", "four", "five"][n] ?? String(n);
  const prefix = optional ? "You may choose " : "Choose ";
  if (minimum === maximum) return `${prefix}${count(maximum)}`;
  if (minimum === 0) return `${prefix}up to ${count(maximum)}`;
  return `${prefix}${count(minimum)} ${minimum + 1 === maximum ? "or" : "to"} ${count(maximum)}`;
}

/** Do not infer effects when the source text is undisclosed. */
function requirement(mode: Mode): string {
  const [least, most] = modeRange(mode);
  if (!most) return "No target";
  const noun = mode.targets.every((target) => target.kind === "seat")
    ? "player"
    : "target";
  return `${range(least, most)} ${noun}${most === 1 ? "" : "s"}`;
}

const effect = (mode: Mode): string =>
  mode.label ?? `Mode ${mode.index + 1} · ${requirement(mode)}`;

/** Each pick owns its targets. Stepping back never commits or reorders picks. */
export function TriggerModes({
  domain,
  face,
  labelOf,
  pending,
  onChoose,
}: {
  domain: Trigger;
  face?: { name: string; src?: string | null | undefined } | null | undefined;
} & Names &
  Shared): ReactElement {
  const [draft, setDraft] = useState<ModesDraft>([]);
  const [aim, setAim] = useState<number | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);
  const offered = new Map(domain.modes.map((mode) => [mode.index, mode]));
  const needsTarget = (pick: ModesDraft[number]) => {
    const mode = offered.get(pick.mode);
    return mode && modeRange(mode)[1] > 0;
  };

  // Advance by occurrence, skipping effects with nothing to aim at.
  function advance(picks: ModesDraft, from = -1) {
    setDraft(picks);
    const next = picks.findIndex((pick, at) => at > from && needsTarget(pick));
    if (next >= 0) setAim(next);
    else if (modesReady(domain, picks)) onChoose(modesReply(domain, picks));
  }

  const current = aim === null ? undefined : draft[aim];
  const mode = current && offered.get(current.mode);
  if (aim !== null && current && mode) {
    const [least, most] = modeRange(mode);
    const last = !draft.slice(aim + 1).some(needsTarget);
    const title =
      draft.length > 1
        ? `Pick ${aim + 1} of ${draft.length} · ${effect(mode)}`
        : effect(mode);
    const options = mode.targets.map((target) => ({
      target,
      enabled: modeTargetOpen(domain, draft, mode.index, target, aim),
    }));

    return (
      <DecisionStage
        key={aim}
        title={title}
        face={face}
        pending={pending}
        selected={current.targets.map(playerTargetKey)}
        choices={options.map(({ target, enabled }) => ({
          id: playerTargetKey(target),
          label: labelOf(target),
          disabled: !enabled,
        }))}
        onChoose={(id) => {
          const chosen = options.find(
            ({ target }) => playerTargetKey(target) === id,
          );
          if (chosen?.enabled)
            setDraft(
              toggledModeTarget(domain, draft, mode.index, chosen.target, aim),
            );
        }}
        onBack={() => {
          const previous = draft.findLastIndex(
            (pick, at) => at < aim && needsTarget(pick),
          );
          if (previous < 0) setFocusId(String(mode.index));
          setAim(previous < 0 ? null : previous);
        }}
        next={{
          enabled:
            current.targets.length >= least &&
            current.targets.length <= most &&
            (!last || modesReady(domain, draft)),
          onActivate: () => advance(draft, aim),
        }}
      />
    );
  }
  const direct = !domain.optional && domain.minimum === 1 && domain.maximum === 1;
  const repeat = domain.allowRepeat && domain.maximum > 1;
  const selected = draft.map(({ mode }) => String(mode));
  const choices: StageChoice[] = domain.modes.map((mode) => ({
    id: String(mode.index),
    label: effect(mode),
    disabled:
      !direct &&
      draft.length >= domain.maximum &&
      (repeat || !selected.includes(String(mode.index))),
  }));
  return (
    <DecisionStage
      title={question(domain)}
      face={face ?? null}
      choices={choices}
      pending={pending}
      focusId={focusId}
      selected={selected}
      onChoose={(id) => {
        const index = Number(id);
        if (direct)
          advance(
            draft[0]?.mode === index ? draft : toggledMode(domain, [], index),
          );
        else setDraft(toggledMode(domain, draft, index));
      }}
      {...(repeat
        ? { onRemove: (id: string) => setDraft(removedMode(draft, Number(id))) }
        : {})}
      next={
        direct
          ? null
          : {
              enabled:
                (Boolean(domain.optional) && draft.length === 0) ||
                (draft.length >= domain.minimum &&
                  draft.length <= domain.maximum),
              ...(domain.optional && draft.length === 0
                ? { label: "Decline" }
                : {}),
              onActivate: () => advance(draft),
            }
      }
    />
  );
}
