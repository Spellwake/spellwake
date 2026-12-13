import { useState, type ReactElement } from "react";
import { ArrowDown, ArrowUp, Check, Minus, Plus } from "@spellwake/ui/icons";
import { ActionButton, TextField } from "@spellwake/ui";
import {
  playerTargetKey,
  type PlayerChoice,
  type PlayerDecision,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  attackCostPayment,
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
import { Card, Stepper, manaName, range, type Domain, type Names, type Shared } from "./DecisionCard";
import { TargetList } from "./TargetList";
import { TriggerModes } from "./TriggerModes";
import { LibrarySearch, LibraryTop } from "./LibraryAnswers";
import { PromptChoicePanel } from "./PromptChoicePanel";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";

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
  subject,
  pending,
  onChoose,
}: { domain: Domain<"ordering">; kind: PlayerDecision["kind"] } & Names &
  Shared): ReactElement {
  const [order, setOrder] = useState<string[]>(() => [...domain.objects]);
  const described = new Map(
    domain.labels.map((entry) => [entry.handle, entry.label]),
  );
  const title =
    kind === "order-triggers"
      ? "Order your triggers"
      : kind === "order-graveyard" || kind === "order-resolution-graveyard"
        ? "Order these cards"
        : "Choose the order";
  return (
    <Card label="Choose the order" title={title} subject={subject}>
      <ol className={s.decisionList}>
        {order.map((handle, index) => {
          const name = described.get(handle) ?? nameOf(handle);
          return (
            <li key={handle} className={s.decisionRow}>
              <span className={s.decisionLabel}>
                {index + 1}. {name}
              </span>
              <span className={s.decisionControls}>
                <ActionButton
                  aria-label={`Move ${name} earlier`}
                  icon={<ArrowUp />}
                  disabled={pending || index === 0}
                  onClick={() => setOrder(moved(order, index, index - 1))}
                />
                <ActionButton
                  aria-label={`Move ${name} later`}
                  icon={<ArrowDown />}
                  disabled={pending || index === order.length - 1}
                  onClick={() => setOrder(moved(order, index, index + 1))}
                />
              </span>
            </li>
          );
        })}
      </ol>
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending}
          onClick={() => onChoose({ kind: "ordering", ordered: order })}
        >
          Confirm order
        </ActionButton>
      </div>
    </Card>
  );
}

function CounterRemoval({
  domain,
  nameOf,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"counter-removal"> } & Names & Shared): ReactElement {
  const [draft, setDraft] = useState<CounterDraft>({});
  const left = counterLeft(domain, draft);
  const removing = domain.maximum - left;
  return (
    <Card
      label="Remove counters"
      title={`Remove up to ${plural(domain.maximum, "counter")} from ${nameOf(domain.permanent)}`}
      subject={subject}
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
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending}
          onClick={() => onChoose(counterReply(draft))}
        >
          {removing === 0 ? "Remove none" : `Remove ${removing}`}
        </ActionButton>
      </div>
    </Card>
  );
}

function Prevention({
  domain,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"prevention"> } & Shared): ReactElement {
  const [draft, setDraft] = useState<PreventionDraft>({});
  const left = preventionLeft(domain, draft);
  return (
    <Card
      label="Prevent damage"
      title={`Prevent ${domain.required} damage`}
      subject={subject}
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
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || left !== 0}
          onClick={() => onChoose(preventionReply(draft))}
        >
          {left === 0 ? "Prevent" : `${left} left to place`}
        </ActionButton>
      </div>
    </Card>
  );
}

function Distribution({
  domain,
  labelOf,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"distribution"> } & Names & Shared): ReactElement {
  const [draft, setDraft] = useState<DistributionDraft>({});
  const left = distributionLeft(domain, draft);
  const ready = distributionReady(domain, draft);
  const total = Number(domain.required);
  const minPer = Number(domain.minimumPerTarget);
  return (
    <Card
      label="Distribute"
      title={`Distribute ${domain.required}${minPer > 1 ? ` (min ${minPer} per target)` : ""}`}
      subject={subject}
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
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() => onChoose(distributionReply(domain, draft))}
        >
          {ready ? "Confirm distribution" : `${left} left to assign`}
        </ActionButton>
      </div>
    </Card>
  );
}

