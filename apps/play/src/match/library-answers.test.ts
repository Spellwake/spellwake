import { expect, test } from "bun:test";
import {
  playerChoiceSchema,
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
  expect(librarySearchMax({ ...domain, maximum: 10 })).toBe(5);
  expect(librarySearchMax({ ...domain, mode: "look-top" })).toBe(1);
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
