import { useEffect, useMemo, useState, type ReactElement } from "react";
import { attackCostLabel, manaOrder } from "../../match/decision-mana";
import type { DecisionManaSource } from "../../match/action-wiring";
import { ArrowRight, Check, Minus, Plus } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { CompositedTriggerCardSpec } from "./CompositedTriggerCard";
import {
  playerTargetKey,
  type PlayerChoice,
  type PlayerDecision,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  attackCostPayment,
  castFacePrice,
  castFaceReady,
  castFaceReply,
  counterLeft,
  counterReply,
  counterStep,
  distributionLeft,
  distributionReady,
  distributionReply,
  distributionStep,
  initialCastDraft,
  initialPaymentDraft,
  moved,
  paymentReady,
  paymentReply,
  paymentStep,
  paymentTotal,
  preventionLeft,
  preventionReply,
  preventionStep,
  type CastDraft,
  type CastFaceDomain,
  type CounterDraft,
  type DistributionDraft,
  type PaymentDraft,
  type PreventionDraft,
} from "../../match/decision-drafts";
import * as stage from "./decision-stage.css";
import { printedModeLabels } from "../../match/cast-mode-labels";
import { DecisionWorkspace, DecisionStage, RulesText } from "./DecisionStage";
import {
  AllocationTotal,
  CardZone,
  DecisionCardChoice,
  NumberChoice,
  Stepper,
  manaName,
  range,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import { TargetList } from "./TargetList";
import { TriggerModes } from "./TriggerModes";
import { LibrarySearch, LibraryTop } from "./LibraryAnswers";
import { PromptChoicePanel } from "./PromptChoicePanel";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";
import * as fields from "./decision-fields.css";

/** Counter kinds as printed on cards. */
const COUNTER_NAMES: Record<string, string> = {
  "plus-one": "+1/+1",
  "minus-one": "−1/−1",
};
const counterName = (kind: string): string =>
  COUNTER_NAMES[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1);
const plural = (count: number, one: string, many = `${one}s`): string =>
  `${count} ${count === 1 ? one : many}`;

function Ordering({
  domain,
  kind,
  nameOf,
  cardFace,
  triggerFace,
  pending,
  onChoose,
}: {
  domain: Domain<"ordering">;
  kind: PlayerDecision["kind"];
  triggerFace?:
    | ((
        name: string,
        effect?: string,
        handle?: string,
      ) => CompositedTriggerCardSpec | undefined)
    | undefined;
} & Names &
  Shared) {
  const isTriggers = kind === "order-triggers";
  // For triggered abilities, display left-to-right in resolution order
  // (Top of stack / Resolves 1st on the left -> Bottom / Resolves last on the right)
  // and reverse back to bottom-first push order when submitting to the engine.
  const [order, setOrder] = useState(() =>
    isTriggers ? [...domain.objects].reverse() : [...domain.objects],
  );
  const [from, setFrom] = useState<number | null>(null);
  const labels = new Map(
    domain.labels.map((entry) => [entry.handle, entry]),
  );
  const title = isTriggers
    ? "Order your triggers"
    : kind === "order-graveyard" || kind === "order-resolution-graveyard"
      ? "Order cards into graveyard"
      : "Choose the order";
  return (
    <DecisionWorkspace
      wide
      title={title}
      enabled
      pending={pending}
      onConfirm={() =>
        onChoose({
          kind: "ordering",
          ordered: isTriggers ? [...order].reverse() : order,
        })
      }
    >
      <CardZone
        frameless={isTriggers}
        zone="ordering"
        ariaLabel={isTriggers ? "Resolves first to last" : undefined}
        title={
          isTriggers ? (
            <>
              <span>Resolves first</span>
              <ArrowRight className={fields.stackOrderIcon} />
              <span>last</span>
            </>
          ) : (
            "First to last"
          )
        }
      >
        {order.map((handle, index) => {
          const entry = labels.get(handle);
          const triggerName = entry?.label ?? nameOf(handle) ?? "Triggered Ability";
          const label = entry?.oracleText ?? triggerName;
          const trigger = isTriggers
            ? triggerFace?.(triggerName, entry?.oracleText, handle)
            : undefined;
          return (
            <DecisionCardChoice
              key={handle}
              face={
                trigger
                  ? { name: triggerName, trigger }
                  : entry?.oracleText
                    ? { name: label }
                    : cardFace?.(handle, label) ?? { name: label }
              }
              oracleText={trigger ? undefined : entry?.oracleText}
              index={index}
              move={
                order.length > 1
                  ? {
                      reorder(to) {
                        setOrder((curr) => moved(curr, index, to));
                        setFrom(null);
                      },
                    }
                  : undefined
              }
              selected={from === index}
              disabled={pending}
              onClick={() => {
                if (from === null) {
                  setFrom(index);
                  return;
                }
                setOrder(moved(order, from, index));
                setFrom(null);
              }}
            />
          );
        })}
      </CardZone>
    </DecisionWorkspace>
  );
}

function CounterRemoval({
  domain,
  nameOf,
  face,
  pending,
  onChoose,
}: { domain: Domain<"counter-removal"> } & Names & Shared): ReactElement {
  const [draft, setDraft] = useState<CounterDraft>({});
  const left = counterLeft(domain, draft);
  const removing = domain.maximum - left;
  return (
    <DecisionWorkspace
      label="Remove counters"
      title={`Remove up to ${plural(domain.maximum, "counter")} from ${nameOf(domain.permanent)}`}
      face={face}
      pending={pending}
      enabled={true}
      onConfirm={() => onChoose(counterReply(draft))}
    >
      {domain.available.map((entry) => (
        <Stepper
          key={entry.kind}
          label={`${counterName(entry.kind)} counters`}
          value={draft[entry.kind] ?? 0}
          most={entry.count}
          canAdd={left > 0}
          disabled={pending}
          onStep={(delta) =>
            setDraft(counterStep(domain, draft, entry.kind, delta))
          }
        />
      ))}
      <AllocationTotal
        assigned={removing}
        total={domain.maximum}
        unit="selected"
      />
    </DecisionWorkspace>
  );
}
function Prevention({
  domain,
  face,
  pending,
  onChoose,
}: { domain: Domain<"prevention"> } & Shared): ReactElement {
  const [draft, setDraft] = useState<PreventionDraft>({});
  const left = preventionLeft(domain, draft);
  return (
    <DecisionWorkspace
      label="Prevent damage"
      title={`Prevent ${domain.required} damage`}
      face={face}
      pending={pending}
      enabled={left === 0}
      onConfirm={() => onChoose(preventionReply(draft))}
    >
      {domain.attempts.map((attempt) => (
        <Stepper
          key={attempt.attempt}
          label={attempt.label}
          value={draft[attempt.attempt] ?? 0}
          most={Number(attempt.maximum)}
          canAdd={left > 0}
          disabled={pending}
          onStep={(delta) =>
            setDraft(preventionStep(domain, draft, attempt.attempt, delta))
          }
        />
      ))}
      <AllocationTotal
        assigned={Number(domain.required) - left}
        total={Number(domain.required)}
      />
    </DecisionWorkspace>
  );
}
function Distribution({
  domain,
  labelOf,
  face,
  pending,
  onChoose,
}: { domain: Domain<"distribution"> } & Names & Shared): ReactElement {
  const [draft, setDraft] = useState<DistributionDraft>({});
  const left = distributionLeft(domain, draft);
  const ready = distributionReady(domain, draft);
  const total = Number(domain.required);
  const minPer = Number(domain.minimumPerTarget);
  return (
    <DecisionWorkspace
      label="Distribute"
      title={`Distribute ${domain.required}${minPer > 1 ? ` (min ${minPer} per target)` : ""}`}
      face={face}
      pending={pending}
      enabled={ready}
      onConfirm={() => onChoose(distributionReply(domain, draft))}
    >
      {domain.targets.map((target) => {
        const key = playerTargetKey(target);
        const value = draft[key] ?? 0;
        const stepNeeded = value === 0 ? Math.max(1, minPer) : 1;
        return (
          <Stepper
            key={key}
            label={labelOf(target)}
            value={value}
            most={total}
            canAdd={left >= stepNeeded}
            disabled={pending}
            onStep={(delta) =>
              setDraft((curr) => distributionStep(domain, curr, target, delta))
            }
          />
        );
      })}
      <AllocationTotal assigned={total - left} total={total} />
    </DecisionWorkspace>
  );
}
function Payment({
  domain,
  pool,
  manaSources,
  onActivateMana,
  face,
  pending,
  onChoose,
}: {
  domain: Domain<"payment">;
  pool: readonly { color: string; amount: number }[];
  manaSources?: readonly DecisionManaSource[] | undefined;
  onActivateMana?: ((source: string, ability: string) => void) | undefined;
} & Shared): ReactElement {
  const poolKey = pool.map((p) => `${p.color}:${p.amount}`).join(",");
  const effectiveDomain = useMemo<Domain<"payment">>(() => {
    const byColor = new Map(pool.map((p) => [p.color, p.amount]));
    return {
      ...domain,
      maximumSpend: domain.maximumSpend.map((entry) => {
        const available = byColor.get(entry.color) ?? 0;
        const capped = Math.min(Number(entry.amount), available);
        return { ...entry, amount: String(Math.max(0, capped)) };
      }),
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [domain, poolKey]);

  const [draft, setDraft] = useState<PaymentDraft>(() =>
    initialPaymentDraft(effectiveDomain),
  );
  useEffect(() => {
    setDraft(initialPaymentDraft(effectiveDomain));
  }, [effectiveDomain]);

  const sum = paymentTotal(draft);
  const required = Number(effectiveDomain.total);
  const ready = paymentReady(effectiveDomain, draft);
  const minOf = (color: string): number =>
    Number(
      effectiveDomain.minimumSpend.find((entry) => entry.color === color)
        ?.amount ?? "0",
    );
  const totalAvailable = effectiveDomain.maximumSpend.reduce(
    (acc, entry) => acc + Number(entry.amount),
    0,
  );
  const visibleEntries = [...effectiveDomain.maximumSpend]
    .filter((entry) => Number(entry.amount) > 0 || minOf(entry.color) > 0)
    .sort((a, b) => manaOrder(a.color, b.color));
  const title = effectiveDomain.upTo
    ? `Pay up to ${effectiveDomain.total} mana`
    : `Pay ${effectiveDomain.total} mana`;

  return (
    <DecisionWorkspace
      label="Payment"
      title={title}
      face={face}
      pending={pending}
      enabled={ready}
      onCancel={
        effectiveDomain.allowDecline
          ? () => onChoose({ kind: "decline" })
          : undefined
      }
      onConfirm={() => onChoose(paymentReply(draft))}
    >
      {visibleEntries.length === 0 ? (
        <p className={p.promptHint}>
          {manaSources && manaSources.length > 0 && onActivateMana
            ? effectiveDomain.allowDecline
              ? "No mana in pool. Tap mana sources below or on the battlefield, or decline."
              : "No mana in pool. Tap mana sources below or on the battlefield to pay."
            : effectiveDomain.allowDecline
              ? "No mana in pool. Tap mana sources on the battlefield, or decline."
              : "No mana in pool. Tap mana sources on the battlefield to pay."}
        </p>
      ) : (
        visibleEntries.map((entry) => {
          const min = minOf(entry.color);
          const max = Number(entry.amount);
          const value = draft[entry.color] ?? min;
          return (
            <Stepper
              key={entry.color}
              label={manaName(entry.color)}
              color={entry.color}
              value={value}
              least={min}
              most={max}
              canAdd={sum < required}
              disabled={pending}
              onStep={(delta) =>
                setDraft((curr) =>
                  paymentStep(effectiveDomain, curr, entry.color, delta),
                )
              }
            />
          );
        })
      )}
      {!effectiveDomain.upTo && totalAvailable < required && visibleEntries.length > 0 && (
        <p className={p.promptHint}>
          Tap more mana sources{manaSources && manaSources.length > 0 && onActivateMana ? " below or" : ""} on the battlefield{effectiveDomain.allowDecline ? ", or decline" : ""}.
        </p>
      )}
      {manaSources &&
        manaSources.length > 0 &&
        onActivateMana &&
        (visibleEntries.length === 0 || (!effectiveDomain.upTo && totalAvailable < required)) && (
          <div className={p.subGroup}>
            <span className={p.promptHint}>Tap mana sources</span>
            <div className={s.decisionRow}>
              {manaSources.slice(0, 12).map((src) => (
                <ActionButton
                  key={`${src.source}:${src.ability}`}
                  treatment="compact-form"
                  disabled={pending}
                  onClick={() => onActivateMana(src.source, src.ability)}
                >
                  <RulesText text={src.label} />
                </ActionButton>
              ))}
            </div>
          </div>
        )}
      <AllocationTotal assigned={sum} total={required} unit="mana" />
    </DecisionWorkspace>
  );
}
const CAST_KIND_TITLES: Record<CastFaceDomain["kind"], string> = {
  "impulse-cast": "Cast from exile",
  "madness-cast": "Cast for madness",
  "suspended-cast": "Cast suspended spell",
  "rebound-cast": "Cast via rebound",
  "cascade-cast": "Cast via cascade",
};

function CastFaceEditor({
  face,
  rulesText,
  draft,
  setDraft,
  labelOf,
  pending,
}: {
  face: CastFaceDomain;
  rulesText: string | undefined;
  draft: CastDraft;
  setDraft: React.Dispatch<React.SetStateAction<CastDraft>>;
  labelOf: (target: PlayerTarget) => string;
  pending: boolean;
}): ReactElement {
  const modeLabels = printedModeLabels(
    rulesText,
    face.kind === "impulse-cast" ? face.modes?.modes : undefined,
  );
  const modeName = (index: number) =>
    modeLabels.get(index) ?? `Mode ${index + 1}`;
  const targetlessAlt =
    face.kind === "impulse-cast" &&
    draft.useAlternative &&
    !!face.alternativeTargetless;
  const cost =
    face.kind === "impulse-cast" && draft.useAlternative
      ? face.alternativePrice
      : face.kind === "impulse-cast" || face.kind === "madness-cast"
        ? face
        : null;

  return (
    <>
      {face.kind === "impulse-cast" && face.allowsAlternative && (
        <div className={s.decisionRow}>
          <ActionButton
            treatment="compact-form"
            aria-pressed={!draft.useAlternative}
            {...(!draft.useAlternative ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() =>
              setDraft((curr) => ({ ...curr, useAlternative: false }))
            }
          >
            Standard cost
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            aria-pressed={draft.useAlternative}
            {...(draft.useAlternative ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() =>
              setDraft((curr) => ({ ...curr, useAlternative: true }))
            }
          >
            Alternative cost
          </ActionButton>
        </div>
      )}
      {face.allowsX && (
        <NumberChoice
          label="Value of X"
          minimum="0"
          value={draft.chosenX}
          disabled={pending}
          onChange={(value) =>
            setDraft((curr) => ({ ...curr, chosenX: value }))
          }
        />
      )}
      {face.allowsX && cost && (
        <div className={p.promptHint}>
          {draft.useAlternative ? "Alternative cost" : "Base cost"} ·{" "}
          {[
            ...(BigInt(cost.generic) > 0n ? [cost.generic + " generic"] : []),
            ...cost.required.map(
              (entry) => entry.amount + " " + manaName(entry.color),
            ),
          ].join(", ") || "0"}
        </div>
      )}
      {!draft.useAlternative &&
        face.kind === "impulse-cast" &&
        face.hybridSymbols &&
        face.hybridSymbols.length > 0 && (
          <div className={p.subGroup}>
            <span className={p.promptHint}>Hybrid mana symbols</span>
            {face.hybridSymbols.map((sym, symIndex) => {
              const picked = draft.hybridChoices[symIndex] ?? "first";
              const sides = [
                { side: "first", label: manaName(sym.first) },
                { side: "second", label: sym.alternateColor
                  ? manaName(sym.alternateColor) : sym.secondIsLife ? "2 life" : "2 generic" },
                ...(sym.phyrexian ? [{ side: "third", label: "2 life" } as const] : []),
              ] as const;
              return (
                <div key={symIndex} className={s.decisionRow}>
                  <span className={s.decisionLabel}>Symbol {symIndex + 1}</span>
                  <span className={s.decisionControls}>
                    {sides.map(({ side, label }) => (
                      <ActionButton
                        key={side}
                        treatment="compact-form"
                        aria-pressed={picked === side}
                        {...(picked === side ? { icon: <Check /> } : {})}
                        disabled={pending}
                        onClick={() =>
                          setDraft((curr) => {
                            const next = [...curr.hybridChoices];
                            next[symIndex] = side;
                            return { ...curr, hybridChoices: next };
                          })
                        }
                      >
                        {label}
                      </ActionButton>
                    ))}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      {!targetlessAlt && face.kind === "impulse-cast" && face.fixedTargets && (
        <>
          {face.fixedTargets.map((slot, slotIndex) => (
            <div key={slotIndex} className={p.subGroup}>
              <span className={p.promptHint}>Target {slotIndex + 1}</span>
              <div className={s.decisionRow}>
                {slot.map((target) => {
                  const key = playerTargetKey(target);
                  const active =
                    draft.fixedTargets[slotIndex] !== null &&
                    draft.fixedTargets[slotIndex] !== undefined &&
                    playerTargetKey(draft.fixedTargets[slotIndex]!) === key;
                  return (
                    <ActionButton
                      key={key}
                      treatment="compact-form"
                      aria-pressed={active}
                      {...(active ? { icon: <Check /> } : {})}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) => {
                          const next = [...curr.fixedTargets];
                          next[slotIndex] = target;
                          return { ...curr, fixedTargets: next };
                        })
                      }
                    >
                      {labelOf(target)}
                    </ActionButton>
                  );
                })}
              </div>
            </div>
          ))}
        </>
      )}
      {!targetlessAlt &&
        face.kind === "impulse-cast" &&
        face.permanentTargets && (
          <div className={p.subGroup}>
            <span className={p.promptHint}>
              Choose{" "}
              {range(
                face.permanentTargets.minimum,
                face.permanentTargets.maximum,
              )}{" "}
              targets
            </span>
            <div className={s.decisionRow}>
              {face.permanentTargets.targets.map((target) => {
                const key = playerTargetKey(target);
                const active = draft.permanentTargets.some(
                  (t) => playerTargetKey(t) === key,
                );
                return (
                  <ActionButton
                    key={key}
                    treatment="compact-form"
                    aria-pressed={active}
                    {...(active ? { icon: <Check /> } : {})}
                    disabled={
                      pending ||
                      (!active &&
                        draft.permanentTargets.length >=
                          face.permanentTargets!.maximum)
                    }
                    onClick={() =>
                      setDraft((curr) => {
                        const exists = curr.permanentTargets.some(
                          (t) => playerTargetKey(t) === key,
                        );
                        return {
                          ...curr,
                          permanentTargets: exists
                            ? curr.permanentTargets.filter(
                                (t) => playerTargetKey(t) !== key,
                              )
                            : [...curr.permanentTargets, target],
                        };
                      })
                    }
                  >
                    {labelOf(target)}
                  </ActionButton>
                );
              })}
            </div>
          </div>
        )}
      {!targetlessAlt && face.kind === "impulse-cast" && face.modes && (
        <div className={p.subGroup}>
          <span className={p.promptHint}>
            Choose {range(face.modes.minimum, face.modes.maximum)}{" "}
            {face.modes.maximum === 1 ? "mode" : "modes"}
            {face.modes.allowRepeat ? " (repeats allowed)" : ""}
          </span>
          {face.modes.allowRepeat ? (
            <>
              <div className={s.decisionRow}>
                {face.modes.modes.map((mode) => (
                  <ActionButton
                    key={mode.index}
                    treatment="compact-form"
                    icon={<Plus />}
                    disabled={
                      pending || draft.modes.length >= face.modes!.maximum
                    }
                    onClick={() =>
                      setDraft((curr) => ({
                        ...curr,
                        modes: [
                          ...curr.modes,
                          { mode: mode.index, targets: [] },
                        ],
                      }))
                    }
                  >
                    <RulesText text={modeName(mode.index)} />
                  </ActionButton>
                ))}
              </div>
              {draft.modes.map((entry, choiceIndex) => {
                const mode = face.modes!.modes.find(
                  (m) => m.index === entry.mode,
                );
                if (!mode) return null;
                const maxTargets = mode.multiple
                  ? mode.multiple[1]
                  : mode.targetRequired
                    ? 1
                    : 0;
                return (
                  <div key={choiceIndex} className={s.decisionRow}>
                    <ActionButton
                      treatment="compact-form"
                      icon={<Minus />}
                      aria-label={`Remove choice ${choiceIndex + 1}: ${modeName(mode.index)}`}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) => ({
                          ...curr,
                          modes: curr.modes.filter((_, i) => i !== choiceIndex),
                        }))
                      }
                    >
                      #{choiceIndex + 1} {modeName(mode.index)}
                    </ActionButton>
                    {mode.targets.map((target) => {
                      const key = playerTargetKey(target);
                      const isChosen = entry.targets.some(
                        (t) => playerTargetKey(t) === key,
                      );
                      return (
                        <ActionButton
                          key={key}
                          treatment="compact-form"
                          aria-pressed={isChosen}
                          {...(isChosen ? { icon: <Check /> } : {})}
                          disabled={
                            pending ||
                            (!isChosen &&
                              maxTargets > 1 &&
                              entry.targets.length >= maxTargets)
                          }
                          onClick={() =>
                            setDraft((curr) => ({
                              ...curr,
                              modes: curr.modes.map((m, i) => {
                                if (i !== choiceIndex) return m;
                                if (isChosen) {
                                  return {
                                    ...m,
                                    targets: m.targets.filter(
                                      (t) => playerTargetKey(t) !== key,
                                    ),
                                  };
                                }
                                if (maxTargets === 1) {
                                  return { ...m, targets: [target] };
                                }
                                return {
                                  ...m,
                                  targets: [...m.targets, target],
                                };
                              }),
                            }))
                          }
                        >
                          {labelOf(target)}
                        </ActionButton>
                      );
                    })}
                  </div>
                );
              })}
            </>
          ) : (
            face.modes.modes.map((mode) => {
              const entry = draft.modes.find((m) => m.mode === mode.index);
              const modeLabel = modeName(mode.index);
              const maxTargets = mode.multiple
                ? mode.multiple[1]
                : mode.targetRequired
                  ? 1
                  : 0;
              return (
                <div key={mode.index} className={p.subGroup}>
                  <div className={stage.option} data-picked={!!entry}>
                    <button
                      type="button"
                      className={stage.effect}
                      data-choice={mode.index}
                      aria-pressed={!!entry}
                      disabled={
                        pending ||
                        (!entry &&
                          face.modes!.maximum > 1 &&
                          draft.modes.length >= face.modes!.maximum)
                      }
                      onClick={() =>
                        setDraft((curr) => {
                          const hasMode = curr.modes.some(
                            (m) => m.mode === mode.index,
                          );
                          return {
                            ...curr,
                            modes: hasMode
                              ? curr.modes.filter((m) => m.mode !== mode.index)
                              : [
                                  ...(face.modes!.maximum === 1
                                    ? []
                                    : curr.modes),
                                  { mode: mode.index, targets: [] },
                                ],
                          };
                        })
                      }
                    >
                      <span>
                        <RulesText text={modeLabel} />
                      </span>
                      {entry && <Check aria-hidden="true" />}
                    </button>
                  </div>
                  {entry &&
                    mode.targets.map((target) => {
                      const key = playerTargetKey(target);
                      const isChosen = entry.targets.some(
                        (t) => playerTargetKey(t) === key,
                      );
                      return (
                        <ActionButton
                          key={key}
                          treatment="compact-form"
                          aria-pressed={isChosen}
                          {...(isChosen ? { icon: <Check /> } : {})}
                          disabled={
                            pending ||
                            (!isChosen &&
                              maxTargets > 1 &&
                              entry.targets.length >= maxTargets)
                          }
                          onClick={() =>
                            setDraft((curr) => ({
                              ...curr,
                              modes: curr.modes.map((m) => {
                                if (m.mode !== mode.index) return m;
                                if (isChosen) {
                                  return {
                                    ...m,
                                    targets: m.targets.filter(
                                      (t) => playerTargetKey(t) !== key,
                                    ),
                                  };
                                }
                                if (maxTargets === 1) {
                                  return { ...m, targets: [target] };
                                }
                                return {
                                  ...m,
                                  targets: [...m.targets, target],
                                };
                              }),
                            }))
                          }
                        >
                          {labelOf(target)}
                        </ActionButton>
                      );
                    })}
                </div>
              );
            })
          )}
        </div>
      )}
      {!targetlessAlt &&
        !(
          face.kind === "impulse-cast" &&
          (face.fixedTargets || face.permanentTargets || face.modes)
        ) &&
        face.targetRequired && (
          <div className={p.subGroup}>
            <span className={p.promptHint}>Choose a target</span>
            <div className={s.decisionRow}>
              {face.targets.map((target) => {
                const key = playerTargetKey(target);
                const active =
                  draft.target !== null &&
                  playerTargetKey(draft.target) === key;
                return (
                  <ActionButton
                    key={key}
                    treatment="compact-form"
                    aria-pressed={active}
                    {...(active ? { icon: <Check /> } : {})}
                    disabled={pending}
                    onClick={() => setDraft((curr) => ({ ...curr, target }))}
                  >
                    {labelOf(target)}
                  </ActionButton>
                );
              })}
            </div>
          </div>
        )}
    </>
  );
}

type Route = {
  id: string;
  label: string;
  face: CastFaceDomain;
  variant?: Parameters<typeof castFaceReply>[3];
};

function CastChoice({
  manaSources,
  domain,
  pool,
  nameOf,
  cardFace,
  labelOf,
  pending,
  onChoose,
}: {
  manaSources?: readonly DecisionManaSource[] | undefined;
  domain: CastFaceDomain | Domain<"split-cast"> | Domain<"adventure-cast">;
  pool: readonly { color: string; amount: number }[];
} & Names &
  Shared) {
  const [route, setRoute] = useState<string | null>(null);
  const [picks, setPicks] = useState<string[]>([]);
  const options = (manaSources ?? []).flatMap(src => (src.castMana ?? []).map((output, i) =>
    ({ ...src, output, key: JSON.stringify([src.source, src.ability, i]) })));
  const selected = options.filter(o => picks.includes(o.key));
  const [previous, setPrevious] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, CastDraft>>({});
  const spell =
    domain.kind === "split-cast"
      ? domain.right.spell
      : domain.kind === "adventure-cast"
        ? domain.adventure.spell
        : domain.spell;
  const name = nameOf(spell);
  const names = name.split(" // ");
  const source = cardFace?.(spell) ?? { name };
  const routes: Route[] = [];
  if (domain.kind === "split-cast") {
    if (domain.left)
      routes.push({
        id: "left",
        face: domain.left,
        label: names.length > 1 ? names[0]! : "Left half",
        variant: { face: "split-left" },
      });
    routes.push({
      id: "right",
      face: domain.right,
      label: names[1] ?? "Right half",
      variant: { face: "split-right" },
    });
  } else if (domain.kind === "adventure-cast") {
    if (domain.normal)
      routes.push({
        id: "normal",
        face: domain.normal,
        label: names[0] || "Creature",
      });
    routes.push({
      id: "adventure",
      face: domain.adventure,
      label: names[1] ?? "Adventure",
      variant: { adventure: true },
    });
  } else routes.push({ id: "cast", face: domain, label: "Cast " + name });
  const title =
    domain.kind === "split-cast" || domain.kind === "adventure-cast"
      ? "Choose how to cast"
      : CAST_KIND_TITLES[domain.kind];
  const active = routes.find((r) => r.id === route);
  if (!active) {
    return (
      <DecisionStage
        title={title}
        focusId={previous}
        selected={previous ? [previous] : []}
        face={source}
        pending={pending}
        choices={routes.map(({ id, label }) => ({ id, label }))}
        onCancel={() => onChoose({ kind: "decline" })}
        onChoose={(id) => {
          const chosen = routes.find((r) => r.id === id);
          if (!chosen) return;
          const face = chosen.face;
          if (
            (options.length > 0 && (face.kind === "madness-cast" || face.kind === "impulse-cast") &&
              (BigInt(face.generic) > 0n || face.required.length > 0)) ||
            face.allowsX ||
            face.targetRequired ||
            (face.kind === "impulse-cast" &&
              (face.allowsAlternative ||
                face.fixedTargets ||
                face.permanentTargets ||
                face.modes ||
                face.hybridSymbols?.length))
          ) {
            setRoute(id);
            return;
          }
          onChoose(
            castFaceReply(face, initialCastDraft(face), pool, chosen.variant),
          );
        }}
      />
    );
  }
  const { id, face, variant } = active;
  const draft = drafts[id] ?? initialCastDraft(face);
  const needsMana = !!castFacePrice(face, draft);
  const reply = castFaceReply(face, draft, pool, variant, needsMana ? selected : []);
  return (
    <DecisionWorkspace
      title={face.allowsX ? "Choose X" : active.label}
      face={source}
      pending={pending}
      onBack={() => {
        setPrevious(id);
        setPicks([]);
        setRoute(null);
      }}
      enabled={castFaceReady(face, draft) && (!needsMana || !!("payment" in reply && reply.payment))}
      onConfirm={() => onChoose(reply)}
    >
      {needsMana && options.length > 0 && (
        <div className={p.subGroup}>
          <span className={p.promptHint}>Choose mana sources to tap when you cast.</span>
          <div className={s.decisionRow}>
            {options.map(({ source, key, label, output }) => (
              <ActionButton key={key} treatment="compact-form" disabled={pending}
                aria-pressed={picks.includes(key)}
                {...(picks.includes(key) ? { icon: <Check /> } : {})}
                onClick={() => setPicks(current => {
                  const rest = current.filter(k => !options.some(o => o.source === source && o.key === k));
                  return current.includes(key) ? rest : [...rest, key];
                })}>
                {label} · {output.produces.map(m => m.amount + " " + manaName(m.color)).join(" + ")}
              </ActionButton>
            ))}
          </div>
        </div>
      )}
      <CastFaceEditor
        rulesText={source.rulesText}
        face={face}
        draft={draft}
        setDraft={(update) =>
          setDrafts((curr) => ({
            ...curr,
            [id]:
              typeof update === "function"
                ? update(curr[id] ?? initialCastDraft(face))
                : update,
          }))
        }
        labelOf={labelOf}
        pending={pending}
      />
    </DecisionWorkspace>
  );
}
function AttackCost({
  domain,
  pool,
  face,
  pending,
  onChoose,
}: {
  domain: Domain<"attack-cost">;
  pool: readonly { color: string; amount: number }[];
} & Shared): ReactElement {
  const symbols = Number(domain.whitePhyrexian);
  const generic = Number(domain.generic);
  const [life, setLife] = useState("0");
  const split = Number(life);
  const label = (paid: number) =>
    attackCostLabel(generic, symbols - paid, paid * 2);
  // Large taxes must not produce an unbounded list of combinations.
  const amounts = symbols > 3 ? [0, symbols] : Array.from({ length: symbols + 1 }, (_, i) => i);
  const payments = [...new Set(amounts)].filter((n) => Number.isSafeInteger(n) && n >= 0 && n <= symbols)
    .map((n) => ({ id: String(n), label: label(n), reply: attackCostPayment(domain, pool, n) }));
  const actions = [
    { id: "again", label: "Choose attackers again" },
    { id: "decline", label: "Don’t pay" },
  ];
  const [editing, setEditing] = useState(false);
  if (editing) {
    const payment = /^\d+$/.test(life) && Number.isSafeInteger(split) ? attackCostPayment(domain, pool, split) : null;
    return (
      <DecisionWorkspace title="Pay for white Phyrexian mana" face={face} pending={pending}
        onBack={() => setEditing(false)} enabled={!!payment}
        onConfirm={() => { if (payment) onChoose(payment); }}>
        <NumberChoice label="Symbols paid with life" minimum="0" maximum={String(symbols)}
          disabled={pending} value={life} onChange={setLife} />
        <output className={fields.total}>
          {payment && <span><RulesText text={label(split)} /></span>}
        </output>
      </DecisionWorkspace>
    );
  }
  return (
    <DecisionStage
      title="Pay to attack"
      face={face}
      pending={pending}
      choices={[
        ...payments.map(({ id, label, reply }) => ({ id, label, disabled: !reply })),
        ...(symbols > 3 ? [{ id: "split", label: "Split between mana and life" }] : []),
        ...actions,
      ]}
      onChoose={(id) => {
        const payment = payments.find((p) => p.id === id);
        if (payment?.reply) onChoose(payment.reply);
        else if (id === "split") setEditing(true);
        else if (id === "again") onChoose({ kind: "redeclare-keeping-mana" });
        else if (id === "decline") onChoose({ kind: "decline" });
      }}
    />
  );
}
/** The kinds of question this file answers. */
export const BUILT_ANSWERS: ReadonlySet<PlayerDecision["domain"]["kind"]> =
  new Set([
    "ordering",
    "target-list",
    "counter-removal",
    "prevention",
    "trigger-modes",
    "attack-cost",
    "prompt-choice",
    "distribution",
    "payment",
    "library-search",
    "library-top",
    "impulse-cast",
    "madness-cast",
    "suspended-cast",
    "rebound-cast",
    "cascade-cast",
    "split-cast",
    "adventure-cast",
  ]);

/**
 * The questions answered by building something up before sending it.
 * Null for any other question handled directly in DecisionPanel.
 */
export function DecisionAnswer({
  decision,
  subjectFace,
  faceByName,
  faceOf,
  triggerFace,
  pool,
  manaSources,
  onActivateMana,
  nameOf,
  labelOf,
  seatNameOf,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  subjectFace?: string | undefined;
  faceByName?: ReadonlyMap<string, string> | undefined;
  faceOf: (
    handle: string,
  ) => { name: string; src: string | undefined; rulesText?: string } | null;
  triggerFace?: (
    name: string,
    effect?: string,
    handle?: string,
    preferTriggerForPermanent?: boolean,
  ) => CompositedTriggerCardSpec | undefined;
  /** The answering player's unspent mana. */
  pool: readonly { color: string; amount: number }[];
  /** Usable battlefield mana abilities when paying a decision cost. */
  manaSources?: readonly DecisionManaSource[] | undefined;
  onActivateMana?: ((source: string, ability: string) => void) | undefined;
  pending: boolean;
  onChoose: (response: PlayerChoice) => void;
} & Names): ReactElement | null {
  const domain = decision.domain;
  const cardFace = (handle: string, label?: string) => {
    const known = faceOf(handle);
    const name = label || known?.name || nameOf(handle) || "Card";
    return {
      name,
      src: known?.src ?? faceByName?.get(name),
      rulesText: known?.rulesText,
    };
  };
  const promptTrigger =
    domain.kind === "prompt-choice" && decision.subjectLabel
      ? triggerFace?.(decision.subjectLabel, undefined, undefined, true)
      : undefined;
  const face = decision.subjectLabel
    ? {
        name: decision.subjectLabel,
        src: subjectFace,
        ...(promptTrigger ? { trigger: promptTrigger } : {}),
      }
    : null;
  const shared = {
    subject: decision.subjectLabel,
    face,
    cardFace,
    pending,
    onChoose,
  };
  const names = { nameOf, labelOf, seatNameOf };
  switch (domain.kind) {
    case "ordering":
      return (
        <Ordering
          domain={domain}
          kind={decision.kind}
          triggerFace={triggerFace}
          {...names}
          {...shared}
        />
      );
    case "target-list":
      return (
        <TargetList
          domain={domain}
          kind={decision.kind}
          {...names}
          {...shared}
        />
      );
    case "counter-removal":
      return <CounterRemoval domain={domain} {...names} {...shared} />;
    case "prevention":
      return <Prevention domain={domain} {...shared} />;
    case "distribution":
      return <Distribution domain={domain} {...names} {...shared} />;
    case "payment":
      return (
        <Payment
          domain={domain}
          pool={pool}
          manaSources={manaSources}
          onActivateMana={onActivateMana}
          {...shared}
        />
      );
    case "library-search":
      return <LibrarySearch domain={domain} {...names} {...shared} />;
    case "library-top":
      return <LibraryTop domain={domain} kind={decision.kind} {...shared} />;
    case "trigger-modes":
      return (
        <TriggerModes
          domain={domain}
          {...names}
          {...shared}
          face={(domain.source ? faceOf(domain.source) : null) ?? face}
        />
      );
    case "attack-cost":
      return <AttackCost domain={domain} pool={pool} {...shared} />;
    case "prompt-choice":
      return (
        <PromptChoicePanel
          domain={domain}
          face={face}
          cardFace={cardFace}
          nameOf={nameOf}
          labelOf={labelOf}
          seatNameOf={seatNameOf}
          pending={pending}
          onChoose={onChoose}
        />
      );
    case "impulse-cast":
    case "madness-cast":
    case "suspended-cast":
    case "rebound-cast":
    case "cascade-cast":
    case "split-cast":
    case "adventure-cast":
      return <CastChoice domain={domain} manaSources={manaSources} pool={pool} {...names} {...shared} />;
    default:
      return null;
  }
}
