import { useEffect, useMemo, useState, type ReactElement } from "react";
import { combatPaymentLabel, manaOrder, toggleReversal } from "../../match/decision-mana";
import type { DecisionManaSource } from "../../match/action-wiring";
import { decisionOrder, orderTitle, type ViewerFace } from "../../match/decision-display";
import { useDecisionPrints } from "../../match/use-decision-prints";
import { immediateSpell } from "../../match/resolution-cast";
import type { MatchPrints } from "../../match/match-prints";
import { ArrowRight } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { CompositedTriggerCardSpec } from "./CompositedTriggerCard";
import {
  playerTargetKey,
  untapSelectionIssue,
  type PlayerChoice,
  type PlayerDecision,
  type PlayerObject,
} from "@spellwake/application-contracts";
import {
  attackCostPayment,
  counterLeft,
  counterReply,
  counterStep,
  distributionLeft,
  distributionReady,
  distributionReply,
  distributionStep,
  initialPaymentDraft,
  moved,
  paymentReady,
  paymentReply,
  paymentStep,
  paymentTotal,
  preventionLeft,
  preventionReply,
  preventionStep,
  type CounterDraft,
  type DistributionDraft,
  type PaymentDraft,
  type PreventionDraft,
} from "../../match/decision-drafts";
import { DecisionWorkspace, DecisionStage, RulesText } from "./DecisionStage";
import { useDecisionHistory } from "./use-decision-history";
import {
  AllocationTotal,
  CardZone,
  DecisionCardChoice,
  NumberChoice,
  Stepper,
  manaName,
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
  subject,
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
  const [order, setOrder, undo] = useDecisionHistory(() =>
    decisionOrder(kind, domain.objects),
  );
  const [from, setFrom] = useState<number | null>(null);
  const labels = new Map(
    domain.labels.map((entry) => [entry.handle, entry]),
  );
  const title = orderTitle(kind, subject);
  function relocate(index: number, to: number) {
    if (index !== to && to >= 0 && to < order.length)
      setOrder((curr) => moved(curr, index, to));
    setFrom(null);
  }
  return (
    <DecisionWorkspace
      wide
      title={title}
      enabled
      onUndo={from !== null ? () => setFrom(null) : undo}
      pending={pending}
      onConfirm={() =>
        onChoose({
          kind: "ordering",
          ordered: decisionOrder(kind, order),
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
            kind === "order-graveyard" || kind === "order-resolution-graveyard" ? "Top to bottom" : "First to last"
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
              label={`${index + 1} of ${order.length} · ${label}`}
              index={index}
              move={
                order.length > 1
                  ? {
                      reorder: (to) => relocate(index, to),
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
                relocate(from, index);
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
  const shortColor = effectiveDomain.minimumSpend.some((min) =>
    Number(min.amount) > Number(effectiveDomain.maximumSpend.find((max) => max.color === min.color)?.amount ?? 0),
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
      confirmLabel="Pay"
      onSkip={
        effectiveDomain.allowDecline
          ? () => onChoose({ kind: "decline" })
          : undefined
      }
      onConfirm={() => onChoose(paymentReply(draft))}
    >
      {visibleEntries.length === 0 ? (
        <p className={p.promptHint}>
          No mana available in your pool.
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
      {shortColor && (
        <p className={p.promptHint}>You need more mana of the required color.</p>
      )}
      {manaSources &&
        manaSources.length > 0 &&
        onActivateMana &&
        (
          <div className={p.subGroup}>
            <span className={p.promptHint}>Tap mana sources</span>
            <div className={s.decisionRow}>
              {manaSources.map((src) => (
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
function KeepTapped({
  domain, pending, cardFace, onChoose,
}: { domain: Domain<"objects"> } & Shared) {
  const constraints = domain.untapConstraints!;
  const initial = constraints.defaultKeepTapped ?? [];
  const [kept, setKept] = useState(initial);
  const issue = untapSelectionIssue(constraints, kept);
  const ready = !issue && BigInt(kept.length) >= BigInt(domain.minimum) &&
    BigInt(kept.length) <= BigInt(domain.maximum);
  const instruction = issue === "cap" ? "Keep more permanents tapped to meet the untap limit"
    : issue === "type" ? "Untap only permanents of the chosen type"
      : issue === "required" ? "Some selected permanents must untap"
        : `${kept.length} staying tapped · ${domain.objects.length - kept.length} untapping`;
  return (
    <DecisionWorkspace title="Choose what stays tapped" wide pending={pending} enabled={ready}
      onConfirm={() => { if (ready) onChoose({ kind: "objects", objects: kept }); }}>
      <CardZone title={<span aria-live="polite">{instruction}</span>} ariaLabel="Permanents to keep tapped"
        controls={<ActionButton treatment="compact-form" disabled={pending}
          onClick={() => setKept(initial)}>Reset</ActionButton>}>
        {domain.objects.map((id) => {
          const selected = kept.includes(id);
          return <DecisionCardChoice key={id} face={cardFace!(id)} disabled={pending}
            selected={selected} onClick={() => setKept(selected ? kept.filter((h) => h !== id) : [...kept, id])} />;
        })}
      </CardZone>
    </DecisionWorkspace>
  );
}

function AttackCost({
  domain,
  blocking,
  pool,
  face,
  cardFace,
  manaSources,
  onActivateMana,
  pending,
  onChoose,
}: {
  domain: Domain<"attack-cost">;
  blocking: boolean;
  manaSources?: readonly DecisionManaSource[] | undefined;
  onActivateMana?: ((source: string, ability: string) => void) | undefined;
  pool: readonly { color: string; amount: number }[];
} & Shared): ReactElement {
  const symbols = Number(domain.whitePhyrexian);
  const [life, setLife] = useState("0");
  const split = Number(life);
  const label = (paid: number) => combatPaymentLabel(domain, paid);
  const [reversing, setReversing] = useState<number[] | null>(null);
  const [editing, setEditing] = useState(false);
  const issued = domain.activations ?? [];
  const canReverse = issued.some(({ id }) => toggleReversal(domain, [], id) !== null);
  const again = blocking ? "Choose blockers again" : "Choose attackers again";
  if (reversing) {
    return (
      <DecisionWorkspace title="Undo mana abilities" pending={pending} enabled={!!reversing.length}
        onBack={() => setReversing(null)} confirmLabel={again}
        onConfirm={() => onChoose({ kind: "redeclare-reversing-mana", activations: reversing })}>
        <CardZone title={`${reversing.length} to undo · Linked abilities change together`}>
          {issued.map(({ id, source }) => {
            const next = toggleReversal(domain, reversing, id);
            const sourceFace = source && cardFace ? cardFace(source) : { name: "Mana ability", src: undefined };
            return <DecisionCardChoice key={id} face={sourceFace} index={id}
              label={`${id + 1}. ${sourceFace.name}`} disabled={pending || !next}
              selected={reversing.includes(id)} onClick={() => { if (next) setReversing(next); }} />;
          })}
        </CardZone>
      </DecisionWorkspace>
    );
  }
  // Large taxes must not produce an unbounded list of combinations.
  const amounts = symbols > 3 ? [0, symbols] : Array.from({ length: symbols + 1 }, (_, i) => i);
  const payments = [...new Set(amounts)].filter((n) => Number.isSafeInteger(n) && n >= 0 && n <= symbols)
    .map((n) => ({ id: String(n), label: label(n), reply: attackCostPayment(domain, pool, n) }));
  const actions = [
    ...(issued.length ? [{ id: "again", label: `${again} and keep mana` }] : []),
    ...(canReverse ? [{ id: "reverse", label: "Choose mana abilities to undo" }] : []),
    { id: "decline", label: canReverse ? `${again} and undo all reversible mana` : again },
  ];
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
      title={blocking ? "Pay to block" : "Pay to attack"}
      face={face}
      pending={pending}
      choices={[
        ...payments.map(({ id, label, reply }) => ({ id, label, disabled: !reply })),
        ...(symbols > 3 ? [{ id: "split", label: "Split between mana and life" }] : []),
        ...(onActivateMana && (symbols || BigInt(domain.generic)) ? (manaSources ?? []).map((source, i) =>
          ({ id: `source-${i}`, label: source.label })) : []),
        ...actions,
      ]}
      onChoose={(id) => {
        const payment = payments.find((p) => p.id === id);
        if (payment?.reply) onChoose(payment.reply);
        else if (id === "split") setEditing(true);
        else if (id === "reverse") setReversing([]);
        else if (id.startsWith("source-")) {
          const source = manaSources?.[Number(id.slice(7))];
          if (source) onActivateMana?.(source.source, source.ability);
        }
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
  ]);

/**
 * The questions answered by building something up before sending it.
 * Null for any other question handled directly in DecisionPanel.
 */
export function DecisionAnswer({
  decision,
  objects,
  subjectFace,
  faceByName,
  prints,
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
  objects: ReadonlyMap<string, PlayerObject>;
  subjectFace?: string | undefined;
  faceByName?: ReadonlyMap<string, string> | undefined;
  prints?: MatchPrints | undefined;
  faceOf: (handle: string) => ViewerFace | null;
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
  const inspected = useDecisionPrints(domain, prints, faceByName);
  const cardFace = (handle: string, label?: string) => {
    const known = faceOf(handle);
    const name = label || known?.name || nameOf(handle) || "Card";
    return {
      name,
      src: known?.src ?? faceByName?.get(name) ?? inspected.get(name),
      rulesText: known?.rulesText,
    };
  };
  const promptTrigger =
    domain.kind === "prompt-choice" && decision.subjectLabel
      ? triggerFace?.(decision.subjectLabel, undefined, undefined, true)
      : undefined;
  const casting = decision.castingSource ? objects.get(decision.castingSource) : undefined;
  const spell = casting && immediateSpell(decision, [casting]);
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
    case "objects":
      return domain.untapConstraints ? <KeepTapped domain={domain} {...shared} /> : null;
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
      return <AttackCost domain={domain} pool={pool} blocking={decision.kind === "declare-blockers"}
        manaSources={manaSources} onActivateMana={onActivateMana} {...shared} />;
    case "prompt-choice":
      return (
        <PromptChoicePanel
          domain={domain}
          objects={objects}
          face={spell ? faceOf(spell.handle) : face}
          viewerFace={faceOf}
          cardFace={cardFace}
          nameOf={nameOf}
          labelOf={labelOf}
          seatNameOf={seatNameOf}
          pending={pending}
          onChoose={onChoose}
        />
      );
    default:
      return null;
  }
}
