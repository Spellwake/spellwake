import { useState } from "react";
import type { PlayerDecision } from "@spellwake/application-contracts";
import type { ReadyMatch } from "../../match/match-sources";
import { formatFaceUpCost } from "../../match/action-wiring";
import {
  attackCostPayment, combatManaQuote, availablePayment, initialPaymentDraft, paymentReady, paymentReply, paymentStep, paymentTotal,
  type PaymentDraft, type ManaColor,
} from "../../match/decision-drafts";
import { decisionManaCost, manaOrder, toggleReversal, combatPaymentLabel } from "../../match/decision-mana";
import { QuantityControl } from "@spellwake/ui";
import { CastAmount, CastPrice } from "./CastSteps";
import { manaName, type Domain } from "./DecisionCard";
import * as hud from "./match-hud.css";

type PaymentState = { key: string; draft: PaymentDraft; previous?: PaymentState };

/** Share the quote, draft, undo and response rules with the no-turn view.
 * Mana production changes the pool and invalidates the previous allocation. */
export function usePaymentAllocation(
  domain: Domain<"payment"> | null,
  pool: readonly { color: string; amount: number }[],
  decision?: string,
) {
  const [history, setHistory] = useState<PaymentState | null>(null);
  if (!domain) return null;
  const { limited, generic, shortColor, rows } = availablePayment(domain, pool);
  const key = JSON.stringify([decision, limited]);
  const current: PaymentState = history?.key === key ? history : { key, draft: initialPaymentDraft(limited) };
  const { draft, previous } = current;
  const sum = paymentTotal(draft);
  const ready = paymentReady(limited, draft) && !(domain.upTo && domain.allowDecline && !sum);
  const minOf = (color: ManaColor) =>
    domain.manaSpend ? 0 : Number(domain.minimumSpend.find(e => e.color === color)?.amount ?? 0);
  const step = (color: ManaColor, delta: -1 | 1) => {
    const next = paymentStep(limited, draft, color, delta);
    if (next !== draft) setHistory({ key, draft: next, previous: current });
  };
  return {
    draft, sum, required: Number(domain.total), ready, minOf, shortColor, step, generic,
    undo: previous ? () => setHistory(previous) : null,
    rows: rows.sort((a, b) => manaOrder(a.color, b.color)),
    effectiveDomain: limited,
  };
}

