import type {
  PlayerCommand,
  PlayerDecision,
  PlayerSnapshot,
  PlayerTarget,
} from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";
import { manaSymbols } from "./seat-counters";
import { sameView } from "./snapshot-progress";

type Offer = NonNullable<PlayerSnapshot["castOffers"]>[number];
type Tap = NonNullable<Offer["taps"]>[number];

export type PaidAction = Extract<
  MatchActionCommand,
  {
    kind:
      | "cast-untargeted"
      | "cast-targeted"
      | "cast-with-resources"
      | "activate-untargeted-ability"
      | "activate-ability"
      | "activate-permanent-targets"
      | "activate-with-cost-objects"
      | "activate-untargeted-x"
      | "activate-loyalty-x"
      | "cycle"
      | "transmute"
      | "ninjutsu";
  }
>;

/** Each new view can issue entirely new opaque handles. Only follow a
 * unique, still-visible card in the same zone. Never infer hidden cards
 * or choose between identical copies from their order. */
export function currentObject(
  before: PlayerSnapshot,
  now: PlayerSnapshot,
  handle: string,
  requireUnique = false,
) {
  const source = before.visibleObjects.find((obj) => obj.handle === handle);
  if (
    !source ||
    !sameView(before, now) ||
    now.basis.epoch !== before.basis.epoch
  )
    return;
  const direct = now.visibleObjects.find((obj) => obj.handle === handle);
  if (direct && !requireUnique && direct.zone === source.zone) return direct;
  if (source.identity.kind !== "known") return;
  const zone = before.zones.find((z) => z.handle === source.zone);
  if (!zone || zone.visibility !== "visible" || zone.zoneType === "library")
    return;
  const identity = JSON.stringify(source.identity);
  const matching = (view: PlayerSnapshot) =>
    view.visibleObjects.filter(
      (obj) =>
        obj.ownerSeatId === source.ownerSeatId &&
        obj.controllerSeatId === source.controllerSeatId &&
        JSON.stringify(obj.identity) === identity &&
        view.zones.some(
          (z) =>
            z.handle === obj.zone &&
            z.visibility === "visible" &&
            z.zoneType === zone.zoneType &&
            z.ownerSeatId === zone.ownerSeatId,
        ),
    );
  const choices = matching(now);
  return choices.length === 1 && matching(before).length === 1
    ? choices[0]
    : undefined;
}

/** A color decision temporarily replaces cast offers. Follow only identifiable
 * sources while it is open. These handles are for display, never for spending. */
export function paymentPreviewSources(
  before: PlayerSnapshot,
  now: PlayerSnapshot,
  spell: string,
  original: readonly string[],
  action?: MatchActionCommand,
): readonly string[] {
  const offer = action?.kind === "cast-with-resources"
    ? paymentOffer(now, { ...action, source: spell })
    : now.castOffers?.find((candidate) => candidate.source === spell);
  if (offer) return offer.paySources ?? [];
  return original.flatMap((handle) => {
    const card = currentObject(before, now, handle);
    return card ? [card.handle] : [];
  });
}

type SeatMana = Pick<PlayerSnapshot["players"][number], "manaLots" | "manaPool" | "restrictedMana">;

/** Only prompt when the same colour can be spent with different effects.
 * Explicit preferences cover part or all of the unrestricted cost. */
export function manaLotChoices(seat: SeatMana | undefined, payment: Offer["payment"],
  selected: Record<string, string> = {}) {
  if (!seat?.manaLots?.length || !payment || payment.fromLots) return [];
  const lots = seat.manaLots;
  return lots.flatMap(lot => {
    const color = lot.color;
    const sum = (rows: readonly { color: string; amount: string }[] = []) =>
      rows.reduce((n, row) => row.color === color ? n + BigInt(row.amount) : n, 0n);
    const due = sum(payment.spend) - sum(payment.restrictedMana);
    const available = sum(seat.manaPool) - sum(seat.restrictedMana);
    if (due <= 0n || available <= due) return [];
    const sameColor = lots.filter(l => l.color === color);
    if (available === sum(sameColor) && sameColor.every(l => l.effect === lot.effect)) return [];
    const reserved = sameColor.reduce((n, l) => n + BigInt(selected[l.id] ?? 0), 0n);
    const amount = BigInt(selected[lot.id] ?? 0);
    return [{ ...lot, value: Number(amount), less: amount > 0n,
      more: reserved < due && amount < BigInt(lot.amount) && amount < Number.MAX_SAFE_INTEGER }];
  });
}

