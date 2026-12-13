import type {
  PlayerDecision,
  PlayerSnapshot,
  PlayerTarget,
} from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";
import { manaSymbols } from "./seat-counters";
import { sameView } from "./snapshot-progress";

type Offer = NonNullable<PlayerSnapshot["castOffers"]>[number];
type Tap = NonNullable<Offer["taps"]>[number];

type PaidAction = Extract<
  MatchActionCommand,
  {
    kind:
      | "cast-untargeted"
      | "cast-targeted"
      | "cast-with-resources"
      | "activate-untargeted-ability"
      | "activate-ability";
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

/** A tap is irreversible. Detect unsupported re-identification before spending. */
export function canFollowPayment(
  view: PlayerSnapshot,
  action: PaidAction,
): boolean {
  const source = currentObject(view, view, action.source, true);
  if (!source || action.kind === "cast-with-resources") return false;
  if ("ability" in action) {
    const selected = source.abilities.find(
      (ab) => ab.handle === action.ability,
    );
    if (
      !selected ||
      source.abilities.filter(
        (ab) => ab.kind === selected.kind && ab.label === selected.label,
      ).length !== 1
    )
      return false;
  }
  if (!("target" in action) || action.target.kind === "seat") return true;
  const target = action.target;
  const handle =
    target.kind === "object"
      ? target.handle
      : view.stack.find((entry) => entry.handle === target.handle)
          ?.sourceObject;
  return !!handle && !!currentObject(view, view, handle, true);
}

/** Resolve All follows only the still-present prefix of the previous stack. */
export function sameStackPrefix(
  before: PlayerSnapshot,
  now: PlayerSnapshot,
): boolean {
  if (
    !sameView(before, now) ||
    before.basis.epoch !== now.basis.epoch ||
    !now.stack.length ||
    now.stack.length > before.stack.length
  )
    return false;
  return now.stack.every((entry, index) => {
    const seen = before.stack[index]!;
    if (
      seen.controllerSeatId !== entry.controllerSeatId ||
      seen.label !== entry.label ||
      seen.targets.length !== entry.targets.length ||
      seen.unavailableTargets !== entry.unavailableTargets ||
      seen.chosenX !== entry.chosenX ||
      JSON.stringify(seen.modes) !== JSON.stringify(entry.modes)
    )
      return false;
    if (
      seen.handle !== entry.handle &&
      (!seen.sourceObject ||
        !entry.sourceObject ||
        currentObject(before, now, seen.sourceObject)?.handle !==
          entry.sourceObject)
    )
      return false;
    return entry.targets.every((target, i) => {
      const prior = seen.targets[i]!;
      if (target.kind === "seat")
        return prior.kind === "seat" && target.seatId === prior.seatId;
      if (target.kind === "object")
        return (
          prior.kind === "object" &&
          currentObject(before, now, prior.handle)?.handle === target.handle
        );
      if (prior.kind !== "stack") return false;
      const slot = before.stack.findIndex((row) => row.handle === prior.handle);
      return slot >= 0 && now.stack[slot]?.handle === target.handle;
    });
  });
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
      next.label === old.label &&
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
      selected.label !== prior.abilities[index]?.label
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
    if (action.kind === "cast-with-resources" && source !== action.source)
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
    case "cast-with-resources":
      return view.castOffers?.find((row) => row.source === action.source);
    case "activate-untargeted-ability":
    case "activate-ability":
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
