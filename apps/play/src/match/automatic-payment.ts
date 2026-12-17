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
): readonly string[] {
  const offer = now.castOffers?.find((candidate) => candidate.source === spell);
  if (offer) return offer.paySources ?? [];
  return original.flatMap((handle) => {
    const card = currentObject(before, now, handle);
    return card ? [card.handle] : [];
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
    action.kind === "cast-with-resources" ||
    action.kind === "activate-with-cost-objects" ||
    action.kind === "activate-permanent-targets" ||
    action.kind === "activate-untargeted-x" ||
    action.kind === "activate-loyalty-x" ||
    action.kind === "cycle" ||
    action.kind === "transmute" ||
    action.kind === "ninjutsu"
  )
    return false;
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
  if (action.kind === "cast-targeted") {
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
      (action.kind === "cast-with-resources" ||
        action.kind === "activate-with-cost-objects" ||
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
        (candidate) => JSON.stringify(candidate) === JSON.stringify(target),
      )
    )
      return null;
  }
  return next;
}

export function paymentOffer(view: PlayerSnapshot, action: MatchActionCommand) {
  switch (action.kind) {
    case "cast-untargeted":
    case "cast-targeted":
      return view.castOffers?.find((row) => row.source === action.source);
    case "cast-with-resources": {
      const base = view.castOffers?.find((row) => row.source === action.source);
      if (!base) return undefined;
      if (action.chosenX !== undefined && base.xChoices?.length) {
        const chosen = base.xChoices.find(
          (choice) => String(choice.x) === action.chosenX,
        );
        if (chosen) {
          return {
            ...base,
            cost: chosen.cost,
            ...(chosen.taps ? { taps: chosen.taps } : { taps: [] }),
            ...(chosen.paySources
              ? { paySources: chosen.paySources }
              : { paySources: [] }),
            ...(chosen.payment !== undefined
              ? { payment: chosen.payment }
              : { payment: undefined }),
            ...(chosen.targets !== undefined ? { targets: chosen.targets } : {}),
          };
        }
      }
      const add = action.additional?.[0];
      if (add && base.kickerOptions?.length) {
        const kicker = base.kickerOptions.find(
          (opt) => opt.index === add.index && String(opt.times) === add.times,
        );
        if (kicker) {
          return {
            ...base,
            cost: kicker.cost,
            ...(kicker.taps ? { taps: kicker.taps } : { taps: [] }),
            ...(kicker.paySources
              ? { paySources: kicker.paySources }
              : { paySources: [] }),
            ...(kicker.payment !== undefined
              ? { payment: kicker.payment }
              : { payment: undefined }),
            ...(kicker.targets !== undefined ? { targets: kicker.targets } : {}),
          };
        }
      }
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
    case "ninjutsu":
      return view.visibleObjects
        .find((object) => object.handle === action.source)
        ?.abilities.find((ability) => ability.handle === action.ability)
        ?.activation;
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