/** A complete deterministic batch addresses the exact cards in one issued view.
 * Identical copies are safe here since no later view needs to identify them. */
export function paymentBatch(
  view: PlayerSnapshot,
  action: PaidAction,
  offer: Offer,
  taps: readonly Tap[],
): PlayerCommand[] | null {
  if (
    !taps.length ||
    !offer.payment ||
    offer.source !== action.source ||
    taps.some((tap) => tap.chosenColor)
  )
    return null;
  return [
    ...taps.map(({ source, ability }) => ({
      requestId: crypto.randomUUID(),
      basis: view.basis,
      action: { kind: "activate-mana" as const, source, ability },
    })),
    {
      requestId: crypto.randomUUID(),
      basis: view.basis,
      action: { ...action, payment: offer.payment },
    },
  ];
}

/** Only sequential taps need to identify the spell again in a later view. */
export function canFollowPayment(
  view: PlayerSnapshot,
  action: PaidAction,
): boolean {
  const source = currentObject(view, view, action.source, true);
  if (
    !source ||
    action.kind === "activate-with-cost-objects" ||
    action.kind === "activate-permanent-targets" ||
    action.kind === "activate-untargeted-x" ||
    action.kind === "activate-loyalty-x" ||
    action.kind === "cycle" ||
    action.kind === "transmute" ||
    action.kind === "ninjutsu"
  )
    return false;
  if (action.kind === "cast-with-resources") {
    return !!refreshCastReferences(action, h => currentObject(view, view, h, true)?.handle,
      target => {
        if (target.kind === "seat") return target;
        const h = target.kind === "object" ? target.handle
          : view.stack.find(s => s.handle === target.handle)?.sourceObject;
        return h && currentObject(view, view, h, true) ? target : null;
      });
  }
  if ("ability" in action) {
    const selected = source.abilities.find(
      (ab) => ab.handle === action.ability,
    );
    if (
      !selected ||
      source.abilities.filter(
        (ab) => ab.kind === selected.kind && ab.label === selected.label && ab.oracleText === selected.oracleText,
      ).length !== 1
    )
      return false;
  }
  if (!("target" in action) || !action.target || action.target.kind === "seat") return true;
  const target = action.target;
  const handle =
    target.kind === "object"
      ? target.handle
      : view.stack.find((entry) => entry.handle === target.handle)
          ?.sourceObject;
  return !!handle && !!currentObject(view, view, handle, true);
}

/** Rebind every object after a color choice. Fail closed on any ambiguous identity. */
function refreshCastReferences(
  action: Extract<PaidAction, {kind: "cast-with-resources"}>,
  object: (handle: string) => string | undefined,
  target: (t: PlayerTarget) => PlayerTarget | null,
) {
  let valid = true;
  const rebind = (t: PlayerTarget) => {
    const next = target(t);
    if (!next) valid = false;
    return next ?? t;
  };
  const source = object(action.source);
  if (!source) return null;
  const next = {
    ...action, source,
    target: action.target && rebind(action.target),
    resources: action.resources.map(r => {
      const mapped = object(r.source);
      if (!mapped) valid = false;
      return { ...r, source: mapped ?? r.source,
        ...(r.kind === "splice" && r.target ? {target: rebind(r.target)} : {}) };
    }),
    ...(action.fixedTargets && { fixedTargets: action.fixedTargets.map(rebind) }),
    ...(action.permanentTargets && { permanentTargets: action.permanentTargets.map(rebind) }),
    ...(action.slotTargets && { slotTargets: action.slotTargets.map(row => row.map(rebind)) }),
    ...(action.modes && { modes: action.modes.map(m => ({
      ...m, target: m.target && rebind(m.target),
      ...(m.targets && { targets: m.targets.map(rebind) }),
    })) }),
  };
  return valid ? next : null;
}

