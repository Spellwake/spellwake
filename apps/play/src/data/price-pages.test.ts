import { expect, test } from "bun:test";
import {
  playerCastOfferSchema,
  playerPricePageRequestSchema,
  playerPricePageSchema,
  playerTargetKey,
  playerTargetPageRequestSchema,
  playerTargetPageSchema,
  type PlayerPricePage,
  type PlayerPriceSelection,
  type PlayerSnapshot,
  type PlayerTarget,
  type PlayerTargetPage,
} from "@spellwake/application-contracts";
import {
  beginCast,
  chooseCastCostOption,
  chooseCastTarget,
  finishCastGroup,
  mapCastOffers,
} from "../match/cast-draft";
import {
  appendLoadedPrices,
  expandPricePages,
  readNextPricePage,
} from "../match/price-pages";
import { expandTargetPage, readContinuations } from "../match/target-pages";

function syntheticFixture() {
  const basis = {
    gameId: "f4444444-4444-4444-8444-444444444444",
    contextId: "f5555555-5555-4555-8555-555555555555",
    epoch: "0",
    revision: "7",
  };
  const viewerSeatId = "f6666666-6666-4666-8666-666666666666";
  const targets: PlayerTarget[] = Array.from({ length: 33 }, (_, i) => ({
    kind: "object",
    handle: "unit-" + i,
  }));
  const a = targets.at(-1)!;
  const b = targets.at(-2)!;
  const offer = {
    source: "spell-source",
    hasMorePrices: true as const,
    useSlotTargets: true,
    cost: "{0}",
    costOptions: [
      {
        id: "normal",
        label: "Cast normally",
        cost: "{0}",
        useSlotTargets: true,
        targetPlans: [[[targets[0]!, targets[1]!]]],
        targetQuery: 0,
      },
    ],
  };
  const emptyCursor = { family: 0, values: [129] };
  const lateOptionId = "price-late-kicked-70";
  const lateTargetQuery = 1;
  const latePriceSelection: PlayerPriceSelection = {
    source: "spell-source",
    cursor: emptyCursor,
  };
  const pricePages = [
    {
      basis,
      viewerSeatId,
      source: "spell-source",
      from: null,
      options: [],
      cursor: emptyCursor,
    },
    {
      basis,
      viewerSeatId,
      source: "spell-source",
      from: emptyCursor,
      options: [
        {
          id: lateOptionId,
          label: "Kicked ×70",
          cost: "{70}",
          additional: [{ index: 0, times: "70" }],
          useSlotTargets: true,
          targetPlans: [[[targets[0]!, targets[1]!]]],
          targetQuery: lateTargetQuery,
        },
      ],
      cursor: null,
    },
  ];
  const focused = [
    {
      prefix: [[]] as PlayerTarget[][],
      pages: [
        {
          plans: targets.map((t) => [[t, t === a ? b : a]]),
          cursor: null,
          prefix: [[]],
        },
      ],
    },
    {
      prefix: [[a]] as PlayerTarget[][],
      pages: [
        {
          plans: targets.filter((t) => t !== a).map((t) => [[a, t]]),
          cursor: null,
          prefix: [[a]],
        },
      ],
    },
  ];
  return {
    basis,
    viewerSeatId,
    offer,
    pricePages,
    lateOptionId,
    latePriceSelection,
    lateTargetQuery,
    targets,
    focused,
  };
}

async function loadFixture() {
  const path = process.env.SPELLWAKE_PRICE_PAGE_OUTPUT;
  type Fixture = ReturnType<typeof syntheticFixture>;
  const raw: Fixture = path ? await Bun.file(path).json() : syntheticFixture();
  const offer = playerCastOfferSchema.parse(raw.offer);
  const pricePages = raw.pricePages.map((p) => playerPricePageSchema.parse(p));
  const snapshot = {
    basis: raw.basis,
    viewerSeatId: raw.viewerSeatId,
    castOffers: [offer],
    visibleObjects: [],
  } as unknown as PlayerSnapshot;
  const focused = raw.focused.map((row) => ({
    prefix: row.prefix,
    pages: row.pages.map((p) =>
      playerTargetPageSchema.parse({
        ...p,
        basis: raw.basis,
        viewerSeatId: raw.viewerSeatId,
        query: raw.lateTargetQuery,
        price: raw.latePriceSelection,
      }),
    ),
  }));
  return {
    snapshot,
    offer,
    pricePages,
    lateOptionId: raw.lateOptionId,
    latePriceSelection: raw.latePriceSelection,
    lateTargetQuery: raw.lateTargetQuery,
    targets: raw.targets,
    focused,
  };
}

