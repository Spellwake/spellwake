import { useEffect, useRef, useState, type ReactElement } from "react";
import { manaSymbolDataUrl } from "@spellwake/card-renderer/mana-symbols";
import type {
  PlayerDecision,
  PlayerObject,
  PlayerTarget,
} from "@spellwake/application-contracts";
import {
  abilityActionLabel,
  buildActivateTargetedAbilityAction,
  requiresSourceTap,
} from "../../match/action-wiring";
import type { ReadyMatch } from "../../match/match-sources";
import type { CombatUi, CardMark } from "./combat";
import { manaSymbols } from "../../match/seat-counters";
import { manaSectors, manaWheelPosition } from "../../match/mana-wheel";
import { useAnchors } from "./anchors";
import { DecisionStage, RulesText, type StageChoice } from "./DecisionStage";
import * as s from "./permanent-actions.css";

type Ability = PlayerObject["abilities"][number];
type Choice = { handle: string; label: string; symbol: string };

export function useAbilityTarget(source: ReadyMatch, blocked: boolean) {
  const [draft, setDraft] = useState<{
    source: string;
    ability: string;
    revision: string;
    back: (() => void) | undefined;
  } | null>(null);
  const { snapshot, commandPending } = source;
  const ability =
    draft && draft.revision === snapshot.throughEventSequence
      ? snapshot.visibleObjects
          .find((obj) => obj.handle === draft.source)
          ?.abilities.find((a) => a.handle === draft.ability)
      : null;
  const offer = ability?.activation;
  const targets = offer?.targets;
  const cancel = () => setDraft(null);
  useEffect(() => {
    if (!draft) return;
    if (!targets) {
      setDraft(null);
      return;
    }
    if (blocked) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setDraft(null);
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [draft, targets, blocked]);
  const choose = (target: PlayerTarget | undefined) => {
    if (!target || !draft || commandPending) return false;
    void source.sendAction(
      buildActivateTargetedAbilityAction(draft.source, draft.ability, target),
    );
    cancel();
    return true;
  };
  let ui: CombatUi | null = null;
  const stack = new Set<string>();
  if (draft && targets && offer) {
    const marks = new Map<string, CardMark>([[draft.source, "gold"]]);
    const seats = new Set<string>();
    for (const handle of offer.paySources ?? []) marks.set(handle, "gold");
    for (const target of targets) {
      if (target.kind === "seat") seats.add(target.seatId);
      else if (target.kind === "stack") stack.add(target.handle);
      else marks.set(target.handle, "teal");
    }
    ui = {
      marks,
      offeredSeats: seats,
      seatMarks: new Map([...seats].map((seat) => [seat, "target" as const])),
      lines: [{ from: "card:" + draft.source, to: "cursor", tone: "preview" }],
      onCard: (obj) =>
        choose(
          targets.find((t) => t.kind === "object" && t.handle === obj.handle),
        ),
      onSeat: (seat) =>
        choose(targets.find((t) => t.kind === "seat" && t.seatId === seat)),
      primary: { label: "Cancel", onActivate: cancel },
      secondary: draft.back
        ? {
            label: "Back",
            onActivate: () => {
              cancel();
              draft.back?.();
            },
          }
        : null,
      status: "Choose a target",
    };
  }
  return {
    ui,
    cancel,
    start: (object: PlayerObject, action: Ability, back?: () => void) =>
      setDraft({
        source: object.handle,
        ability: action.handle,
        revision: snapshot.throughEventSequence,
        back,
      }),
    stack: stack.size
      ? {
          ids: stack,
          choose: (id: string) =>
            choose(targets?.find((t) => t.kind === "stack" && t.handle === id)),
        }
      : null,
  };
}

export function fixedColors(abilities: readonly Ability[]): Choice[] | null {
  const options = abilities.flatMap((ab) =>
    ab.kind === "mana" && ab.manaColor
      ? [{ handle: ab.handle, ...manaSymbols[ab.manaColor] }]
      : [],
  );
  return options.length === abilities.length &&
    options.length > 1 &&
    new Set(options.map((option) => option.symbol)).size === options.length
    ? options
    : null;
}

/** Preserve option handles, including for restricted color choices. Unknown
 * labels stay in the normal decision UI instead of guessing a color. */
export function colorChoices(
  decision: PlayerDecision | undefined,
): Choice[] | null {
  if (decision?.kind !== "mana-color" || decision.domain.kind !== "options")
    return null;
  const result: Choice[] = [];
  for (const { label, handle } of decision.domain.options) {
    const mana = Object.values(manaSymbols).find(
      (item) => item.label.toLowerCase() === label.toLowerCase() + " mana",
    );
    if (!mana) return null;
    result.push({ label, handle, symbol: mana.symbol });
  }
  return result.length && result.length <= 6 ? result : null;
}

type Actions =
  | {
      kind: "activate";
      object: PlayerObject;
      face: string | undefined;
      focusedAbility?: string | undefined;
      abilities: readonly Ability[];
      choose: (ability: Ability) => void;
      cancel: () => void;
    }
  | {
      kind: "color";
      options: readonly Choice[];
      choose: (option: string) => void;
    };

const tap = manaSymbolDataUrl("{T}");

/** A generic handle can use printed text only when its line is unambiguous.
 * Never bind the Nth projected ability to the Nth line on the card. */
function printedAbility(object: PlayerObject, ability: Ability) {
  if (
    object.identity.kind !== "known" ||
    object.abilities.filter((entry) => entry.kind === ability.kind).length !== 1
  )
    return;
  const lines = object.identity.characteristics.rulesText
    .split("\n")
    .filter((line) => {
      if (!/^[^:"“]+: .+/.test(line)) return false;
      if (ability.kind === "mana") return /: Add\b/i.test(line);
      if (/: Add\b/i.test(line)) return false;
      return ability.kind === "activated"
        ? /\btarget\b/i.test(line)
        : ability.kind === "activated-untargeted" && !/\btarget\b/i.test(line);
    });
  return lines.length === 1 ? lines[0] : undefined;
}

function abilityText(object: PlayerObject, ability: Ability) {
  const generic = /^(?:Mana|Activated) ability$/.test(ability.label);
  const text = (generic && printedAbility(object, ability)) || ability.label;
  const colon = text.indexOf(":");
  const cost =
    ability.activation?.cost.trim() ||
    (colon > 0
      ? text.slice(0, colon)
      : requiresSourceTap(object, ability)
        ? "{T}"
        : "");
  const effect = colon > 0 ? text.slice(colon + 1).trim() : text;
  const output = ability.manaColor
    ? manaSymbols[ability.manaColor]
    : Object.values(manaSymbols).find(
        (entry) => effect === `Add {${entry.symbol}}.`,
      );
  const label =
    output &&
    (effect === "Mana ability" || effect === `Add {${output.symbol}}.`)
      ? `Add one ${output.label.toLowerCase()}.`
      : abilityActionLabel({ ...ability, label: effect });
  return { cost, label: label === "Activate" ? "Activate ability" : label };
}

type PermanentActionsProps = {
  source: string | null;
  origin: DOMRect | null;
  actions: Actions;
  pending: boolean;
  follow: string;
};

export function PermanentActions(props: PermanentActionsProps): ReactElement {
  const { actions, pending } = props;
  if (actions.kind === "color")
    return <ManaWheel {...props} options={actions.options} />;
  const options = fixedColors(actions.abilities);
  if (options) return <ManaWheel {...props} options={options} />;

  const object = actions.object;
  const labels = actions.abilities.map((ability) =>
    abilityText(object, ability),
  );
  const choices: StageChoice[] = actions.abilities.map((ability, index) => {
    const { cost, label } = labels[index]!;
    const duplicate = labels.some(
      (other, i) => i !== index && other.cost === cost && other.label === label,
    );
    return {
      id: ability.handle,
      label: duplicate ? `${label} ${index + 1}` : label,
      cost: cost ? <RulesText text={cost} /> : undefined,
    };
  });
  return (
    <DecisionStage
      title="Choose an ability"
      face={
        object.identity.kind === "known"
          ? { name: object.identity.characteristics.name, src: actions.face }
          : null
      }
      choices={choices}
      focusId={actions.focusedAbility ?? null}
      pending={pending}
      onChoose={(id) => {
        const ability = actions.abilities.find(
          (option) => option.handle === id,
        );
        if (ability && !pending) actions.choose(ability);
      }}
      onCancel={actions.cancel}
    />
  );
}

/** Keep the color wheel attached to the permanent as the camera settles. */
function ManaWheel({
  source,
  origin,
  actions,
  pending,
  follow,
  options,
}: PermanentActionsProps & { options: readonly Choice[] }): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const name = "card:" + source;
  const { rects, width, height } = useAnchors(
    root,
    source ? [name] : [],
    follow,
  );
  const rect = rects.get(name) ?? origin;
  useEffect(() => {
    if (actions.kind !== "activate") return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") actions.cancel();
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [actions]);
  useEffect(() => {
    const el = root.current;
    const previous = document.activeElement;
    el?.querySelector("button")?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected)
        previous.focus({ preventScroll: true });
    };
  }, [source]);
  return (
    <div
      ref={root}
      className={s.layer}
      onContextMenu={(event) => {
        event.preventDefault();
        if (actions.kind === "activate") actions.cancel();
      }}
      onClick={(event) => {
        if (
          event.target === event.currentTarget &&
          actions.kind === "activate"
        ) {
          event.preventDefault();
          actions.cancel();
        }
      }}
      onKeyDown={(event) => {
        if (event.key !== "Tab") return;
        const buttons = Array.from(
          event.currentTarget.querySelectorAll<HTMLButtonElement>(
            "button:enabled",
          ),
        );
        if (!buttons.length) return;
        event.preventDefault();
        const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
        buttons[
          (i + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length
        ]?.focus();
      }}
    >
      <div
        className={s.wheel}
        role="group"
        aria-label="Choose a mana color"
        style={manaWheelPosition(
          rect,
          width || window.innerWidth,
          height || window.innerHeight,
        )}
      >
        {manaSectors(options).map(({ option, clipPath, left, top }) => (
          <button
            type="button"
            key={option.handle}
            disabled={pending}
            aria-label={option.label}
            className={s.color}
            data-symbol={option.symbol}
            style={{ clipPath }}
            onClick={() => {
              if (actions.kind === "color")
                return actions.choose(option.handle);
              const ability = actions.abilities.find(
                (item) => item.handle === option.handle,
              );
              if (ability) actions.choose(ability);
            }}
          >
            <img
              alt=""
              src={`/mana-symbols/${option.symbol}.svg`}
              style={{ left, top }}
            />
          </button>
        ))}
        {options.length > 1 && (
          <span aria-hidden="true" className={s.hub}>
            {tap && <img alt="" src={tap} />}
          </span>
        )}
      </div>
    </div>
  );
}
