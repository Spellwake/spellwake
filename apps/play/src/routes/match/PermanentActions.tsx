import { useEffect, useRef, useState, type ReactElement } from "react";
import type {
  PlayerDecision,
  PlayerObject,
  PlayerTarget,
} from "@spellwake/application-contracts";
import {
  abilityActionLabel,
  buildActivateTargetedAbilityAction,
} from "../../match/action-wiring";
import type { ReadyMatch } from "../../match/match-sources";
import type { CombatUi, CardMark } from "./combat";
import { manaSymbols } from "../../match/seat-counters";
import { useAnchors } from "./anchors";
import * as s from "./permanent-actions.css";

type Ability = PlayerObject["abilities"][number];
type Choice = { handle: string; label: string; symbol: string };

export function useAbilityTarget(source: ReadyMatch, blocked: boolean) {
  const [draft, setDraft] = useState<{
    source: string;
    ability: string;
    revision: string;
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
      secondary: null,
      status: "Choose a target",
    };
  }
  return {
    ui,
    cancel,
    start: (object: PlayerObject, action: Ability) =>
      setDraft({
        source: object.handle,
        ability: action.handle,
        revision: snapshot.throughEventSequence,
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

function fixedColors(abilities: readonly Ability[]): Choice[] | null {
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
      abilities: readonly Ability[];
      choose: (ability: Ability) => void;
      cancel: () => void;
    }
  | {
      kind: "color";
      options: readonly Choice[];
      choose: (option: string) => void;
    };

function wedge(index: number, count: number) {
  if (count === 1) return "none";
  const points = ["50% 50%"];
  for (let step = 0; step <= 8; step++) {
    const angle = ((index + step / 8) * 2 * Math.PI) / count;
    points.push(`${50 - 60 * Math.sin(angle)}% ${50 - 60 * Math.cos(angle)}%`);
  }
  return `polygon(${points.join(",")})`;
}

/** Keep the choice attached to the permanent as the camera settles. */
export function PermanentActions({
  source,
  origin,
  actions,
  pending,
  follow,
}: {
  source: string | null;
  origin: DOMRect | null;
  actions: Actions;
  pending: boolean;
  follow: string;
}): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const name = "card:" + source;
  const { rects } = useAnchors(root, source ? [name] : [], follow);
  const rect = rects.get(name) ?? origin;
  const options =
    actions.kind === "color" ? actions.options : fixedColors(actions.abilities);
  const wheel = !!options;
  useEffect(() => {
    if (actions.kind !== "activate") return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") actions.cancel();
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [actions]);
  const x = rect ? rect.left + rect.width / 2 : window.innerWidth / 2;
  const y = rect
    ? rect.top + (wheel ? rect.height / 2 : -8)
    : window.innerHeight / 2;
  useEffect(() => {
    const el = root.current;
    const previous = document.activeElement;
    el?.querySelector("button")?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected)
        previous.focus({ preventScroll: true });
    };
  }, [source, wheel]);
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
      {options ? (
        <div
          className={s.wheel}
          role="group"
          aria-label="Choose a mana color"
          style={{
            left: `clamp(63px, ${x}px, 100% - 63px)`,
            top: `clamp(72px, ${y}px, 100% - 72px)`,
          }}
        >
          {options.map((option, index) => {
            const n = options.length;
            const a = ((index + 0.5) * 2 * Math.PI) / n;
            const radius = n === 1 ? 0 : 34;
            return (
              <button
                type="button"
                key={option.handle}
                disabled={pending}
                aria-label={option.label}
                className={s.color}
                data-symbol={option.symbol}
                style={{ clipPath: wedge(index, n) }}
                onClick={() =>
                  actions.kind === "color"
                    ? actions.choose(option.handle)
                    : actions.choose(actions.abilities[index]!)
                }
              >
                <img
                  alt=""
                  src={`/mana-symbols/${option.symbol}.svg`}
                  style={{
                    left: `${50 - radius * Math.sin(a)}%`,
                    top: `${50 - radius * Math.cos(a)}%`,
                  }}
                />
              </button>
            );
          })}
          {options.length > 1 && <span aria-hidden="true" className={s.hub} />}
        </div>
      ) : (
        actions.kind === "activate" && (
          <div
            className={s.choices}
            role="group"
            aria-label="Activate ability"
            style={{
              left: `clamp(100px, ${x}px, 100% - 100px)`,
              top: `clamp(${Math.min(5, actions.abilities.length) * 44 + 65}px, ${y}px, 100% - 64px)`,
            }}
          >
            {actions.abilities.map((ability, index) => {
              const label = ability.manaColor
                ? manaSymbols[ability.manaColor].label
                : abilityActionLabel(ability);
              const duplicate = actions.abilities.some(
                (other) =>
                  other.handle !== ability.handle &&
                  abilityActionLabel(other) === label,
              );
              return (
                <button
                  type="button"
                  key={ability.handle}
                  className={s.ability}
                  disabled={pending}
                  onClick={() => actions.choose(ability)}
                >
                  {label === "Activate" ? "Activate Ability" : label}
                  {duplicate && ` ${index + 1}`}
                </button>
              );
            })}
          </div>
        )
      )}
    </div>
  );
}