test("price pagination skips empty pages and reaches price-scoped target continuations", async () => {
  const {
    snapshot,
    offer,
    pricePages,
    lateOptionId,
    latePriceSelection,
    lateTargetQuery,
    targets,
    focused,
  } = await loadFixture();

  // Base offer has hasMorePrices=true so beginCast enters cost-option stage.
  const initialOffers = mapCastOffers(snapshot.castOffers!, true);
  expect(initialOffers[0]!.hasMorePrices).toBe(true);
  const started = beginCast(initialOffers, offer.source);
  expect(started.kind).toBe("draft");
  if (started.kind !== "draft") throw Error("expected cost-option draft");
  expect(started.draft.stage).toBe("cost-option");

  // Load price pages (including skipping any empty intermediate page).
  let pageIndex = 0;
  let loaded: ReturnType<typeof appendLoadedPrices> | undefined;
  let cursor = null as PlayerPricePage["cursor"];
  do {
    const result = await readNextPricePage(
      snapshot,
      offer.source,
      cursor,
      async (request) => {
        const parsed = playerPricePageRequestSchema.parse(request);
        const next = pricePages[pageIndex++]!;
        expect(parsed.selection.source).toBe(offer.source);
        expect(parsed.selection.cursor).toEqual(next.from);
        return next;
      },
      new AbortController().signal,
    );
    expect(result).not.toBeNull();
    loaded = appendLoadedPrices(loaded, offer.source, result!);
    cursor = loaded.cursor;
  } while (!loaded.done);

  expect(pageIndex).toBe(pricePages.length);
  expect(loaded.origins.get(lateOptionId)).toEqual(latePriceSelection);

  const pricedSnapshot = expandPricePages(
    snapshot,
    new Map([[offer.source, loaded]]),
  );
  const pricedOffers = mapCastOffers(pricedSnapshot.castOffers!, true);
  expect(pricedOffers[0]!.hasMorePrices).toBeUndefined();

  // Select the late paged price option.
  const pickedPrice = chooseCastCostOption(pricedOffers, started.draft, lateOptionId);
  if (pickedPrice.kind !== "draft") throw Error("expected target stage for late price");
  expect(pickedPrice.draft.stage).toBe("target");

  const loadTargets = async (groups: PlayerTarget[][], pages: PlayerTargetPage[]) => {
    let view = pricedSnapshot;
    let index = 0;
    await readContinuations(
      pricedSnapshot,
      { query: lateTargetQuery, groups, price: latePriceSelection },
      async (request) => {
        const parsed = playerTargetPageRequestSchema.parse(request);
        expect(parsed.price).toEqual(latePriceSelection);
        expect(parsed.prefix).toEqual(groups);
        return pages[index++]!;
      },
      (plans) => {
        view = expandTargetPage(pricedSnapshot, lateTargetQuery, plans, latePriceSelection);
      },
      new AbortController().signal,
    );
    return mapCastOffers(view.castOffers!, true);
  };

  const a = targets.at(-1)!;
  const b = targets.at(-2)!;
  const rootOffers = await loadTargets([[]], focused[0]!.pages);
  const first = chooseCastTarget(rootOffers, pickedPrice.draft, a);
  if (first.kind !== "draft") throw Error("missing first target on late price");
  const secondOffers = await loadTargets([[a]], focused[1]!.pages);
  const second = chooseCastTarget(secondOffers, first.draft, b);
  if (second.kind !== "draft") throw Error("missing second target on late price");
  const done = finishCastGroup(secondOffers[0]!, second.draft);
  if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") {
    throw Error("missing final cast command");
  }
  expect(done.action.slotTargets).toEqual([[a, b]]);
  expect(done.action.additional).toEqual([{ index: 0, times: "70" }]);

  // Negative control: removing the late pair causes failure.
  const missingPages = focused[1]!.pages.map((p) => ({
    ...p,
    plans: p.plans.filter(
      (row) =>
        playerTargetKey(row[0]![0]!) !== playerTargetKey(a) ||
        playerTargetKey(row[0]![1]!) !== playerTargetKey(b),
    ),
  }));
  const brokenOffers = await loadTargets([[a]], missingPages);
  expect(chooseCastTarget(brokenOffers, first.draft, b).kind).toBe("ignored");
});

