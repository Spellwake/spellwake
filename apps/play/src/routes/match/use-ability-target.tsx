import { useEffect, useState, type ReactElement } from "react";
import {
  playerTargetKey,
  type PlayerObject,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { abilityVariant } from "../../match/ability-variant";
import {
  activationCreatures,
  buildActivateWithCreaturesAction,
  buildNinjutsuAction,
  buildActivateLoyaltyXAction,
  buildActivateTargetedAbilityAction,
  buildActivateUntargetedXAction,
  buildCycleAction,
  classifyAbility,
  powerPayment,
  toggleContributor,
} from "../../match/action-wiring";
import * as hud from "./match-hud.css";
import type { ReadyMatch } from "../../match/match-sources";
import { ActionSheet, type ActionSheetRequest } from "./ActionSheet";
import { CastAmount, castMarks } from "./CastSteps";
import type { CastSourceView } from "./casting";
import type { CombatUi } from "./combat";
import { reachableTarget } from "./use-table-choice";

type Ability = PlayerObject["abilities"][number];
type Draft = {
  source: string;
  ability: string;
  revision: string;
  back: (() => void) | undefined;
  index: number;
  previous: readonly number[];
  picks: readonly string[];
  history: readonly (readonly string[])[];
  aiming: boolean;
  fallback: Extract<ActionSheetRequest, { kind: "target" }> | null;
};

/** A local activation remains editable until submitted or the game advances. */
export function useAbilityTarget(
  source: ReadyMatch,
  blocked: boolean,
  faceOf: (object: PlayerObject) => string | undefined,
) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const { snapshot, commandPending: pending } = source;
  const object = draft?.revision === snapshot.throughEventSequence
    ? snapshot.visibleObjects.find(obj => obj.handle === draft.source)
    : undefined;
  const ability = object?.abilities.find(a => a.handle === draft?.ability);
  const variant = ability && draft && abilityVariant(ability, draft.index);
  const valid = !!variant;
  const cancel = () => setDraft(null);
  useEffect(() => {
    if (!draft) return;
    if (!valid) {
      setDraft(null);
      return;
    }
    if (blocked || pending || draft.fallback) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      setDraft(null);
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  }, [draft, valid, blocked, pending]);

  let ui: CombatUi | null = null;
  let controls: ReactElement | null = null;
  let panel: ReactElement | null = null;
  let sourceFace: CastSourceView | null = null;
  let stack: { ids: Set<string>; choose: (id: string) => boolean } | null = null;

  if (draft && object && ability && variant) {
    const action = classifyAbility(object, ability);
    const mode = action.kind;
    if (action.kind === "creatures" || action.kind === "ninjutsu") {
      const returning = action.kind === "ninjutsu";
      const station = ability.kind === "station";
      const choices = activationCreatures(snapshot, object.handle, returning, ability);
      const picks = draft.picks;
      const payment = powerPayment(ability, picks);
      if (payment) {
        const counter = payment.alternative;
        controls = (
          <div className={hud.castControl} aria-live="polite">
            <span>{counter ? "Remove" : "Power"}</span>
            <span>{counter ? `${counter.count} ${counter.name}` :
              station ? payment.total : `${payment.total} / ${payment.minimum}`}</span>
          </div>
        );
      }
      const prior = draft.history.at(-1);
      const label = action.kind === "creatures" ? action.label : "Ninjutsu";
      const marks = new Map<string, "gold" | "teal" | "linked">([[object.handle, "gold"]]);
      for (const card of choices) marks.set(card.handle, picks.includes(card.handle) ? "linked" : "teal");
      const valid = (returning ? picks.length === 1 : payment?.ready === true) &&
        picks.every(h => choices.some(c => c.handle === h));
      ui = {
        marks, seatMarks: new Map(), lines: [], onSeat: () => false,
        onCard: ({ handle }) => {
          if (pending || !choices.some(card => card.handle === handle)) return false;
          const next = toggleContributor(ability, picks, handle);
          setDraft({ ...draft, picks: next, history: [...draft.history, picks] });
          return true;
        },
        primary: {
          label, pending, disabled: !valid,
          onActivate: () => {
            if (!valid || pending) return;
            void source.sendAction(returning
              ? buildNinjutsuAction(draft.source, draft.ability, picks[0]!)
              : buildActivateWithCreaturesAction(draft.source, draft.ability, picks), cancel);
          },
        },
        secondary: prior
          ? { label: "Undo", disabled: pending, onActivate: () =>
              setDraft({ ...draft, picks: prior, history: draft.history.slice(0, -1) }) }
          : { label: "Cancel", disabled: pending, onActivate: cancel },
        status: !payment && !returning ? "Power requirement unavailable"
          : returning ? choices.length ? "Return an unblocked attacker" : "No unblocked attackers"
          : station && !picks.length ? "Tap a creature" : null,
      };
      return { ui, controls, panel, sourceFace, stack, cancel, start };
    }
    const variable = mode !== "target";
    // An offer without targets uses the untargeted action even if a different
    // value of X requires a target. Only older views lack per-value offers.
    const targetedX = mode === "loyalty-x" &&
      (!ability.activation?.xChoices || variant.targets !== undefined);
    const targets = draft.aiming ? variant.targets ?? [] : [];
    const choose = (target: PlayerTarget | undefined) => {
      if (!target || pending || !draft.aiming) return false;
      if (variant.targets && !targets.some(t => playerTargetKey(t) === playerTargetKey(target)))
        return false;
      void source.sendAction(
        variable
          ? buildActivateLoyaltyXAction(draft.source, draft.ability, target, variant.value)
          : buildActivateTargetedAbilityAction(draft.source, draft.ability, target),
        cancel,
      );
      return true;
    };
    const backToX = () => setDraft({ ...draft, aiming: false, fallback: null });
    const advance = () => {
      if (pending) return;
      if (targetedX) {
        const direct = variant.targets?.length && variant.targets.every(t => reachableTarget(source, t));
        setDraft({
          ...draft,
          aiming: true,
          fallback: direct ? null : {
            kind: "target", object, ability, targets: variant.targets, multi: false,
          },
        });
      } else {
        void source.sendAction(
          mode === "cycle-x"
            ? buildCycleAction(draft.source, draft.ability, variant.value)
            : buildActivateUntargetedXAction(draft.source, draft.ability, variant.value),
          cancel,
        );
      }
    };
    const previous = draft.previous.at(-1);
    const undo = draft.aiming && variable ? backToX
      : previous !== undefined
        ? () => setDraft({ ...draft, index: previous, previous: draft.previous.slice(0, -1) })
        : draft.back ? () => { cancel(); draft.back?.(); } : null;
    const ids = new Set(targets.flatMap(t => t.kind === "stack" ? [t.handle] : []));
    if (ids.size) {
      stack = {
        ids,
        choose: id => choose(targets.find(t => t.kind === "stack" && t.handle === id)),
      };
    }
    if (mode === "cycle-x" && object.identity.kind === "known") {
      const { name, rulesText } = object.identity.characteristics;
      sourceFace = {
        source: object.handle,
        face: { name, src: faceOf(object), rulesText },
        links: [], highlights: [],
      };
    }
    if (!draft.aiming) {
      controls = (
        <CastAmount
          label="X"
          value={variant.value}
          cost={variant.cost}
          less={!pending && variant.less}
          more={!pending && variant.more}
          onStep={by => {
            if (pending) return;
            setDraft(current => {
              if (!current || current.aiming || !abilityVariant(ability, current.index + by))
                return current;
              return {
                ...current,
                index: current.index + by,
                previous: [...current.previous, current.index],
              };
            });
          }}
        />
      );
    }
    if (draft.fallback) {
      panel = (
        <ActionSheet
          request={draft.fallback}
          snapshot={snapshot}
          seatNames={source.seatNames}
          pending={pending}
          faceOf={faceOf}
          onChooseTarget={choose}
          onSubmit={source.sendAction}
          onClose={backToX}
        />
      );
    }
    const exit = { label: "Cancel", cancelOnly: true, disabled: pending, onActivate: cancel };
    ui = {
      ...castMarks(draft.source, [], targets, variant.paySources),
      offeredSeats: new Set(targets.flatMap(t => t.kind === "seat" ? [t.seatId] : [])),
      lines: draft.aiming && !panel
        ? [{ from: "card:" + draft.source, to: "cursor", tone: "preview" }]
        : [],
      onCard: obj => choose(targets.find(t => t.kind === "object" && t.handle === obj.handle)),
      onSeat: id => choose(targets.find(t => t.kind === "seat" && t.seatId === id)),
      primary: draft.aiming ? exit : {
        label: mode === "cycle-x" ? "Cycle" : targetedX ? "Continue" : "Activate",
        onActivate: advance,
        pending,
        disabled: targetedX && variant.targets?.length === 0,
      },
      secondary: undo ? {
        label: !draft.aiming && previous !== undefined ? "Undo" : "Back",
        disabled: pending,
        onActivate: undo,
      } : exit,
      status: null,
    };
  }
  return { ui, controls, panel, sourceFace, stack, cancel, start };
  function start(object: PlayerObject, action: Ability, back?: () => void) {
      setDraft({
        source: object.handle,
        ability: action.handle,
        revision: snapshot.throughEventSequence,
        back,
        index: 0,
        previous: [],
        picks: [], history: [],
        aiming: classifyAbility(object, action).kind === "target",
        fallback: null,
      });
  }
}
