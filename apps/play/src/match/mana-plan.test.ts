import { expect, test } from "bun:test";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import { withoutTap, basicTap, flushManaPlan, mayActWithPriority, plannedCommands, previewMana, requiresCommittedManaBeforeDraft, validManaPlan } from "./mana-plan";

const mountain = (handle: string) => ({
  handle, controllerSeatId: "self", tapped: false,
  publicProperties: { supertypes: ["basic"], cardTypes: ["land"] },
  abilities: [{ handle: "tap", kind: "mana", input: { tapsSource: true },
    canActivate: true, manaColor: "red" }],
} as unknown as PlayerObject);
const card = mountain("one");
const view = {
  viewerSeatId: "self", visibleObjects: [card, mountain("two")],
  players: [{ seatId: "self", manaPool: [] }, { seatId: "other", manaPool: [] }],
  castOffers: [{ source: "spell", paySources: ["two"], cost: "{R}" }],
} as unknown as PlayerSnapshot;
const tap = basicTap(card, "tap")!;
const cast = { kind: "cast-untargeted", source: "spell", payment: null } as const;

test("a partial team pass preserves mana planning only with current action permission", () => {
  const afterPass = {
    ...view, turn: { prioritySeatIds: ["other"] }, hasPriorityAction: true, landPlayOffers: [],
  } as unknown as PlayerSnapshot;
  expect(mayActWithPriority(afterPass)).toBe(true);
  expect(mayActWithPriority({ ...afterPass, hasPriorityAction: false })).toBe(false);
  expect(mayActWithPriority(view)).toBe(false);
});

test("the first Giant to pass may still tap a land when mana is their only action", () => {
  const partial = {
    ...view,
    players: view.players.map(player => ({ ...player, teamId: 0, sharedTeamLife: true })),
    turn: { prioritySeatIds: ["other"] },
    castOffers: [], landPlayOffers: [], hasPriorityAction: false,
  } as unknown as PlayerSnapshot;
  expect(mayActWithPriority(partial)).toBe(true);
  expect(mayActWithPriority({ ...partial, visibleObjects: [] })).toBe(false);
  expect(mayActWithPriority({ ...partial, landPlayOffers: undefined })).toBe(false);
  expect(mayActWithPriority({
    ...partial, turn: { ...partial.turn!, prioritySeatIds: ["rival"] },
  })).toBe(false);
});

test("a tap changes only the private preview and leaves the source untouched", () => {
  const preview = previewMana(view, [tap]);
  expect(preview.visibleObjects[0]?.tapped).toBe(true);
  expect(preview.players[0]?.manaPool).toEqual([{ color: "red", amount: "1" }]);
  expect(preview.players[1]).toBe(view.players[1]!);
  expect(card.tapped).toBe(false);
  expect(previewMana(view, [])).toBe(view);
});

test("manual payment uses the selected copy instead of tapping both Mountains", () => {
  const commands = plannedCommands(view, [tap], cast, false)!;
  expect(commands.map(c => c.action)).toEqual([
    { kind: "activate-mana", source: "one", ability: "tap" }, cast,
  ]);
  const exact = basicTap(view.visibleObjects[1]!, "tap")!;
  expect(plannedCommands(view, [exact], cast, true)).toHaveLength(2);
  expect(plannedCommands(view, [tap, exact], exact, true)).toHaveLength(2);
});

test("no stale, duplicated or newly ineligible source can be submitted", () => {
  expect(validManaPlan(view, [tap, tap])).toBe(false);
  expect(validManaPlan(view, [{ ...tap, source: "gone" }])).toBe(false);
  expect(validManaPlan(view, [{ ...tap, color: "blue" }])).toBe(false);
  expect(basicTap({ ...card, tapped: true }, "tap")).toBeNull();
  expect(basicTap({ ...card, faceDown: "cloak" }, "tap")).toBeNull();
  expect(basicTap({ ...card, abilities: [] }, "tap")).toBeNull();
  expect(plannedCommands(view, [tap], { kind: "pass" }, true)).toBeNull();
  expect(plannedCommands(view, [tap], { ...cast, source: "gone" }, true)).toBeNull();
});

test("a staged tap pays for a reconstructed reveal pair once", () => {
  const objectCandidates = Array.from({length:17}, (_, i) => "card-" + i);
  const action = { kind: "turn-face-up" as const, source: "morph", ability: 0,
    selectedObjects: objectCandidates.slice(0, 2),
    payment: { spend: [{ color: "red" as const, amount: "1" }] } };
  const offered = { ...view, actionOffers: [{ action, objectCandidates,
    taps: [{ source: "two", ability: "tap" }] }] };
  const last = { ...action, selectedObjects: ["card-16", "card-15"] };
  expect(plannedCommands(offered, [tap], last, false)?.map(c => c.action)).toEqual([
    {kind: "activate-mana", source: "one", ability: "tap"}, last,
  ]);
  for (const changed of [
    { ...last, selectedObjects: ["card-16", "card-16"] },
    { ...last, selectedObjects: ["card-16", "missing"] },
    { ...last, payment: { ...last.payment } },
  ]) expect(plannedCommands(offered, [tap], changed, true)).toBeNull();
});

test("an offered emblem can spend a planned basic tap only once", () => {
  const action = {kind: "activate-emblem" as const, emblemIndex: 0, creature: "body",
    payment: {spend: [{color: "red" as const, amount: "1"}, {color: "black" as const, amount: "1"}]}};
  const offered = {...view, actionOffers: [{action, taps: [{source: "two", ability: "tap"}]}]};
  const commands = plannedCommands(offered, [tap], action, false);
  expect(commands?.map(c => c.action)).toEqual([
    {kind: "activate-mana", source: "one", ability: "tap"}, action,
  ]);
  expect(plannedCommands(offered, [tap], {...action, creature: "other"}, true)).toBeNull();
});

