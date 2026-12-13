import { useState, type ReactElement } from "react";
import { playerTargetKey } from "@spellwake/application-contracts";
import { ActionButton } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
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
import {
  Card,
  range,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import { DecisionStage, type StageChoice } from "./DecisionStage";
import * as s from "./match.css";

type Trigger = Domain<"trigger-modes">;
type Mode = Trigger["modes"][number];

function question({ minimum, maximum }: Trigger): string {
  const count = (n: number) =>
    ["zero", "one", "two", "three", "four", "five"][n] ?? String(n);
  if (minimum === maximum) return `Choose ${count(maximum)}`;
  if (minimum === 0) return `Choose up to ${count(maximum)}`;
  return `Choose ${count(minimum)} ${minimum + 1 === maximum ? "or" : "to"} ${count(maximum)}`;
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
    const direct = least === 1 && most === 1;
    const last = !draft.slice(aim + 1).some(needsTarget);
    const title =
      draft.length > 1
        ? `Pick ${aim + 1} of ${draft.length} · ${effect(mode)}`
        : effect(mode);
    const options = mode.targets.map((target) => ({
      target,
      enabled: modeTargetOpen(domain, draft, mode.index, target, aim),
    }));
    const first = options.findIndex(({ enabled }) => enabled);
    return (
      <Card
        key={aim}
        label="Choose targets"
        title={title}
        subject={mode.label && !direct ? requirement(mode) : undefined}
      >
        <div className={s.decisionRow}>
          {options.map(({ target, enabled }, index) => {
            const key = playerTargetKey(target);
            const chosen = current.targets.some(
              (other) => playerTargetKey(other) === key,
            );
            return (
              <ActionButton
                key={key}
                autoFocus={index === first}
                aria-pressed={chosen}
                icon={chosen ? <Check /> : null}
                disabled={pending || !enabled}
                onClick={() => {
                  const picks =
                    direct && chosen
                      ? draft
                      : toggledModeTarget(
                          domain,
                          draft,
                          mode.index,
                          target,
                          aim,
                        );
                  if (direct) advance(picks, aim);
                  else setDraft(picks);
                }}
              >
                {labelOf(target)}
              </ActionButton>
            );
          })}
        </div>
        <div className={s.decisionRow}>
          <ActionButton
            autoFocus={first === -1}
            disabled={pending}
            onClick={() => {
              const previous = draft.findLastIndex(
                (pick, at) => at < aim && needsTarget(pick),
              );
              if (previous < 0) setFocusId(String(mode.index));
              setAim(previous < 0 ? null : previous);
            }}
          >
            Back
          </ActionButton>
          {!direct && (
            <ActionButton
              emphasis="primary"
              pending={pending}
              disabled={
                current.targets.length < least ||
                (last && !modesReady(domain, draft))
              }
              onClick={() => advance(draft, aim)}
            >
              {last ? "Confirm" : "Next"}
            </ActionButton>
          )}
        </div>
      </Card>
    );
  }

  const direct = domain.minimum === 1 && domain.maximum === 1;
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
                draft.length >= domain.minimum &&
                draft.length <= domain.maximum,
              onActivate: () => advance(draft),
            }
      }
    />
  );
}