function Payment({
  domain,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"payment"> } & Shared): ReactElement {
  const [draft, setDraft] = useState<PaymentDraft>(() =>
    initialPaymentDraft(domain),
  );
  const sum = paymentTotal(draft);
  const required = Number(domain.total);
  const ready = paymentReady(domain, draft);
  const minOf = (color: string): number =>
    Number(
      domain.minimumSpend.find((entry) => entry.color === color)?.amount ?? "0",
    );
  const title = domain.upTo
    ? `Pay up to ${domain.total} mana`
    : `Pay ${domain.total} mana`;

  return (
    <Card label="Payment" title={title} subject={subject}>
      {domain.maximumSpend.map((entry) => {
        const min = minOf(entry.color);
        const max = Number(entry.amount);
        const value = draft[entry.color] ?? min;
        return (
          <Stepper
            key={entry.color}
            label={manaName(entry.color)}
            value={value}
            least={min}
            most={max}
            canAdd={sum < required}
            disabled={pending}
            onStep={(delta) =>
              setDraft((curr) => paymentStep(domain, curr, entry.color, delta))
            }
          />
        );
      })}
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() => onChoose(paymentReply(draft))}
        >
          {ready
            ? sum === 0
              ? "Pay 0"
              : `Pay ${sum} mana`
            : `${required - sum} mana left`}
        </ActionButton>
        {domain.allowDecline && (
          <ActionButton
            disabled={pending}
            onClick={() => onChoose({ kind: "decline" })}
          >
            Decline
          </ActionButton>
        )}
      </div>
    </Card>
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
  draft,
  setDraft,
  labelOf,
  pending,
}: {
  face: CastFaceDomain;
  draft: CastDraft;
  setDraft: React.Dispatch<React.SetStateAction<CastDraft>>;
  labelOf: (target: PlayerTarget) => string;
  pending: boolean;
}): ReactElement {
  const targetlessAlt =
    face.kind === "impulse-cast" &&
    draft.useAlternative &&
    !!face.alternativeTargetless;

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
        <div className={s.decisionRow}>
          <span className={s.decisionLabel}>Value for X</span>
          <TextField
            label="Value for X"
            hideLabel
            type="number"
            treatment="compact-form"
            min={0}
            value={draft.chosenX}
            onValueChange={(value) =>
              setDraft((curr) => ({ ...curr, chosenX: value }))
            }
            style={{ width: 96 }}
          />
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
              const secondLabel = sym.alternateColor
                ? manaName(sym.alternateColor)
                : "2 generic";
              return (
                <div key={symIndex} className={s.decisionRow}>
                  <span className={s.decisionLabel}>
                    Symbol {symIndex + 1}
                  </span>
                  <span className={s.decisionControls}>
                    <ActionButton
                      treatment="compact-form"
                      aria-pressed={picked === "first"}
                      {...(picked === "first" ? { icon: <Check /> } : {})}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) => {
                          const next = [...curr.hybridChoices];
                          next[symIndex] = "first";
                          return { ...curr, hybridChoices: next };
                        })
                      }
                    >
                      {manaName(sym.first)}
                    </ActionButton>
                    <ActionButton
                      treatment="compact-form"
                      aria-pressed={picked === "second"}
                      {...(picked === "second" ? { icon: <Check /> } : {})}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) => {
                          const next = [...curr.hybridChoices];
                          next[symIndex] = "second";
                          return { ...curr, hybridChoices: next };
                        })
                      }
                    >
                      {secondLabel}
                    </ActionButton>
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
                    Mode {mode.index + 1}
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
                      aria-label={`Remove choice ${choiceIndex + 1}: Mode ${mode.index + 1}`}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) => ({
                          ...curr,
                          modes: curr.modes.filter((_, i) => i !== choiceIndex),
                        }))
                      }
                    >
                      #{choiceIndex + 1} Mode {mode.index + 1}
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
              const modeLabel = `Mode ${mode.index + 1}`;
              const maxTargets = mode.multiple
                ? mode.multiple[1]
                : mode.targetRequired
                  ? 1
                  : 0;
              return (
                <div key={mode.index} className={s.decisionRow}>
                  <ActionButton
                    treatment="compact-form"
                    aria-pressed={!!entry}
                    {...(entry ? { icon: <Check /> } : {})}
                    disabled={
                      pending ||
                      (!entry && draft.modes.length >= face.modes!.maximum)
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
                                ...curr.modes,
                                { mode: mode.index, targets: [] },
                              ],
                        };
                      })
                    }
                  >
                    {modeLabel}
                  </ActionButton>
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
                    onClick={() =>
                      setDraft((curr) => ({ ...curr, target }))
                    }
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