/** This rail leaves the battlefield active for ordinary and priced mana abilities. */
export function usePaymentRail(
  decision: PlayerDecision | undefined, source: ReadyMatch,
  pool: readonly { color: string; amount: number }[],
  combat: {
    revision: string;
    life: string | undefined;
    nameOf: (handle: string) => string;
    pay: (reply: NonNullable<ReturnType<typeof attackCostPayment>>) => void;
  },
) {
  const tax = decision?.domain.kind === "attack-cost" ? decision.domain : null;
  const key = JSON.stringify([decision?.decision, combat.revision]);
  const [edit, setEdit] = useState<{ key: string; paid: number; reverse: number[] | null } | null>(null);
  const current = edit?.key === key ? edit : { key, paid: 0, reverse: null };
  const { paid, reverse } = current;
  const domain = tax ? combatManaQuote(tax, pool, paid)
    : decision?.domain.kind === "payment" ? decision.domain : null;
  const allocation = usePaymentAllocation(domain, pool, tax ? key : decision?.decision);
  if (!domain || !allocation || !decision) return null;
  const { draft, sum, required, step, ready, undo, minOf, generic, rows } = allocation;
  const recovery = decision.kind === "cast-recovery";
  const busy = source.commandPending;
  const cancel = recovery && !domain.upTo;
  const decline = () => {
    if (!busy && domain.allowDecline) void source.sendAction({
      kind: "choose", decision: decision.decision, response: { kind: "decline" },
    });
  };
  const cost = formatFaceUpCost({ generic: String(generic), required: domain.minimumSpend });
  const rowsUi = rows.map(({ color, amount }) => {
    const value = draft[color] ?? 0;
    return <CastAmount key={color} label={manaName(color)} value={value} cost={decisionManaCost(color)}
      less={!busy && value > minOf(color)} more={!busy && sum < required && value < Number(amount)}
      onStep={delta => step(color, delta)} />;
  });
  if (tax) {
    const issued = tax.activations ?? [];
    const blocking = decision.kind === "declare-blockers";
    const back = () => setEdit({ ...current, reverse: null });
    if (reverse) {
      return {
        controls: <div className={hud.lotControls} data-reverse-mana="">
          {issued.map(({ id, source: handle }) => {
            const next = toggleReversal(tax, reverse, id);
            return <button key={id} type="button" className={hud.castControl}
              aria-pressed={reverse.includes(id)} disabled={busy || !next}
              onClick={() => { if (next) setEdit({ ...current, reverse: next }); }}>
              <span>{handle ? combat.nameOf(handle) : "Mana ability"}</span>
              <span>{reverse.includes(id) ? "Undo" : "Keep"}</span>
            </button>;
          })}
        </div>,
        primary: { label: blocking ? "Redo blocks" : "Redo attacks", pending: busy, disabled: busy,
          onActivate: () => {
            if (!busy) void source.sendAction({ kind: "choose", decision: decision.decision,
              response: reverse.length ? { kind: "redeclare-reversing-mana", activations: reverse }
                : { kind: "redeclare-keeping-mana" } });
          } },
        secondary: { label: "Back", disabled: busy, onActivate: back },
        status: null, skip: null, undo: back,
      };
    }
    const reply = attackCostPayment(tax, pool, paid, draft);
    const symbols = Number(tax.whitePhyrexian);
    const life = BigInt(tax.life ?? "0") + BigInt(paid) * 2n;
    const budget = tax.lifeBudget ?? combat.life;
    const affordable = !life || (budget !== undefined && life <= BigInt(budget));
    const less = () => setEdit({ ...current, paid: paid - 1 });
    const rewind = undo ?? (paid ? less : decline);
    const objectCosts = tax.extraCosts?.filter(c => c.candidates) ?? [];
    const amount = combatPaymentLabel({ ...tax, extraCosts: [] }, paid);
    return {
      controls: <div className={hud.lotControls} data-payment-rail="combat" data-assigned={sum} data-required={required}>
        <div className={hud.castControl}>
          <span role="status">
            {blocking ? "Block cost" : "Attack cost"}
            {required > 0 && sum < required ? ` · ${sum}/${required}` : ""}
          </span>
          <CastPrice cost={amount.replace(/^Pay /, "")} />
        </div>
        {symbols > 0 && (
          <div className={hud.castControl}>
            <span className={hud.phyrexianLabel}>
              <CastPrice cost="{W/P}" />
              <span>Pay life</span>
            </span>
            <QuantityControl
              label="Pay Phyrexian mana with life (2 life per symbol)"
              size="xs"
              value={paid * 2}
              canDecrease={!busy && paid > 0}
              canIncrease={!busy && paid < symbols}
              onDecrease={() => setEdit({ ...current, paid: paid - 1 })}
              onIncrease={() => setEdit({ ...current, paid: paid + 1 })}
            />
          </div>
        )}
        {rowsUi}
        {objectCosts.map(({ kind, count }, i) => <div key={i} className={hud.castControl}>
          <span>{kind === "tap" ? "Tap" : kind === "sacrifice" ? "Sacrifice" : "Return"}</span>
          <span>{count} {count === 1 ? "permanent" : "permanents"}</span>
        </div>)}
        {!!issued.length && <button type="button" className={hud.castControl}
          disabled={busy} onClick={() => setEdit({ ...current, reverse: [] })}>
          <span>Manage tapped mana</span>
        </button>}
      </div>,
      primary: { label: objectCosts.length ? "Continue" : "Pay", pending: busy,
        disabled: busy || !ready || !affordable || !reply,
        onActivate: () => { if (!busy && ready && affordable && reply) combat.pay(reply); } },
      secondary: { label: undo || paid ? "Undo" : "Cancel", disabled: busy, onActivate: rewind },
      skip: null, status: null, undo: rewind,
    };
  }
  return {
    controls: <div className={hud.lotControls} data-payment-rail="" data-assigned={sum} data-required={required}>
      <div className={hud.castControl}>
        <span role="status">{domain.upTo ? "Spend" : "Mana"} {sum} / {required}</span>
        <CastPrice cost={cost} />
      </div>
      {rowsUi}
    </div>,
    primary: {
      label: recovery && domain.upTo ? "Contribute" : "Pay",
      pending: busy, disabled: busy || !ready,
      onActivate: () => {
        if (ready && !busy) void source.sendAction({
          kind: "choose", decision: decision.decision, response: paymentReply(draft),
        });
      },
    },
    secondary: undo ? { label: "Undo", disabled: busy, onActivate: undo }
      : cancel && domain.allowDecline ? { label: "Cancel cast", disabled: busy, onActivate: decline } : null,
    skip: !undo && !cancel && domain.allowDecline
      ? { label: "Skip payment", disabled: busy, onActivate: decline } : null,
    status: decision.subjectLabel ?? (sum < required ? "Tap mana sources to pay" : null),
    undo,
  };
}
