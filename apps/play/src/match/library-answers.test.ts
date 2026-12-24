import { readFileSync } from "node:fs";
import { searchCastAction, canActivateManaDuringDecision } from "./action-wiring";
import { expect, test } from "bun:test";
import {
  playerActionSchema,
  playerSnapshotSchema,
  playerChoiceSchema,
  playerCommandSchema,
  playerDecisionSchema,
  validPlayerChoice,
  type PlayerDomain,
} from "@spellwake/application-contracts";
import {
  initialLibrarySearchDraft,
  initialLibraryTopDraft,
  librarySearchEntering,
  librarySearchMax,
  librarySearchReady,
  librarySearchReply,
  librarySearchToggle,
  libraryTopReply,
  moveLibraryTopCard,
  moved,
} from "./decision-drafts";

const eligible = ["Forest", "Forest", "Plains", "Island"].map((label, i) => ({
  handle: `option-${i}`,
  label,
}));
const search: Extract<PlayerDomain, { kind: "library-search" }> = {
  kind: "library-search",
  inspected: eligible.map(({ label }) => label),
  eligible,
};
const top = initialLibraryTopDraft({
  kind: "library-top",
  inspected: eligible,
});

test("a one-card decision keeps, moves, or restores exactly the inspected card before confirmation", () => {
  const initial = initialLibraryTopDraft({ kind: "library-top", inspected: eligible.slice(0, 1) });
  const other = moveLibraryTopCard(initial, "top", 0, "transfer");
  const restored = moveLibraryTopCard(other, "other", 0, "transfer");
  expect(libraryTopReply(initial, false)).toEqual({ kind: "scry", top: ["option-0"], bottom: [] });
  expect(libraryTopReply(other, false)).toEqual({ kind: "scry", top: [], bottom: ["option-0"] });
  expect(libraryTopReply(other, true)).toEqual({ kind: "surveil", top: [], graveyard: ["option-0"] });
  expect(restored).toEqual(initial);
});

test("scry preserves both draw orders even with duplicate card names", () => {
  let draft = moveLibraryTopCard(top, "top", 0, "transfer");
  draft = moveLibraryTopCard(draft, "top", 1, "transfer");
  draft = moveLibraryTopCard(draft, "other", 1, "earlier");
  draft = moveLibraryTopCard(draft, "top", 0, "later");
  const reply = libraryTopReply(draft, false);
  expect(playerChoiceSchema.parse(reply)).toEqual({
    kind: "scry",
    top: ["option-3", "option-1"],
    bottom: ["option-2", "option-0"],
  });
  expect(moveLibraryTopCard(draft, "top", 0, "earlier")).toEqual(draft);
});

test("surveil can return cards from the graveyard pile to either end of the top", () => {
  let draft = top;
  for (let i = 0; i < eligible.length; i++)
    draft = moveLibraryTopCard(draft, "top", 0, "transfer");
  expect(draft.top).toEqual([]);
  draft = moveLibraryTopCard(draft, "other", 1, "transfer");
  draft = moveLibraryTopCard(draft, "other", 0, "transfer");
  draft = moveLibraryTopCard(draft, "top", 1, "earlier");
  expect(playerChoiceSchema.parse(libraryTopReply(draft, true))).toEqual({
    kind: "surveil",
    top: ["option-0", "option-1"],
    graveyard: ["option-2", "option-3"],
  });
});

test("pile one obeys the narrower supplied limit, the other cards form pile two", () => {
  const domain = { ...search, mode: "divide-pile" as const, maximum: 2 };
  const blank = initialLibrarySearchDraft(domain);
  expect(librarySearchReady(domain, blank)).toBe(true);
  const draft = eligible.reduce(
    (curr, option) => librarySearchToggle(domain, curr, option.handle),
    blank,
  );
  expect(librarySearchReply(domain, draft)).toEqual({
    kind: "objects",
    objects: ["option-0", "option-1"],
  });
  expect(librarySearchReady({ ...domain, maximum: 1 }, draft)).toBe(false);
  expect(
    librarySearchToggle({ ...domain, maximum: 0 }, blank, "option-1"),
  ).toBe(blank);
  expect(librarySearchMax({ ...domain, maximum: 10 })).toBe(eligible.length);
  expect(librarySearchMax({ ...domain, mode: "look-top" })).toBe(1);
});

