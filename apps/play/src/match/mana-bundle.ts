import {
  restrictedManaKey,
  sameManaPayment,
  type PlayerPayment,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";

type Offer = NonNullable<PlayerSnapshot["actionOffers"]>[number];
type ManaInputRow = NonNullable<Offer["manaInputs"]>[number];
type PlayerRestrictedManaSpend = ManaInputRow["restricted"][number];

function disallowsGeneric(lot: PlayerRestrictedManaSpend): boolean {
  return Boolean(
    lot.predicate?.disallowGeneric ||
      lot.additionalRestriction?.predicate?.disallowGeneric,
  );
}

function lotCapacity(
  lots: readonly PlayerRestrictedManaSpend[],
  coloredLeft: bigint,
): bigint {
  let genericCapable = 0n;
  let coloredOnly = 0n;
  for (const lot of lots) {
    const amount = BigInt(lot.amount);
    if (disallowsGeneric(lot)) coloredOnly += amount;
    else genericCapable += amount;
  }
  return genericCapable + (coloredOnly < coloredLeft ? coloredOnly : coloredLeft);
}

/** The offer fixes its input. Only positive output rows appear on the wire.
 * Each colour uses the remaining total. The last colour gets any required
 * remainder, so the player never has to balance a second set of controls. */
export function manaBundleStep(offer: Offer | undefined, prior: readonly string[], draft?: string) {
  const action = offer?.action;
  const domain = offer?.manaBundle;
  if (
    offer?.quoteManaOutput ||
    !domain ||
    !action ||
    (action.kind !== "activate-hybrid-mana" &&
      action.kind !== "activate-mana-with-bundle" &&
      action.kind !== "activate-mana-with-cost-objects")
  )
    return null;
  const { colors, minimum, maximum } = domain;
  const color = colors[prior.length];
  const quantity = /^(0|[1-9][0-9]*)$/;
  if (!color || prior.some(v => !quantity.test(v))) return null;
  const used = prior.reduce((sum, v) => sum + BigInt(v), 0n);
  const max = BigInt(maximum) - used;
  const last = prior.length + 1 === colors.length;
  const min = last && used < BigInt(minimum) ? BigInt(minimum) - used : 0n;
  if (max < min) return null;
  const edit = draft ?? String(min);
  const amount = quantity.test(edit) ? BigInt(edit) : null;
  const valid = amount !== null && amount >= min && amount <= max;
  const complete = last || (minimum === maximum && prior.length + 2 === colors.length) || amount === max;
  const values = [...prior, edit];
  if (!last && valid && complete) values.push(String(max - amount));
  const spend = colors.flatMap((color, i) => {
    const amount = values[i];
    return amount && amount !== "0" ? [{ color, amount }] : [];
  });
  const baseBundle = action.kind === "activate-mana-with-cost-objects"
    ? (action.bundle ?? { spend: [] })
    : action.bundle;
  const command = complete && valid ? { ...action, bundle: { ...baseBundle, spend } } : null;
  return { color, edit, amount, min, max, valid, complete, command };
}

type InputStep = {
  color: ManaInputRow["color"];
  label?: string | undefined;
  restrictedIndex?: number | undefined;
  min: bigint;
  max: bigint;
  edit: string;
  amount: bigint | null;
  valid: boolean;
  complete: boolean;
  command: (Extract<
    Offer["action"],
    { kind: "activate-hybrid-mana" | "activate-mana-with-payment" | "activate-mana-with-cost-objects" }
  > & { payment: PlayerPayment }) | null;
};

/** Walk only the intervals issued by the service, including explicit same-colour
 * restricted vs unrestricted lot choices and `disallowGeneric` caps. An amount
 * that would strand a later minimum or exceed remaining capacity is never selectable. */
export function manaInputStep(
  offer: Offer | undefined,
  prior: readonly string[],
  draft?: string,
): InputStep | null {
  const action = offer?.action;
  const rows = offer?.manaInputs;
  if (
    !rows ||
    !action ||
    (action.kind !== "activate-hybrid-mana" &&
      action.kind !== "activate-mana-with-payment" &&
      action.kind !== "activate-mana-with-cost-objects") ||
    !action.payment
  )
    return null;
  let left = action.payment.spend.reduce((total, row) => total + BigInt(row.amount), 0n);
  const spend: typeof action.payment.spend = [];
  const paidByColor: Array<{ row: ManaInputRow; paid: bigint }> = [];
  let step:
    | {
        color: ManaInputRow["color"];
        label?: string | undefined;
        restrictedIndex?: number | undefined;
        min: bigint;
        max: bigint;
        edit: string;
        amount: bigint | null;
        valid: boolean;
      }
    | undefined;
  let at = 0;

  // Phase 1: colour totals across the issued bands.
  for (const [index, row] of rows.entries()) {
    const tail = rows.slice(index + 1);
    const lo = left - tail.reduce((sum, r) => sum + BigInt(r.maximum), 0n);
    const hi = left - tail.reduce((sum, r) => sum + BigInt(r.minimum), 0n);
    const min = lo > BigInt(row.minimum) ? lo : BigInt(row.minimum);
    const max = hi < BigInt(row.maximum) ? hi : BigInt(row.maximum);
    if (min > max) return null;
    let paid = min;
    if (min < max) {
      if (step) return { ...step, complete: false, command: null };
      const requested = prior[at++];
      const edit = requested ?? draft ?? String(min);
      const amount = /^(0|[1-9][0-9]*)$/.test(edit) ? BigInt(edit) : null;
      const valid = amount !== null && amount >= min && amount <= max;
      if (requested === undefined) step = { color: row.color, min, max, edit, amount, valid };
      if (!valid) return step ? { ...step, complete: false, command: null } : null;
      paid = amount;
    }
    left -= paid;
    if (paid > 0n) spend.push({ color: row.color, amount: String(paid) });
    paidByColor.push({ row, paid });
  }
  if (left !== 0n) return null;

  // Phase 2: explicit restricted-lot selection for each paid colour that has
  // compatible restricted lots (so players can spend restricted lots to preserve
  // unrestricted mana or choose among distinct restricted lots).
  const restrictedMana: NonNullable<typeof action.payment.restrictedMana> = [];
  for (const { row, paid } of paidByColor) {
    if (paid === 0n || row.restricted.length === 0) continue;
    let remaining = paid;
    let coloredLeft = BigInt(row.minimum);
    const free = BigInt(row.unrestricted);
    for (let i = 0; i < row.restricted.length; i++) {
      const lot = row.restricted[i]!;
      const noGeneric = disallowsGeneric(lot);
      const lotAmount = BigInt(lot.amount);
      const cap = noGeneric
        ? (lotAmount < coloredLeft ? lotAmount : coloredLeft)
        : lotAmount;
      const max = cap < remaining ? cap : remaining;
      const laterCap = lotCapacity(row.restricted.slice(i + 1), coloredLeft);
      const otherCapacity = free + laterCap;
      const min = remaining > otherCapacity ? remaining - otherCapacity : 0n;
      if (min > max) return null;
      let chosen = min;
      if (min < max) {
        if (step) return { ...step, complete: false, command: null };
        const requested = prior[at++];
        const edit = requested ?? draft ?? String(min);
        const amount = /^(0|[1-9][0-9]*)$/.test(edit) ? BigInt(edit) : null;
        const valid = amount !== null && amount >= min && amount <= max;
        if (requested === undefined) {
          step = {
            color: row.color,
            label: `Pay ${row.color} (${lot.restriction.replaceAll("-", " ")})`,
            restrictedIndex: i,
            min,
            max,
            edit,
            amount,
            valid,
          };
        }
        if (!valid) return step ? { ...step, complete: false, command: null } : null;
        chosen = amount;
      }
      if (chosen > 0n) {
        restrictedMana.push({ ...lot, amount: String(chosen) });
        remaining -= chosen;
        if (noGeneric) coloredLeft -= chosen;
      }
    }
    if (remaining > free) return null;
  }

  if (!step) return null;
  const payment = { ...action.payment, spend, restrictedMana };
  return { ...step, complete: true, command: { ...action, payment } };
}

/** Reapply a draft against its current quote. An invalid input must never
 * fall back to the server's example payment. */
export function paidManaOffer(offer: Offer | undefined, values?: readonly string[]) {
  if (!values) return offer;
  const step = manaInputStep(offer, values.slice(0, -1), values.at(-1));
  return offer && step?.command ? { ...offer, action: step.command } : undefined;
}

/** Only match variable payments produced by the same quoted intervals and lots. */
export function matchesManaPayment(
  offer: Offer,
  payment: Extract<Offer["action"], { kind: "activate-mana-with-cost-objects" }>["payment"],
) {
  if (offer.action.kind !== "activate-mana-with-cost-objects") return false;
  if (offer.action.payment === payment) return true;
  if (!payment || !offer.manaInputs) return false;
  const prior: string[] = [];
  const restrictedByKey = new Map(
    (payment.restrictedMana ?? []).map(lot => [restrictedManaKey(lot), lot.amount]),
  );
  for (let guard = 0; guard < 128; guard++) {
    const step = manaInputStep(offer, prior);
    if (!step) return false;
    let edit: string;
    if (step.restrictedIndex !== undefined) {
      const band = offer.manaInputs.find(row => row.color === step.color);
      const lot = band?.restricted[step.restrictedIndex];
      edit = lot ? (restrictedByKey.get(restrictedManaKey(lot)) ?? "0") : "0";
    } else {
      edit = payment.spend.find(s => s.color === step.color)?.amount ?? "0";
    }
    const next = manaInputStep(offer, prior, edit);
    if (!next?.valid) return false;
    if (next.command) return sameManaPayment(next.command.payment, payment);
    prior.push(edit);
  }
  return false;
}