test("stale, cross-seat, wrong-source, or stalled price pages are rejected", async () => {
  const { snapshot, offer, pricePages } = await loadFixture();
  const basePage = pricePages[0]!;
  for (const wrong of [
    { source: "other-card" },
    { viewerSeatId: "11111111-1111-4111-8111-111111111111" },
    { basis: { ...snapshot.basis, revision: "999" } },
    { from: { family: 0, values: [999] } },
    { from: { family: 0, values: [1] }, cursor: { family: 0, values: [1] } },
  ]) {
    const start = wrong.from && wrong.cursor ? wrong.from : null;
    await expect(
      readNextPricePage(
        snapshot,
        offer.source,
        start,
        async () => ({ ...basePage, ...wrong }),
        new AbortController().signal,
      ),
    ).rejects.toThrow("Stale price page");
  }
});

test("mismatched price scope on a target page is rejected", async () => {
  const { snapshot, latePriceSelection, lateTargetQuery, focused } = await loadFixture();
  let published = false;
  await expect(
    readContinuations(
      snapshot,
      { query: lateTargetQuery, groups: [[]], price: latePriceSelection },
      async () => ({
        ...focused[0]!.pages[0]!,
        price: { source: "different-source", cursor: null },
      }),
      () => {
        published = true;
      },
      new AbortController().signal,
    ),
  ).rejects.toThrow("Stale target page");
  expect(published).toBe(false);
});

test("expandTargetPage scopes target plans strictly to matching price-page origins", () => {
  const basis = {
    gameId: "f4444444-4444-4444-8444-444444444444",
    contextId: "f5555555-5555-4555-8555-555555555555",
    epoch: "0",
    revision: "7",
  };
  const viewerSeatId = "f6666666-6666-4666-8666-666666666666";
  const a: PlayerTarget = { kind: "object", handle: "unit-a" };
  const b: PlayerTarget = { kind: "object", handle: "unit-b" };
  const c: PlayerTarget = { kind: "object", handle: "unit-c" };
  const page1Selection: PlayerPriceSelection = {
    source: "spell-source",
    cursor: null,
  };
  const page2Selection: PlayerPriceSelection = {
    source: "spell-source",
    cursor: { family: 1, values: [69] },
  };
  const snapshot = {
    basis,
    viewerSeatId,
    castOffers: [
      playerCastOfferSchema.parse({
        source: "spell-source",
        useSlotTargets: true,
        cost: "{0}",
        costOptions: [
          {
            id: "opt-page-1",
            label: "Page 1 option",
            cost: "{1}",
            useSlotTargets: true,
            targetPlans: [[[a]]],
            targetQuery: 64,
          },
          {
            id: "opt-page-2",
            label: "Page 2 option",
            cost: "{2}",
            useSlotTargets: true,
            targetPlans: [[[b]]],
            targetQuery: 64,
          },
        ],
      }),
    ],
    visibleObjects: [],
  } as unknown as PlayerSnapshot;
  const origins = new Map<string, PlayerPriceSelection>([
    ["opt-page-1", page1Selection],
    ["opt-page-2", page2Selection],
  ]);

  const expanded = expandTargetPage(
    snapshot,
    64,
    [[[c]]],
    page2Selection,
    origins,
  );
  const opts = expanded.castOffers![0]!.costOptions!;
  const opt1 = opts.find((o) => o.id === "opt-page-1")!;
  const opt2 = opts.find((o) => o.id === "opt-page-2")!;
  // Page 1's option (which reuses targetQuery 64) must NOT receive page 2's plans.
  expect(opt1.targetPlans).toEqual([[[a]]]);
  expect(opt2.targetPlans).toEqual([[[b]], [[c]]]);
});

