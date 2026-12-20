import { expect, test } from "bun:test";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import { basicTap, mayActWithPriority, plannedCommands, previewMana, validManaPlan } from "./mana-plan";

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