export function continuePayment(
  before: PlayerSnapshot,
  now: PlayerSnapshot,
  action: PaidAction,
): PaidAction | null {
  if (
    now.decisions.length ||
    !now.turn?.prioritySeatIds.includes(now.viewerSeatId) ||
    now.basis.gameId !== before.basis.gameId ||
    before.basis.contextId !== now.basis.contextId
  )
    return null;
  const obj = currentObject(before, now, action.source);
  if (!obj) return null;
  const source = obj.handle;
  const refresh = (target: PlayerTarget): PlayerTarget | null => {
    if (target.kind === "seat") return target;
    if (target.kind === "object") {
      const card = currentObject(before, now, target.handle);
      return card ? { kind: "object", handle: card.handle } : null;
    }
    const old = before.stack.find((entry) => entry.handle === target.handle);
    if (!old || !old.sourceObject || before.stack.length !== now.stack.length)
      return null;
    const card = currentObject(before, now, old.sourceObject);
    const next = now.stack[before.stack.indexOf(old)];
    return next &&
      card &&
      next.sourceObject === card.handle &&
      next.label === old.label && next.oracleText === old.oracleText &&
      next.controllerSeatId === old.controllerSeatId
      ? { kind: "stack", handle: next.handle }
      : null;
  };
  let next: PaidAction;
  if (action.kind === "cast-with-resources") {
    const refreshed = refreshCastReferences(
      action, h => currentObject(before, now, h, true)?.handle, refresh,
    );
    if (!refreshed) return null;
    next = refreshed;
  } else if (action.kind === "cast-targeted") {
    const target = refresh(action.target);
    if (!target) return null;
    next = { ...action, source, target };
  } else if (
    action.kind === "activate-ability" ||
    action.kind === "activate-untargeted-ability"
  ) {
    const prior = before.visibleObjects.find((o) => o.handle === action.source);
    const index =
      prior?.abilities.findIndex((ab) => ab.handle === action.ability) ?? -1;
    const selected = obj.abilities[index];
    if (
      !selected?.activation ||
      selected.kind !== prior?.abilities[index]?.kind ||
      selected.label !== prior.abilities[index]?.label ||
      selected.oracleText !== prior.abilities[index]?.oracleText
    )
      return null;
    const ability = selected.handle;
    if (action.kind === "activate-ability") {
      const target = refresh(action.target);
      if (!target) return null;
      next = { ...action, source, ability, target };
    } else next = { ...action, source, ability };
  } else {
    // Complex resource commands may contain opaque references in many fields.
    if (
      (action.kind === "activate-with-cost-objects" ||
        action.kind === "activate-permanent-targets" ||
        action.kind === "activate-untargeted-x" ||
        action.kind === "activate-loyalty-x" ||
        action.kind === "cycle" ||
        action.kind === "transmute" ||
        action.kind === "ninjutsu") &&
      source !== action.source
    )
      return null;
    next = { ...action, source };
  }
  const updated = paymentOffer(now, next);
  if (!updated) return null;
  if (next.kind === "activate-ability" || next.kind === "cast-targeted") {
    const target = next.target;
    if (
      !updated.targets?.some(
        (candidate) => samePaymentValue(candidate, target),
      )
    )
      return null;
  }
  return next;
}

// Wire objects can arrive in a different property order after a snapshot refresh.
function samePaymentValue(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (!a || !b || typeof a !== "object" || typeof b !== "object") return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  return Object.keys(a).length === Object.keys(b).length &&
    Object.entries(a).every(([key, value]) =>
      Object.hasOwn(b, key) && samePaymentValue(value, (b as Record<string, unknown>)[key]));
}