test("a revealed pile can contain any subset, including the entire reveal", () => {
  const options = Array.from({length:12}, (_,i) => ({handle:"card-"+i,label:"Forest"}));
  const d = { ...search, mode:"divide-pile" as const, eligible: options, inspected:options.map(x=>x.label) };
  for (let mask=0;mask<4096;mask++) {
    const objects = options.filter((_,i)=>mask & (1<<i)).map(x=>x.handle);
    const draft = objects.reduce((state,id)=>librarySearchToggle(d,state,id),initialLibrarySearchDraft(d));
    expect(librarySearchReady(d,draft)).toBe(true);
    expect(librarySearchReply(d,draft)).toEqual({kind:"objects",objects});
  }
});

test("library selection compares all supplied name groups independently of display labels", () => {
  const domain = {
    ...search, mode: "hand-batch" as const, maximum: 4,
    restriction: { kind: "different-names" as const, groups: [[1, 2], [3], [2], [4]] },
  };
  const first = librarySearchToggle(domain, initialLibrarySearchDraft(domain), "option-0");
  expect(librarySearchToggle(domain, first, "option-2")).toBe(first);
  expect(librarySearchReady(domain, { ...first, selected: ["option-0", "option-2"] })).toBe(false);
  expect(librarySearchToggle(domain, first, "option-1").selected).toEqual(["option-0", "option-1"]);
  const cleared = librarySearchToggle(domain, first, "option-0");
  expect(librarySearchToggle(domain, cleared, "option-2").selected).toEqual(["option-2"]);
});

test("different powers must be known and distinct across the selection", () => {
  const domain = {
    ...search, mode: "hand-batch" as const, maximum: 2,
    restriction: { kind: "different-powers" as const, groups: [[1], [1], [], [2]] },
  };
  const first = librarySearchToggle(domain, initialLibrarySearchDraft(domain), "option-0");
  expect(librarySearchToggle(domain, first, "option-1")).toBe(first);
  expect(librarySearchToggle(domain, first, "option-2")).toBe(first);
  expect(librarySearchToggle(domain, first, "option-3").selected).toEqual(["option-0", "option-3"]);
});

test("changing destination order changes which entry choices are sent", () => {
  const domain = {
    ...search,
    mode: "battlefield-then-hand" as const,
    entryColorOffers: [
      { object: "option-0", colors: ["green" as const] },
      { object: "option-1", colors: ["blue" as const] },
    ],
  };
  const draft = initialLibrarySearchDraft(domain);
  draft.selected = moved(["option-0", "option-1"], 1, 0);
  expect(librarySearchEntering(domain, draft)).toEqual(["option-1"]);
  expect(playerChoiceSchema.parse(librarySearchReply(domain, draft))).toEqual({
    kind: "search-with-entry-colors",
    objects: ["option-1", "option-0"],
    colors: [{ object: "option-1", color: "blue" }],
  });
  const together = { ...domain, mode: "battlefield-timestamp-order" as const };
  expect(librarySearchEntering(together, draft)).toEqual([
    "option-1",
    "option-0",
  ]);
  expect(librarySearchReady(together, draft)).toBe(true);
});