test("a staged land tap and both ordered costs commit as one announcement", () => {
  const action = { kind: "turn-face-up" as const, source: "morph", ability: 0,
    selectedObjects: ["a", "c"],
    payment: {spend: [{color: "red" as const, amount: "1"}]} };
  const offered = {...view, actionOffers: [{ action,
    objectCostSteps: [
      {kind: "reveal" as const, count:1, candidates: ["a", "b"]},
      {kind: "sacrifice" as const, count:1, candidates: ["c", "d"]},
    ],
    taps: [{source: "two", ability: "tap"}],
  }]};
  const announcement = {...action, selectedObjects: ["b","d"]};
  expect(plannedCommands(offered, [tap], announcement, false)?.map(c => c.action)).toEqual([
    {kind: "activate-mana", source: "one", ability: "tap"}, announcement,
  ]);
  for (const selectedObjects of [["b"], ["d","b"], ["b","b"], ["b","unknown"]]) {
    expect(plannedCommands(offered, [tap], {...announcement, selectedObjects}, true)).toBeNull();
  }
});

test("clicking an earlier land removes only that source and its preview mana", () => {
  const second = basicTap(view.visibleObjects[1]!, "tap")!;
  const remaining = withoutTap([tap, second], tap.source);
  const preview = previewMana(view, remaining);
  expect(preview.visibleObjects.map(card => card.tapped)).toEqual([false, true]);
  expect(preview.players[0]?.manaPool).toEqual([{ color: "red", amount: "1" }]);
  expect(withoutTap(remaining)).toEqual([]);
  expect(withoutTap(remaining, "spent")).toEqual(remaining);
});

test("staged basic taps flush cleanly before explicit mana converters instead of replaying stale quotes", () => {
  const converter = {
    kind: "activate-mana-with-payment" as const,
    source: "prism",
    ability: "convert",
    payment: { spend: [{ color: "red" as const, amount: "1" }] },
  };
  const offered = { ...view, actionOffers: [{ action: converter, quoteManaOutput: true as const }] };
  expect(requiresCommittedManaBeforeDraft(converter)).toBe(true);
  expect(plannedCommands(offered, [tap], converter, true)).toBeNull();
  const flush = flushManaPlan([tap])!;
  expect(flush).toEqual({ kind: "activate-mana", source: "one", ability: "tap" });
  expect(plannedCommands(offered, [tap], flush, false)?.map(c => c.action)).toEqual([flush]);
});

test("build112 basicTap substitution preserves snow supertype and animated cardTypes traits", () => {
  const snowMountain = {
    handle: "snow-mtn",
    controllerSeatId: "self",
    tapped: false,
    publicProperties: { supertypes: ["basic", "snow"], cardTypes: ["land"] },
    abilities: [{ handle: "tap", kind: "mana", input: { tapsSource: true },
      canActivate: true, manaColor: "red" }],
  } as unknown as PlayerObject;
  const animatedMountain = {
    handle: "anim-mtn",
    controllerSeatId: "self",
    tapped: false,
    publicProperties: { supertypes: ["basic"], cardTypes: ["creature", "land"] },
    abilities: [{ handle: "tap", kind: "mana", input: { tapsSource: true },
      canActivate: true, manaColor: "red" }],
  } as unknown as PlayerObject;
  const plainMountain = mountain("plain-mtn");

  const snowTap = basicTap(snowMountain, "tap")!;
  const animTap = basicTap(animatedMountain, "tap")!;
  const plainTap = basicTap(plainMountain, "tap")!;
  expect(snowTap.traitsKey).not.toBe(plainTap.traitsKey);
  expect(animTap.traitsKey).not.toBe(plainTap.traitsKey);

  // Spell explicitly requires tapping the snow mountain ("snow-mtn"): a non-snow Mountain cannot substitute!
  const snowView = {
    viewerSeatId: "self",
    visibleObjects: [plainMountain, snowMountain, animatedMountain],
    players: [{ seatId: "self", manaPool: [] }, { seatId: "other", manaPool: [] }],
    castOffers: [{ source: "snow-spell", paySources: ["snow-mtn"], cost: "{S}" }],
  } as unknown as PlayerSnapshot;
  const snowCast = { kind: "cast-untargeted", source: "snow-spell", payment: null } as const;
  expect(plannedCommands(snowView, [plainTap], snowCast, false)).toBeNull();
  expect(plannedCommands(snowView, [animTap], snowCast, false)).toBeNull();
  expect(plannedCommands(snowView, [snowTap], snowCast, false)?.map(c => c.action)).toEqual([
    { kind: "activate-mana", source: "snow-mtn", ability: "tap" },
    snowCast,
  ]);

  // Animated creature basic land cannot be substituted by a non-creature Mountain, and vice versa.
  const animView = {
    ...snowView,
    castOffers: [{ source: "anim-spell", paySources: ["anim-mtn"], cost: "{R}" }],
  } as unknown as PlayerSnapshot;
  const animCast = { kind: "cast-untargeted", source: "anim-spell", payment: null } as const;
  expect(plannedCommands(animView, [plainTap], animCast, false)).toBeNull();
  expect(plannedCommands(animView, [animTap], animCast, false)?.map(c => c.action)).toEqual([
    { kind: "activate-mana", source: "anim-mtn", ability: "tap" },
    animCast,
  ]);
});