function CastChoice({
  domain,
  pool,
  nameOf,
  labelOf,
  subject,
  pending,
  onChoose,
}: {
  domain: CastFaceDomain;
  pool: readonly { color: string; amount: number }[];
} & Names &
  Shared): ReactElement {
  const [draft, setDraft] = useState<CastDraft>(() => initialCastDraft(domain));
  const ready = castFaceReady(domain, draft);
  const spellName = nameOf(domain.spell);
  const title = `${CAST_KIND_TITLES[domain.kind]}: ${spellName}`;

  return (
    <Card label={title} title={title} subject={subject}>
      <CastFaceEditor
        face={domain}
        draft={draft}
        setDraft={setDraft}
        labelOf={labelOf}
        pending={pending}
      />
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() => onChoose(castFaceReply(domain, draft, pool))}
        >
          Cast {spellName}
        </ActionButton>
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "decline" })}
        >
          Decline
        </ActionButton>
      </div>
    </Card>
  );
}

function SplitCastChoice({
  domain,
  pool,
  nameOf,
  labelOf,
  subject,
  pending,
  onChoose,
}: {
  domain: Domain<"split-cast">;
  pool: readonly { color: string; amount: number }[];
} & Names &
  Shared): ReactElement {
  const [side, setSide] = useState<"split-left" | "split-right">(() =>
    domain.left !== null ? "split-left" : "split-right",
  );
  const activeFace =
    side === "split-left" && domain.left !== null ? domain.left : domain.right;
  const [leftDraft, setLeftDraft] = useState<CastDraft>(() =>
    initialCastDraft(domain.left ?? domain.right),
  );
  const [rightDraft, setRightDraft] = useState<CastDraft>(() =>
    initialCastDraft(domain.right),
  );
  const draft = side === "split-left" ? leftDraft : rightDraft;
  const setDraft = side === "split-left" ? setLeftDraft : setRightDraft;
  const ready = castFaceReady(activeFace, draft);
  const spellName = nameOf(domain.right.spell);

  return (
    <Card
      label="Cast split card"
      title={`Cast split spell: ${spellName}`}
      subject={subject}
    >
      {domain.left !== null && (
        <div className={s.decisionRow}>
          <ActionButton
            treatment="compact-form"
            aria-pressed={side === "split-left"}
            {...(side === "split-left" ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() => setSide("split-left")}
          >
            Left half
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            aria-pressed={side === "split-right"}
            {...(side === "split-right" ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() => setSide("split-right")}
          >
            Right half
          </ActionButton>
        </div>
      )}
      <CastFaceEditor
        face={activeFace}
        draft={draft}
        setDraft={setDraft}
        labelOf={labelOf}
        pending={pending}
      />
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() =>
            onChoose(castFaceReply(activeFace, draft, pool, { face: side }))
          }
        >
          Cast {side === "split-left" ? "left half" : "right half"}
        </ActionButton>
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "decline" })}
        >
          Decline
        </ActionButton>
      </div>
    </Card>
  );
}