test("battlefield search preserves all ordered selections and requires the full mandatory batch", () => {
  const viewer = "00000000-0000-4000-8000-000000000001";
  const opponent = "00000000-0000-4000-8000-000000000002";
  const basis = { gameId: viewer, contextId: opponent, epoch: "0", revision: "4" };
  const handles = eligible.map(({ handle }) => handle);
  const orders: string[][] = [[]];
  for (const prefix of orders) {
    if (prefix.length < 3) {
      for (const handle of handles) {
        if (!prefix.includes(handle)) orders.push([...prefix, handle]);
      }
    }
  }
  expect(orders).toHaveLength(41);
  for (const required of [false, true]) {
    const domain = { ...search, mode: "battlefield-timestamp-order" as const, maximum: 3, required };
    const offer = playerDecisionSchema.parse({
      basis, decision: "search", respondingSeatIds: [viewer],
      visibility: "responding-seat", kind: "library-search", deadlineAt: null, domain,
    });
    const accepts = (response: unknown) => {
      const command = playerCommandSchema.safeParse({
        requestId: viewer, basis, action: { kind: "choose", decision: "search", response },
      });
      return command.success && validPlayerChoice(offer, command.data, viewer, [viewer, opponent]);
    };
    const initial = initialLibrarySearchDraft(domain);
    for (const objects of orders) {
      const draft = objects.reduce((d, id) => librarySearchToggle(domain, d, id), initial);
      const expected = !required || objects.length === 3;
      expect(librarySearchReady(domain, draft)).toBe(expected);
      const reply = librarySearchReply(domain, draft);
      expect(reply).toEqual({ kind: "objects", objects });
      expect(accepts(reply)).toBe(true);
    }
    for (const selected of [handles, [handles[0]!, handles[0]!, handles[1]!]]) {
      expect(librarySearchReady(domain, { ...initial, selected })).toBe(false);
    }
    expect(accepts({ kind: "objects", objects: [handles[0]!, handles[0]!] })).toBe(false);
    expect(librarySearchMax({ ...domain, eligible: eligible.slice(0, 1) })).toBe(1);
    expect(librarySearchMax({ ...domain, mode: "battlefield-then-hand" })).toBe(2);
  }
});

test("a drag between piles inserts at the drop position and preserves adjacent cards", () => {
  let draft = moveLibraryTopCard(top, "top", 0, "transfer");
  draft = moveLibraryTopCard(draft, "top", 1, "transfer");
  draft = moveLibraryTopCard(draft, "top", 0, "transfer", 1);
  expect(libraryTopReply(draft, false)).toEqual({
    kind: "scry",
    top: ["option-3"],
    bottom: ["option-0", "option-1", "option-2"],
  });
  expect(moveLibraryTopCard(draft, "other", 0, "transfer", 0).top).toEqual([
    "option-0",
    "option-3",
  ]);
  for (const index of [-1, 0.5, 4]) {
    expect(moveLibraryTopCard(draft, "other", 0, "transfer", index)).toBe(
      draft,
    );
  }
});

test("an explicit zero price casts directly and a deferred search enters payment", () => {
  const card = {source: "source", label: "Card"};
  expect(searchCastAction({ ...card, payment: { spend: [] } }).kind).toBe("cast-untargeted");
  const open = searchCastAction({ ...card, payment: null });
  expect(open.kind).toBe("cast-with-resources");
  expect(playerActionSchema.parse(open)).toEqual(open);
});

const searchPayment = process.env.SPELLWAKE_SEARCH_PAYMENT_OUTPUT;
if (searchPayment) test("native private search, payment, cancel and resumption share the same action", () => {
  const raw = JSON.parse(readFileSync(searchPayment, "utf8"));
  const [view, observer, bill, cancel, funded, resumed] =
    [raw.view, raw.observer, raw.bill, raw.cancel, raw.funded, raw.resumed].map(value => playerSnapshotSchema.parse(value));
  expect(observer!.decisions).toHaveLength(0);
  const choice = view!.decisions[0]!;
  expect(canActivateManaDuringDecision(choice)).toBe(false);
  if (choice.domain.kind !== "library-search") throw Error("expected a private search");
  const announcement = searchCastAction(choice.domain.castOffers![0]!);
  expect(playerActionSchema.parse(raw.opening.action)).toEqual(announcement);
  for (const step of [bill!, funded!]) expect(canActivateManaDuringDecision(step.decisions[0]!)).toBe(true);
  for (const [step, count] of [[cancel!, 1], [resumed!, 0]] as const) {
    const domain = step.decisions[0]!.domain;
    if (domain.kind !== "library-search") throw Error("search did not resume");
    expect(domain.castOffers ?? []).toHaveLength(count);
  }
});
