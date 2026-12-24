import { describe, expect, test } from "bun:test";
import {
  canAddBasic,
  chooseDraftCard,
  completeDraftPick,
  MAX_BASIC_COPIES,
  partitionLimitedPool,
  phantomSeatView,
  viewerSubmittedDeck,
  type DraftSelection,
} from "./phantom";

const card = {
  id: "bf92043e-e0d8-4e0c-ae86-87f32036e28c",
  name: "Test",
  quantity: 1,
  colors: ["W", "G"],
  manaCost: "{2}{W}{G}",
  manaValue: 4,
  typeLine: "Creature",
  rarity: "uncommon",
};

describe("Limited seat view", () => {
  test("only a viewer's own registration locks their builder after reload", () => {
    const opponent = { accountId: "opponent", isSelf: false, deckSubmitted: true };
    const self = { accountId: "viewer", isSelf: true, deckSubmitted: false };
    expect(viewerSubmittedDeck([opponent, self], "viewer")).toBe(false);
    const submitted = { ...self, deckSubmitted: true };
    expect(viewerSubmittedDeck([opponent, submitted], "viewer")).toBe(true);
    expect(viewerSubmittedDeck([{ ...submitted, accountId: null }], "viewer")).toBe(true);
    expect(viewerSubmittedDeck([submitted], "other")).toBe(false);
    expect(viewerSubmittedDeck([submitted], undefined)).toBe(false);
  });

  test("initial registration accepts extra Main basics and no extra Sideboard basics", () => {
    expect(canAddBasic("main", false)).toBe(true);
    expect(canAddBasic("sideboard", false)).toBe(false);
    expect(canAddBasic("main", true)).toBe(true);
    expect(canAddBasic("sideboard", true)).toBe(true);
    expect(canAddBasic("considering", true)).toBe(false);
    expect(MAX_BASIC_COPIES).toBe(99);
  });

  test("lobby and nonparticipants have no pack", () => {
    expect(phantomSeatView(null)).toBeUndefined();
    expect(phantomSeatView({ label: "MYSTERY" })).toBeUndefined();
  });

  test("reconnecting preserves picks and expands duplicate pool copies", () => {
    const payload = {
      label: "Chaos Mix", packId: crypto.randomUUID(), packNumber: 2, pickNumber: 4,
      pack: [card], pool: [{ ...card, id: crypto.randomUUID(), quantity: 2 }],
    };
    const view = phantomSeatView(payload);
    expect(view?.pack[0]?.cost).toEqual(["2", "W", "G"]);
    expect(view?.pack[0]?.color).toBe("M");
    expect(view?.picksRequired).toBe(1);
    expect(view?.burnRequired).toBe(false);
    expect(view?.pool.length).toBe(2);
    expect(view?.pool[0]?.id).not.toBe(view?.pool[1]?.id);
    expect(view?.pool[1]?.id.split("/")[0]).toBe(payload.pool[0]!.id);
    expect(phantomSeatView(payload)).toEqual(view);
    const copy = view!.pool[1]!;
    const history = { draftSideIds: [copy.id, "missing"], draftedMain: [card] };
    expect(partitionLimitedPool(view!.pool, history)).toEqual({
      mainboard: [view!.pool[0]!], sideboard: [copy],
    });
    expect(partitionLimitedPool([], history)).toEqual({ mainboard: [], sideboard: [] });
  });

  test("preserves foil, etched, DFC, promo, border, and frame metadata across pack and pool cards", () => {
    const dfcFront =
      "https://cards.scryfall.io/normal/front/1/a/1a2b3c4d-1234-1234-1234-1234567890ab.jpg";
    const view = phantomSeatView({
      label: "Foundations Draft",
      packId: crypto.randomUUID(),
      packNumber: 1,
      pickNumber: 1,
      pack: [
        {
          ...card,
          name: "Delver of Secrets // Insectile Aberration",
          faceUrl: dfcFront,
          finish: "foil",
          layout: "transform",
          setCode: "isd",
          collectorNumber: "51",
          promoTypes: ["boosterfun"],
          borderColor: "borderless",
          squareCorners: true,
          serialNumber: "012 / 500",
        },
      ],
      pool: [
        {
          ...card,
          id: crypto.randomUUID(),
          name: "Atraxa, Grand Unifier",
          faceUrl: "https://cards.scryfall.io/normal/front/2/b/2b3c4d5e.jpg",
          finish: "etched",
          set_code: "one",
          collector_number: "316",
          promo_types: ["stepandcompleat"],
          frame_effects: ["showcase"],
          border_color: "black",
          full_art: true,
        },
      ],
    });

    const packCard = view?.pack[0];
    expect(packCard?.finish).toContain("Foil");
    expect(packCard?.layout).toBe("transform");
    expect(packCard?.backUrl).toBe(dfcFront.replace("/front/", "/back/"));
    expect(packCard?.setCode).toBe("ISD");
    expect(packCard?.collectorNumber).toBe("51");
    expect(packCard?.promoTypes).toEqual(["boosterfun"]);
    expect(packCard?.borderColor).toBe("borderless");
    expect(packCard?.squareCorners).toBe(true);
    expect(packCard?.serialNumber).toBe("012 / 500");

    const poolCard = view?.pool[0];
    expect(poolCard?.finish).toContain("Foil");
    expect(poolCard?.setCode).toBe("ONE");
    expect(poolCard?.collectorNumber).toBe("316");
    expect(poolCard?.promoTypes).toEqual(["stepandcompleat"]);
    expect(poolCard?.frameEffects).toEqual(["showcase"]);
    expect(poolCard?.fullArt).toBe(true);
  });
});