function AdventureCastChoice({
  domain,
  pool,
  nameOf,
  labelOf,
  subject,
  pending,
  onChoose,
}: {
  domain: Domain<"adventure-cast">;
  pool: readonly { color: string; amount: number }[];
} & Names &
  Shared): ReactElement {
  const [useAdventure, setUseAdventure] = useState<boolean>(
    () => domain.normal === null,
  );
  const activeFace =
    !useAdventure && domain.normal !== null ? domain.normal : domain.adventure;
  const [normalDraft, setNormalDraft] = useState<CastDraft>(() =>
    initialCastDraft(domain.normal ?? domain.adventure),
  );
  const [adventureDraft, setAdventureDraft] = useState<CastDraft>(() =>
    initialCastDraft(domain.adventure),
  );
  const draft = useAdventure ? adventureDraft : normalDraft;
  const setDraft = useAdventure ? setAdventureDraft : setNormalDraft;
  const ready = castFaceReady(activeFace, draft);
  const spellName = nameOf(domain.adventure.spell);

  return (
    <Card
      label="Cast adventure card"
      title={`Cast spell: ${spellName}`}
      subject={subject}
    >
      {domain.normal !== null && (
        <div className={s.decisionRow}>
          <ActionButton
            treatment="compact-form"
            aria-pressed={!useAdventure}
            {...(!useAdventure ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() => setUseAdventure(false)}
          >
            Creature / Normal
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            aria-pressed={useAdventure}
            {...(useAdventure ? { icon: <Check /> } : {})}
            disabled={pending}
            onClick={() => setUseAdventure(true)}
          >
            Adventure
          </ActionButton>
        </div>
      )}
      <CastFaceEditor
        face={activeFace}
        draft={draft}
        setDraft={setDraft}
        labelOf={labelOf}
        pending={pending}
      />
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() =>
            onChoose(
              castFaceReply(
                activeFace,
                draft,
                pool,
                useAdventure ? { adventure: true } : undefined,
              ),
            )
          }
        >
          Cast {useAdventure ? "Adventure" : spellName}
        </ActionButton>
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "decline" })}
        >
          Decline
        </ActionButton>
      </div>
    </Card>
  );
}

function AttackCost({
  domain,
  pool,
  subject,
  pending,
  onChoose,
}: {
  domain: Domain<"attack-cost">;
  pool: readonly { color: string; amount: number }[];
} & Shared): ReactElement {
  const symbols = Number(domain.whitePhyrexian);
  const generic = Number(domain.generic);
  const withMana = attackCostPayment(domain, pool, 0);
  const withLife =
    symbols > 0 ? attackCostPayment(domain, pool, symbols) : null;
  const cost = [
    generic > 0 ? `${generic} mana` : null,
    symbols > 0
      ? `${plural(symbols, "white mana", "white mana")} or ${symbols * 2} life`
      : null,
  ]
    .filter(Boolean)
    .join(" and ");
  return (
    <Card label="Attack cost" title={`Pay ${cost} to attack`} subject={subject}>
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !withMana}
          onClick={() => withMana && onChoose(withMana)}
        >
          Pay with mana
        </ActionButton>
        {symbols > 0 && (
          <ActionButton
            disabled={pending || !withLife}
            onClick={() => withLife && onChoose(withLife)}
          >
            Pay {symbols * 2} life{generic > 0 ? " and mana" : ""}
          </ActionButton>
        )}
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "redeclare-keeping-mana" })}
        >
          Choose attackers again
        </ActionButton>
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "decline" })}
        >
          Don’t pay
        </ActionButton>
      </div>
    </Card>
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
  faceOf,
  pool,
  nameOf,
  labelOf,
  seatNameOf,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  faceOf: (handle: string) => { name: string; src: string | undefined } | null;
  /** The answering player's unspent mana. */
  pool: readonly { color: string; amount: number }[];
  pending: boolean;
  onChoose: (response: PlayerChoice) => void;
} & Names): ReactElement | null {
  const domain = decision.domain;
  const shared = { subject: decision.subjectLabel, pending, onChoose };
  const names = { nameOf, labelOf, seatNameOf };
  switch (domain.kind) {
    case "ordering":
      return (
        <Ordering domain={domain} kind={decision.kind} {...names} {...shared} />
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
      return <Payment domain={domain} {...shared} />;
    case "library-search":
      return <LibrarySearch domain={domain} {...names} {...shared} />;
    case "library-top":
      return <LibraryTop domain={domain} kind={decision.kind} {...shared} />;
    case "trigger-modes":
      return <TriggerModes domain={domain} face={domain.source ? faceOf(domain.source) : null} {...names} {...shared} />;
    case "attack-cost":
      return <AttackCost domain={domain} pool={pool} {...shared} />;
    case "prompt-choice":
      return (
        <PromptChoicePanel
          domain={domain}
          subject={decision.subjectLabel}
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
      return <CastChoice domain={domain} pool={pool} {...names} {...shared} />;
    case "split-cast":
      return (
        <SplitCastChoice domain={domain} pool={pool} {...names} {...shared} />
      );
    case "adventure-cast":
      return (
        <AdventureCastChoice
          domain={domain}
          pool={pool}
          {...names}
          {...shared}
        />
      );
    default:
      return null;
  }
}