const modifierPricePagesOutput = process.env.SPELLWAKE_PRICE_PAGES_OUTPUT;
test("multi-page modifier price pagination loads every page cleanly", async () => {
  type ModifierFixture = {
    offer: unknown;
    first: string;
    second: string;
    pages: unknown[];
  };
  const raw: ModifierFixture = modifierPricePagesOutput
    ? await Bun.file(modifierPricePagesOutput).json()
    : {
        first: "chorus-1",
        second: "chorus-2",
        offer: {
          source: "spell-mod",
          hasMorePrices: true,
          cost: "{R}",
          costOptions: [
            { id: "normal", label: "Cast normally", cost: "{R}" },
            {
              id: "price-1",
              label: "Add 1 counter (Chorus 1)",
              cost: "{1}{R}",
              intent: { counterMana: 1, counterSource: "chorus-1" },
            },
          ],
        },
        pages: [
          {
            basis: {
              gameId: "f4444444-4444-4444-8444-444444444444",
              contextId: "f5555555-5555-4555-8555-555555555555",
              epoch: "0",
              revision: "0",
            },
            viewerSeatId: "f6666666-6666-4666-8666-666666666666",
            source: "spell-mod",
            from: null,
            cursor: null,
            options: [
              {
                id: "price-2",
                label: "Add 1 counter (Chorus 2)",
                cost: "{1}{R}",
                intent: { counterMana: 1, counterSource: "chorus-2" },
              },
            ],
          },
        ],
      };
  const offer = playerCastOfferSchema.parse(raw.offer);
  const pages = raw.pages.map((p) => playerPricePageSchema.parse(p));
  const firstPage = pages[0]!;
  const snapshot = {
    basis: firstPage.basis,
    viewerSeatId: firstPage.viewerSeatId,
    castOffers: [offer],
    visibleObjects: [],
  } as unknown as PlayerSnapshot;

  let pageIndex = 0;
  let loaded: ReturnType<typeof appendLoadedPrices> | undefined;
  let cursor = null as PlayerPricePage["cursor"];
  do {
    const result = await readNextPricePage(
      snapshot,
      offer.source,
      cursor,
      async (request) => {
        const parsed = playerPricePageRequestSchema.parse(request);
        const next = pages[pageIndex++]!;
        expect(parsed.selection.source).toBe(offer.source);
        expect(parsed.selection.cursor).toEqual(next.from);
        return next;
      },
      new AbortController().signal,
    );
    expect(result).not.toBeNull();
    loaded = appendLoadedPrices(loaded, offer.source, result!);
    cursor = loaded.cursor;
  } while (!loaded.done);

  expect(pageIndex).toBe(pages.length);
  const priced = expandPricePages(snapshot, new Map([[offer.source, loaded]]));
  const pricedOffer = priced.castOffers![0]!;
  expect(pricedOffer.hasMorePrices).toBeUndefined();
  const totalExpected =
    (offer.costOptions?.length ?? 0) +
    pages.reduce((sum, page) => sum + page.options.length, 0);
  expect(pricedOffer.costOptions?.length).toBe(totalExpected);
  // Every option id across initial + paged options is unique and selectable.
  const ids = new Set(pricedOffer.costOptions!.map((o) => o.id));
  expect(ids.size).toBe(totalExpected);
  const mapped = mapCastOffers(priced.castOffers!, true);
  const started = beginCast(mapped, offer.source);
  expect(started.kind).toBe("draft");
  if (started.kind !== "draft") throw Error("expected cost-option draft");
  const lastId = pricedOffer.costOptions!.at(-1)!.id;
  const chosen = chooseCastCostOption(mapped, started.draft, lastId);
  expect(chosen.kind).not.toBe("ignored");
});