const rows = [1, 2, 3, 4].map((n) => ({
  ...card, id: `c9a31377-d92d-4222-88a5-7b6ef490c1d${n}`,
}));

function activePack(picksRequired: number, burnRequired: boolean, size = rows.length) {
  const view = phantomSeatView({
    packId: card.id, packNumber: 1, packCount: 4, pickNumber: 2,
    picksRequired, burnRequired, label: "Test", pack: rows.slice(0, size), pool: [],
  });
  if (!view) throw new Error("Malformed seat response");
  return view;
}

describe("choosing distinct draft items", () => {
  const [a, b, c, d] = rows.map((row) => row.id) as [string, string, string, string];

  test("every ordinary, two-pick and pick-and-burn completion is reachable", () => {
    for (const picks of [1, 2]) {
      for (const burn of [false, true]) {
        const view = activePack(picks, burn);
        expect(view.packCount).toBe(4);
        for (const first of [a, b, c, d]) {
          for (const second of [a, b, c, d].filter((id) => id !== first)) {
            const keep = picks === 2 ? [first, second] : [first];
            for (const removed of burn ? [a, b, c, d].filter((id) => !keep.includes(id)) : [null]) {
              let selection: DraftSelection = { itemIds: [] };
              for (const id of removed ? [...keep, removed] : keep) {
                expect(completeDraftPick(view, selection)).toBe(false);
                selection = chooseDraftCard(view, selection, id);
              }
              expect(selection.itemIds).toEqual(keep);
              expect(selection.burnItemId ?? null).toBe(removed);
              expect(completeDraftPick(view, selection)).toBe(true);
            }
          }
        }
      }
    }
  });

  test("changing a keep to a burn requires a replacement, and clearing the burn blocks submission", () => {
    const view = activePack(2, true);
    const marked = chooseDraftCard(view, { itemIds: [a, b] }, a, true);
    expect(marked).toEqual({ itemIds: [b], burnItemId: a });
    expect(completeDraftPick(view, marked)).toBe(false);
    const replaced = chooseDraftCard(view, marked, c);
    expect(completeDraftPick(view, replaced)).toBe(true);
    expect(completeDraftPick(view, chooseDraftCard(view, replaced, a))).toBe(false);
  });

  test("short packs use the current count, reject stale or repeated items, and waive the burn", () => {
    const short = activePack(1, false, 1);
    expect(completeDraftPick(short, { itemIds: [a] })).toBe(true);
    expect(completeDraftPick(short, { itemIds: [a], burnItemId: b })).toBe(false);
    expect(completeDraftPick(short, { itemIds: [b] })).toBe(false);
    expect(completeDraftPick(activePack(2, false), { itemIds: [a, a] })).toBe(false);
    expect(completeDraftPick(activePack(2, true), { itemIds: [a, b], burnItemId: b })).toBe(false);
    expect(completeDraftPick(activePack(0, false, 0), { itemIds: [] })).toBe(false);
  });
});
