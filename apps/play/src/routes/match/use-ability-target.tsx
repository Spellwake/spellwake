import { useEffect, useState, type ReactElement } from "react";
import {
  playerTargetKey,
  type PlayerObject,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { activationTargets, targetGroupLabel, undoActivationTarget } from "../../match/activation-targets";
import { abilityVariant } from "../../match/ability-variant";
import {
  activationCreatures,
  buildActivatePermanentTargetsAction,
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
import { DraftCards } from "./DecisionCard";
import { ActionSheet, type ActionSheetRequest } from "./ActionSheet";
import { anchorOf, CastAmount, CastOptions, castMarks } from "./CastSteps";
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
  useCounter: boolean;
  history: readonly { picks: readonly string[]; useCounter: boolean }[];
  groups: PlayerTarget[][];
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
      const payment = powerPayment(ability, picks, draft.useCounter);
      const select = (next: readonly string[], useCounter: boolean) => {
        if (pending) return;
        setDraft({ ...draft, picks: next, useCounter,
          history: [...draft.history, { picks, useCounter: draft.useCounter }] });
      };
      if (payment) {
        const counter = payment.alternative;
        controls = payment.choice ? (
          <CastOptions label="Payment" disabled={pending}
            options={[
              { value: "tap", label: "Tap" },
              { value: "counter", label: `−${payment.choice.count} ${payment.choice.name}` },
            ]}
            value={counter ? "counter" : "tap"}
            onValueChange={value => select(picks, value === "counter")}
          />
        ) : (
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
          select(next, false);
          return true;
        },
        primary: {
          label, pending, disabled: !valid,
          onActivate: () => {
            if (!valid || pending) return;
            void source.sendAction(returning
              ? buildNinjutsuAction(draft.source, draft.ability, picks[0]!)
              : buildActivateWithCreaturesAction(draft.source, draft.ability, picks, !!payment?.alternative), cancel);
          },
        },
        secondary: prior
          ? { label: "Undo", disabled: pending, onActivate: () =>
              setDraft({ ...draft, ...prior, history: draft.history.slice(0, -1) }) }
          : { label: "Cancel", disabled: pending, onActivate: cancel },
        status: !payment && !returning ? "Power requirement unavailable"
          : returning ? choices.length ? "Return an unblocked attacker" : "No unblocked attackers"
          : station && !picks.length ? "Tap a creature" : null,
      };
      return { ui, controls, panel, sourceFace, stack, cancel, start };
    }
    if (ability.activation?.targetPlans?.length) {
      const grouped = ability.activation.useSlotTargets;
      const { groups } = draft;
      const { targets, ready, last, width } = activationTargets(ability.activation.targetPlans, groups);
      const locked = groups.flat();
      const prior = undoActivationTarget(groups);
      const choose = (target?: PlayerTarget) => {
        if (pending || !target || !targets.some(t => playerTargetKey(t) === playerTargetKey(target)))
          return false;
        setDraft({ ...draft, fallback: null, groups: [...groups.slice(0, -1), [...groups.at(-1)!, target]] });
        return true;
      };
      const ids = new Set(targets.flatMap(t => t.kind === "stack" ? [t.handle] : []));
      if (ids.size) stack = { ids, choose: id => choose(targets.find(t => t.kind === "stack" && t.handle === id)) };
      const offTable = targets.filter(t => !reachableTarget(source, t));
      const count = groups.at(-1)!.length;
      const groupLabel = targetGroupLabel(groups.length, width);
      controls = offTable.length ? (
        <button className={hud.castControl} type="button" disabled={pending} onClick={() => setDraft({
          ...draft, fallback: { kind: "target", object, ability, targets: offTable, multi: false },
        })}>
          <span>{width > 1 ? groupLabel : `${count} selected`}</span>
          <span>Choose card</span>
        </button>
      ) : (
        <div className={hud.castControl} aria-live="polite">
          <span>{groupLabel}</span>
          <span>{count} selected</span>
        </div>
      );
      const advanceGroup = () => {
        if (pending || !ready) return;
        if (!last) return setDraft({ ...draft, fallback: null, groups: [...groups, []] });
        void source.sendAction(buildActivatePermanentTargetsAction(
          draft.source, draft.ability, grouped ? [] : locked, grouped ? groups : undefined,
        ), cancel);
      };
      const current = groups.at(-1)!;
      const zoneOnly = offTable.length === targets.length &&
        current.every(t => !reachableTarget(source, t));
      if ((zoneOnly && (current.length || offTable.length)) || draft.fallback) {
        const cards = [...current, ...offTable].flatMap(target => {
          if (target.kind !== "object") return [];
          const card = snapshot.visibleObjects.find(o => o.handle === target.handle);
          if (!card) return [];
          const name = card.identity.kind === "known" ? card.identity.characteristics.name : "Card";
          return [{ id: card.handle, face: { name, src: faceOf(card) } }];
        });
        const selected = current.flatMap(t => t.kind === "object" ? [t.handle] : []);
        const undo = () => prior && setDraft({ ...draft, fallback: null, groups: prior });
        panel = (
          <DraftCards title={width > 1 ? groupLabel : "Choose targets"} cards={cards}
            selected={selected} enabled={ready} pending={pending} onCancel={cancel}
            {...(prior && { onUndo: undo })}
            onBack={zoneOnly ? undefined : () => setDraft({ ...draft, fallback: null })}
            onConfirm={advanceGroup} confirmLabel={last ? "Confirm" : "Next"}
            onPick={id => {
              const i = current.findIndex(t => t.kind === "object" && t.handle === id);
              if (i >= 0) {
                // Later choices may depend on this one. Rewind to its prefix.
                setDraft({ ...draft, groups: [...groups.slice(0, -1), current.slice(0, i)] });
              } else choose(offTable.find(t => t.kind === "object" && t.handle === id));
            }} />
        );
      }
      const from = "card:" + draft.source;
      ui = {
        ...castMarks(draft.source, locked, targets, variant.paySources),
        offeredSeats: new Set(targets.flatMap(t => t.kind === "seat" ? [t.seatId] : [])),
        lines: [
          ...locked.map(t => ({ from, to: anchorOf(t), tone: "gold" as const })),
          ...(targets.length > offTable.length && !panel ? [{ from, to: "cursor", tone: "preview" as const }] : []),
        ],
        onCard: obj => choose(targets.find(t => t.kind === "object" && t.handle === obj.handle)),
        onSeat: id => choose(targets.find(t => t.kind === "seat" && t.seatId === id)),
        primary: {
          label: last ? "Confirm" : "Next", disabled: !ready, pending,
          onActivate: advanceGroup,
        },
        secondary: prior
          ? { label: "Undo", disabled: pending, onActivate: () => setDraft({ ...draft, groups: prior }) }
          : { label: "Cancel", disabled: pending, onActivate: cancel },
        status: null,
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
        picks: [], useCounter: false, history: [], groups: [[]],
        aiming: classifyAbility(object, action).kind === "target",
        fallback: null,
      });
  }
}
