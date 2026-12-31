import { usePaymentAllocation } from "./use-payment-rail";
import { DecisionAllocation } from "./DecisionAllocation";
import { useState, type ReactElement } from "react";
import { manaOrder } from "../../match/decision-mana";
import type { DecisionManaSource } from "../../match/action-wiring";
import { decisionOrder, orderTitle, timestampNames, type ViewerFace } from "../../match/decision-display";
import type { WorkspaceDomain } from "../../match/decision-routing";
import { useDecisionPrints } from "../../match/use-decision-prints";
import { immediateSpell } from "../../match/cast-draft";
import type { MatchPrints } from "../../match/match-prints";
import { ArrowRight } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { CompositedTriggerCardSpec } from "./trigger-card-spec";
import {
  playerCounterKindKey,
  playerTargetKey,
  type PlayerChoice,
  type PlayerCounterKind,
  type PlayerDecision,
  type PlayerObject,
} from "@spellwake/application-contracts";
import {
  counterLeft,
  counterReply,
  counterStep,
  distributionLeft,
  distributionReady,
  distributionReply,
  distributionStep,
  moved,
  paymentReply,
  preventionLeft,
  preventionReply,
  preventionStep,
} from "../../match/decision-drafts";
import { DecisionWorkspace, RulesText, type ChoiceFace } from "./DecisionStage";
import { useDecisionHistory } from "./use-decision-history";
import {
  AllocationTotal,
  CardZone,
  DecisionCardChoice,
  Stepper,
  manaName,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import { TargetList } from "./TargetList";
import { TriggerModes } from "./TriggerModes";
import { LibrarySearch, LibraryTop, type SearchCast } from "./LibraryAnswers";
import { PromptChoicePanel } from "./PromptChoicePanel";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";
import * as fields from "./decision-fields.css";

/** Counter kinds as printed on cards. */
const COUNTER_NAMES: Record<string, string> = {
  "plus-one": "+1/+1",
  "minus-one": "−1/−1",
};
const signedDelta = (n: number): string => (n >= 0 ? `+${n}` : `−${Math.abs(n)}`);
const counterName = (kind: PlayerCounterKind): string => {
  if (typeof kind === "string") {
    return COUNTER_NAMES[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1);
  }
  if ("pt-delta" in kind) {
    return `${signedDelta(kind["pt-delta"].power)}/${signedDelta(kind["pt-delta"].toughness)}`;
  }
  return kind.custom;
};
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
    decisionOrder(kind, domain.objects, domain.oldestFirst),
  );
  const [from, setFrom] = useState<number | null>(null);
  const labels = new Map(
    domain.labels.map((entry) => [entry.handle, entry]),
  );
  const title = orderTitle(kind, subject);
  const timestamps = isTriggers || kind === "timestamp-order"
    ? timestampNames(domain.objects, h => labels.get(h)?.label ?? nameOf(h) ?? "Object")
    : undefined;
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
          ordered: decisionOrder(kind, order, domain.oldestFirst),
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
            kind === "order-graveyard" || kind === "order-resolution-graveyard" ? "Top to bottom" : timestamps ? "Earliest to latest" : "First to last"
          )
        }
      >
        {order.map((handle, index) => {
          const entry = labels.get(handle);
          const triggerName = entry?.label ?? nameOf(handle) ?? "Triggered Ability";
          const displayName = timestamps?.get(handle) ?? triggerName;
          const label = isTriggers && entry?.oracleText
            ? [displayName, entry.oracleText].join(" · ")
            : timestamps?.get(handle) ?? entry?.oracleText ?? triggerName;
          const face = cardFace?.(handle, triggerName);
          const trigger = isTriggers
            ? triggerFace?.(triggerName, entry?.oracleText, entry?.sourceObject ?? handle)
            : undefined;
          return (
            <DecisionCardChoice
              key={handle}
              cardKey={handle}
              orderPosition={index}
              face={
                trigger
                  ? { name: displayName, trigger: { ...trigger, name: displayName } }
                  : entry?.oracleText
                    ? { name: label }
                    : face?.src ? face : { name: label }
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
  domain, nameOf, face, pending, onChoose,
}: { domain: Domain<"counter-removal"> } & Names & Shared) {
  return (
    <DecisionAllocation
      label="Remove counters"
      title={`Remove up to ${plural(domain.maximum, "counter")} from ${nameOf(domain.permanent)}`}
      face={face}
      pending={pending}
      total={domain.maximum}
      remaining={draft => counterLeft(domain, draft)}
      ready={() => true}
      confirm={draft => onChoose(counterReply(draft))}
      rows={domain.available.map(entry => ({
        id: playerCounterKindKey(entry.kind),
        label: `${counterName(entry.kind)} counters`,
        maximum: entry.count,
        step: (draft, delta) => counterStep(domain, draft, entry.kind, delta),
      }))}
    />
  );
}

function Prevention({
  domain, face, pending, onChoose,
}: { domain: Domain<"prevention"> } & Shared) {
  return (
    <DecisionAllocation
      label="Prevent damage"
      title={`Prevent ${domain.required} damage`}
      face={face}
      pending={pending}
      total={Number(domain.required)}
      remaining={draft => preventionLeft(domain, draft)}
      ready={draft => preventionLeft(domain, draft) === 0}
      confirm={draft => onChoose(preventionReply(draft))}
      rows={domain.attempts.map(attempt => ({
        id: attempt.attempt,
        label: attempt.label,
        maximum: Number(attempt.maximum),
        step: (draft, delta) => preventionStep(domain, draft, attempt.attempt, delta),
      }))}
    />
  );
}

function Distribution({
  domain, labelOf, face, pending, onChoose,
}: { domain: Domain<"distribution"> } & Names & Shared) {
  const total = Number(domain.required);
  const minPer = Number(domain.minimumPerTarget);
  return (
    <DecisionAllocation
      label="Distribute"
      title={`Distribute ${domain.required}${minPer > 1 ? ` (min ${minPer} per target)` : ""}`}
      face={face}
      pending={pending}
      total={total}
      remaining={draft => distributionLeft(domain, draft)}
      ready={draft => distributionReady(domain, draft)}
      confirm={draft => onChoose(distributionReply(domain, draft))}
      rows={domain.targets.map(target => ({
        id: playerTargetKey(target),
        label: labelOf(target),
        maximum: total,
        step: (draft, delta) => distributionStep(domain, draft, target, delta),
      }))}
    />
  );
}

function Payment({
  domain,
  castRecovery,
  pool,
  manaSources,
  onActivateMana,
  face,
  pending,
  onChoose,
}: {
  domain: Domain<"payment">;
  castRecovery: boolean;
  pool: readonly { color: string; amount: number }[];
  manaSources?: readonly DecisionManaSource[] | undefined;
  onActivateMana?: ((source: DecisionManaSource) => void) | undefined;
} & Shared): ReactElement {
  const { draft, sum, required, step, ready, undo, minOf, shortColor, effectiveDomain } =
    usePaymentAllocation(domain, pool)!;
  const visibleEntries = [...effectiveDomain.maximumSpend]
    .filter((entry) =>
      effectiveDomain.manaSpend
        ? Number(entry.amount) > 0
        : minOf(entry.color) > 0 || (Number(entry.amount) > 0 &&
            required > effectiveDomain.minimumSpend.reduce((total, item) => total + Number(item.amount), 0)))
    .sort((a, b) => manaOrder(a.color, b.color));
  const title = effectiveDomain.upTo
    ? `Pay up to ${effectiveDomain.total} mana`
    : `Pay ${effectiveDomain.total} mana`;

  return (
    <DecisionWorkspace
      label="Payment"
      onUndo={undo}
      title={title}
      face={face}
      pending={pending}
      enabled={ready}
      confirmLabel={castRecovery && domain.upTo ? "Contribute" : "Pay"}
      cancelCast={castRecovery && !domain.upTo}
      onSkip={
        effectiveDomain.allowDecline
          ? () => onChoose({ kind: "decline" })
          : undefined
      }
      onConfirm={() => onChoose(paymentReply(draft))}
    >
      {visibleEntries.length === 0 && required > 0 ? (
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
              onStep={delta => step(entry.color, delta)}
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
            <span className={p.promptHint}>Mana sources</span>
            <div className={s.decisionRow}>
              {manaSources.map((src) => (
                <ActionButton
                  key={src.offer?.id ?? `${src.source}:${src.ability}`}
                  treatment="compact-form"
                  disabled={pending}
                  onClick={() => onActivateMana(src)}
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
  const [kept, setKept, undo] = useDecisionHistory(() => initial);
  const ready = BigInt(kept.length) >= BigInt(domain.minimum) &&
    BigInt(kept.length) <= BigInt(domain.maximum);
  const instruction = `${kept.length} staying tapped · ${domain.objects.length - kept.length} untapping`;
  return (
    <DecisionWorkspace title="Choose what stays tapped" onUndo={undo} wide pending={pending} enabled={ready}
      onConfirm={() => { if (ready) onChoose({ kind: "objects", objects: kept }); }}>
      <CardZone title={<span aria-live="polite">{instruction}</span>} ariaLabel="Permanents to keep tapped"
        controls={<ActionButton treatment="compact-form" disabled={pending}
          onClick={() => setKept(() => initial)}>Reset</ActionButton>}>
        {domain.objects.map((id, idx) => {
          const selected = kept.includes(id);
          return <DecisionCardChoice key={id} cardKey={id} orderPosition={idx} face={cardFace!(id)} disabled={pending}
            selected={selected} onClick={() => setKept(curr => selected ? curr.filter((h) => h !== id) : [...curr, id])} />;
        })}
      </CardZone>
    </DecisionWorkspace>
  );
}

/** Build a complete reply for the offered workspace domain. */
export function DecisionAnswer({
  decision,
  domain,
  objects,
  subjectFace,
  subjectCardFace,
  faceByName,
  prints,
  faceOf,
  triggerFace,
  pool,
  manaSources,
  onCastDuringSearch,
  onActivateMana,
  nameOf,
  labelOf,
  seatNameOf,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  domain: WorkspaceDomain;
  objects: ReadonlyMap<string, PlayerObject>;
  subjectFace?: string | undefined;
  subjectCardFace?: ChoiceFace | null | undefined;
  faceByName?: ReadonlyMap<string, string> | undefined;
  prints?: MatchPrints | undefined;
  faceOf: (handle: string) => ViewerFace | null;
  triggerFace?: (
    name: string,
    effect?: string,
    handle?: string,
  ) => CompositedTriggerCardSpec | undefined;
  onCastDuringSearch?: ((offer: SearchCast) => void) | undefined;
  /** The answering player's unspent mana. */
  pool: readonly { color: string; amount: number }[];
  /** Usable battlefield mana abilities when paying a decision cost. */
  manaSources?: readonly DecisionManaSource[] | undefined;
  onActivateMana?: ((source: DecisionManaSource) => void) | undefined;
  pending: boolean;
  onChoose: (response: PlayerChoice) => void;
} & Names): ReactElement {
  const inspected = useDecisionPrints(domain, prints, faceByName);
  const cardFace = (handle: string, label?: string) => {
    const known = faceOf(handle);
    const name = label || known?.name || nameOf(handle) || "Card";
    return {
      name,
      src: known?.src ?? faceByName?.get(name) ?? inspected.get(name),
      backFaceUrl: known?.backFaceUrl,
      visualId: known?.visualId,
      sourceHandle: known?.sourceHandle ?? handle,
      print: known?.print,
      rulesText: known?.rulesText,
    };
  };
  // Only trigger ordering supplies triggered abilities. An entry prompt
  // can show its source card, including a permanent with no triggers.
  const casting = decision.castingSource ? objects.get(decision.castingSource) : undefined;
  const spell = casting && immediateSpell(decision, [casting]);
  const face =
    subjectCardFace ??
    (decision.subjectLabel
      ? {
          name: decision.subjectLabel,
          src: subjectFace,
        }
      : null);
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
      return <KeepTapped domain={domain} {...shared} />;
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
          castRecovery={decision.kind === "cast-recovery"}
          domain={domain}
          pool={pool}
          manaSources={manaSources}
          onActivateMana={onActivateMana}
          {...shared}
        />
      );
    case "library-search":
      return <LibrarySearch domain={domain} onCast={onCastDuringSearch} {...names} {...shared} />;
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
  }
}