export function paymentOffer(view: PlayerSnapshot, action: MatchActionCommand) {
  switch (action.kind) {
    case "cast-untargeted":
    case "cast-targeted":
      return view.castOffers?.find((row) => row.source === action.source);
    case "cast-with-resources": {
      const base = view.castOffers?.find((row) => row.source === action.source);
      if (!base) return undefined;
      const add = action.additional?.[0];
      const second = action.additional?.[1];
      if (action.chosenX !== undefined || add) {
        // These rows are whole, server-verified payments. Never pay a
        // combined command from the price of only its first component.
        if ((action.additional?.length ?? 0) > 2 ||
            (second && (second.times !== "1" || add?.times !== "1" || add.index >= second.index)) ||
            (add && action.chosenX !== undefined) ||
            action.face || action.adventure || action.useAlternative ||
            !samePaymentValue(action.resources, base.resources ?? [])) return undefined;
        const choice = add
          ? base.kickerOptions?.find(opt => opt.index === add.index && opt.secondIndex === second?.index &&
              String(opt.times) === add.times)
          : base.xChoices?.find(opt => String(opt.x) === action.chosenX);
        if (!choice || !samePaymentValue(choice.hybridChoices ?? [], action.hybridChoices ?? []))
          return undefined;
        return {
          ...base,
          cost: choice.cost,
          hybridChoices: choice.hybridChoices,
          taps: choice.taps ?? [],
          paySources: choice.paySources ?? [],
          payment: choice.payment,
          targets: choice.targets,
        };
      }
      if (base.costOptions?.length) {
        const chosen = action.resources;
        const matched = base.costOptions.find(opt => {
          if (Boolean(opt.payment?.useGrantedFlashback) !== Boolean(action.payment?.useGrantedFlashback) ||
            !samePaymentValue(opt.face, action.face) ||
            Boolean(opt.adventure) !== Boolean(action.adventure) ||
            Boolean(opt.useAlternative) !== Boolean(action.useAlternative) ||
            !samePaymentValue(opt.hybridChoices ?? [], action.hybridChoices ?? []))
            return false;
          const resources = opt.resources ?? [];
          if (resources.length !== chosen.length) return false;
          if (!opt.candidates?.length) return samePaymentValue(resources, chosen);
          return new Set(chosen.map(r => r.source)).size === chosen.length &&
            chosen.every((r, i) => opt.candidates?.includes(r.source) &&
              samePaymentValue(r, { ...resources[i], source: r.source }));
        });
        if (!matched) return undefined;
        return {
          ...base,
          cost: matched.cost,
          hybridChoices: matched.hybridChoices,
          taps: matched.taps ?? [],
          paySources: matched.paySources ?? [],
          payment: matched.payment,
          resources: chosen,
          targets: matched.targets,
          slots: matched.slots,
          useSlotTargets: matched.useSlotTargets,
        };
      }
      if (action.face || action.adventure || action.useAlternative ||
          !samePaymentValue(action.hybridChoices ?? [], base.hybridChoices ?? []) ||
          !samePaymentValue(action.resources, base.resources ?? []))
        return undefined;
      return base;
    }
    case "activate-untargeted-ability":
    case "activate-ability":
    case "activate-permanent-targets":
    case "activate-with-cost-objects":
    case "activate-untargeted-x":
    case "activate-loyalty-x":
    case "cycle":
    case "transmute":
    case "ninjutsu": {
      const base = view.visibleObjects
        .find((object) => object.handle === action.source)
        ?.abilities.find((ability) => ability.handle === action.ability)
        ?.activation;
      if (!base?.xChoices?.length) return base;
      if (!("chosenX" in action)) return undefined;
      const choice = base.xChoices.find(x => String(x.x) === action.chosenX);
      return choice && { ...base, ...choice, taps: choice.taps ?? [],
        paySources: choice.paySources ?? [], payment: choice.payment, targets: choice.targets };
    }
    default:
      return undefined;
  }
}

/** Validate every planned tap before spending anything. Older games only
 * publish sources. A unique ability is the only unambiguous fallback. */
export function paymentTaps(
  view: Pick<PlayerSnapshot, "visibleObjects">,
  offer: Offer,
): Tap[] | null {
  const taps: Tap[] = [];
  if (offer.taps?.length && offer.taps.length !== offer.paySources?.length)
    return null;
  for (const source of offer.paySources ?? []) {
    const permanent = view.visibleObjects.find((obj) => obj.handle === source);
    const abilities = permanent?.abilities.filter(
      (ab) => ab.kind === "mana" && !ab.exhausted,
    );
    const tap = offer.taps?.[taps.length];
    if (
      !abilities?.length ||
      (tap
        ? tap.source !== source ||
          !abilities.some((ab) => ab.handle === tap.ability &&
            (!tap.chosenColor || !ab.manaColor || tap.chosenColor === ab.manaColor))
        : abilities.length !== 1 || !!offer.taps?.length)
    )
      return null;
    taps.push(tap ?? { source, ability: abilities[0]!.handle });
  }
  return taps;
}

/** Only answer the exact color question the engine planned for this tap. */
export function plannedColor(
  decision: PlayerDecision,
  tap: Tap,
): MatchActionCommand | null {
  if (
    decision.kind !== "mana-color" ||
    decision.domain.kind !== "options" ||
    !tap.chosenColor
  )
    return null;
  const label = manaSymbols[tap.chosenColor].label;
  const options = decision.domain.options.filter(
    (row) => row.label + " mana" === label,
  );
  return options.length === 1
    ? {
        kind: "choose",
        decision: decision.decision,
        response: { kind: "option", option: options[0]!.handle },
      }
    : null;
}
