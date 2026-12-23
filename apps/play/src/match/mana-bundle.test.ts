import { test, expect } from "bun:test";
import { readFileSync } from "node:fs";
import { playerActionSchema, playerSnapshotSchema, playerManaQuoteRequestSchema, playerManaQuoteSchema,
  sameManaPayment, validPlayerManaQuote, type PlayerSnapshot } from "@spellwake/application-contracts";
import { manaBundleStep, manaInputStep, matchesManaPayment } from "./mana-bundle";

type Offer = NonNullable<PlayerSnapshot["actionOffers"]>[number];
const sample = {
  action: { kind: "activate-mana-with-bundle", source: "producer", ability: "output",
    bundle: { spend: [{ color: "white", amount: "40" }] } },
  manaBundle: { colors: ["white", "blue", "black", "red", "green"], minimum: "40", maximum: "40" },
} as Offer;

function examine(offer: Offer) {
  expect(manaBundleStep(offer, [], "41")?.command).toBeNull();
  expect(manaBundleStep(offer, ["40"], "1")?.valid).toBe(false);
  const mixed = manaBundleStep(offer, ["1", "2", "3"], "4")?.command;
  expect(mixed?.bundle.spend.map(r => r.amount)).toEqual(["1", "2", "3", "4", "30"]);
  const late = manaBundleStep(offer, ["0", "0", "0"], "0")?.command;
  expect(late?.bundle.spend).toEqual([{ color: "green", amount: "40" }]);
  expect(playerActionSchema.safeParse(late).success).toBe(true);
  expect(manaBundleStep(offer, ["0", "0"], "40")?.command?.bundle.spend[0]?.color).toBe("black");
}
test("large mana bundles preserve late colours and a changed prefix", () => examine(sample));
test("variable quantity keeps arbitrary precision, empty bundles and exact limits", () => {
  const maximum = "100000000000000000001";
  const variable: Offer = { ...sample, manaBundle: { colors: ["colourless"], minimum: "0", maximum } };
  expect(manaBundleStep(variable, [], maximum)?.command?.bundle.spend[0]?.amount).toBe(maximum);
  expect(manaBundleStep(variable, [], "0")?.command?.bundle.spend).toEqual([]);
  for (const invalid of ["", "01", "-1", "1e2", "100000000000000000002"])
    expect(manaBundleStep(variable, [], invalid)?.command).toBeNull();
});

const proof = process.env.SPELLWAKE_MANA_BUNDLE_OUTPUT;
if (proof) test("native mana projection reaches the last legal output", () => {
  const raw = JSON.parse(readFileSync(proof, "utf8"));
  const snapshot = playerSnapshotSchema.parse(raw);
  examine(snapshot.actionOffers![0]!);
  const range = raw.actionOffers[0].manaBundle;
  range.maximum = "39";
  expect(playerSnapshotSchema.safeParse(raw).success).toBe(false);
  range.maximum = "40";
  range.colors.push(range.colors[0]);
  expect(playerSnapshotSchema.safeParse(raw).success).toBe(false);
});

function checkInputs(offer: Offer) {
  const plans = new Set<string>();
  function visit(prior: string[]) {
    const step = manaInputStep(offer, prior)!;
    expect(step).not.toBeNull();
    expect(manaInputStep(offer, prior, String(step.max + 1n))?.command).toBeNull();
    for (let n = step.min; n <= step.max; ++n) {
      const next = manaInputStep(offer, prior, n.toString())!;
      if (!next.complete) {
        visit([...prior, n.toString()]);
        continue;
      }
      const command = next.command!;
      expect(playerActionSchema.safeParse(command).success).toBe(true);
      const spend = command.payment.spend;
      expect(spend.reduce((total, row) => total + BigInt(row.amount), 0n)).toBe(6n);
      plans.add(JSON.stringify(spend));
    }
  }
  visit([]);
  expect(plans.size).toBe(210);
}

test("payment can reach all 210 allocations and re-enter any prefix", () => {
  const offer: Offer = {
    action: { kind: "activate-mana-with-payment", source: "producer", ability: "output",
      payment: { spend: [{ color: "white", amount: "6" }] } },
    manaInputs: sample.manaBundle!.colors.map(color =>
      ({ color, minimum: "0", maximum: "6", unrestricted: "6", restricted: [] })),
  } as Offer;
  checkInputs(offer);
});

const inputProof = process.env.SPELLWAKE_MANA_INPUT_OUTPUT;
if (inputProof) test("all generic payment allocations from one actual service projection", () => {
  const raw = JSON.parse(readFileSync(inputProof, "utf8"));
  const snapshot = playerSnapshotSchema.parse(raw);
  checkInputs(snapshot.actionOffers![0]!);
  raw.actionOffers[0].manaInputs[0].maximum = "5";
  expect(playerSnapshotSchema.safeParse(raw).success).toBe(false);
});

test("unconfirmed dynamic inputs cannot reuse the initial output", () => {
  expect(manaBundleStep({ ...sample, quoteManaOutput: true }, [], "40")).toBeNull();
  const spend = [{color: "green" as const, amount: "1"}];
  expect(sameManaPayment({spend}, {restrictedMana: [], spend})).toBe(true);
  expect(sameManaPayment({spend}, {spend: [...spend, ...spend]})).toBe(false);
});

test("same-colour restricted lots can be spent to preserve unrestricted mana and respect disallowGeneric", () => {
  const artifactBlue = {
    color: "blue" as const,
    restriction: "artifact-spell-or-ability" as const,
    amount: "1",
  };
  const offer: Offer = {
    action: {
      kind: "activate-mana-with-payment",
      source: "prism",
      ability: "convert",
      payment: { spend: [{ color: "blue", amount: "1" }] },
    },
    manaInputs: [
      { color: "blue", minimum: "0", maximum: "1", unrestricted: "1", restricted: [artifactBlue] },
      { color: "red", minimum: "0", maximum: "1", unrestricted: "1", restricted: [] },
    ],
  } as Offer;
  // Step 1: Blue total (0..1). Choosing 1 leads to Step 2: Blue artifact lot (0..1).
  const pickBlue = manaInputStep(offer, [], "1")!;
  expect(pickBlue.valid).toBe(true);
  expect(pickBlue.complete).toBe(false);
  const spendRestricted = manaInputStep(offer, ["1"], "1")!;
  expect(spendRestricted.complete).toBe(true);
  expect(spendRestricted.command?.payment).toEqual({
    spend: [{ color: "blue", amount: "1" }],
    restrictedMana: [artifactBlue],
  });
  const spendFree = manaInputStep(offer, ["1"], "0")!;
  expect(spendFree.complete).toBe(true);
  expect(spendFree.command?.payment).toEqual({
    spend: [{ color: "blue", amount: "1" }],
    restrictedMana: [],
  });
  // Step 1 choosing 0 Blue -> spends 1 Red directly with no Blue lot prompt.
  const pickRed = manaInputStep(offer, [], "0")!;
  expect(pickRed.complete).toBe(true);
  expect(pickRed.command?.payment).toEqual({
    spend: [{ color: "red", amount: "1" }],
    restrictedMana: [],
  });

  // No-generic restricted lot on {U}{1}: 2 lots of 1 no-generic U + 1 free U -> at most 1 no-generic lot may be spent!
  const noGenericA = {
    color: "blue" as const,
    restriction: "predicate" as const,
    predicate: { allowAnyAbility: true, disallowGeneric: true },
    amount: "1",
  };
  const noGenericB = {
    color: "blue" as const,
    restriction: "artifact-spell-or-ability" as const,
    additionalRestriction: {
      restriction: "predicate" as const,
      predicate: { allowAnyAbility: true, disallowGeneric: true },
    },
    amount: "1",
  };
  const coloredCostOffer: Offer = {
    action: {
      kind: "activate-mana-with-payment",
      source: "prism",
      ability: "convert",
      payment: { spend: [{ color: "blue", amount: "2" }] },
    },
    manaInputs: [
      { color: "blue", minimum: "1", maximum: "2", unrestricted: "1", restricted: [noGenericA, noGenericB] },
    ],
  } as Offer;
  // With 2 Blue paid and only 1 free Blue, exactly 1 no-generic lot must be spent (never both!).
  const chooseFirstLot = manaInputStep(coloredCostOffer, [], "1")!;
  expect(chooseFirstLot.complete).toBe(true);
  expect(chooseFirstLot.command?.payment.restrictedMana).toEqual([noGenericA]);
  const chooseSecondLot = manaInputStep(coloredCostOffer, [], "0")!;
  expect(chooseSecondLot.complete).toBe(true);
  expect(chooseSecondLot.command?.payment.restrictedMana).toEqual([noGenericB]);
});

test("combined cost objects and dynamic mana bundle quote and validate end to end", () => {
  const basis = {
    gameId: "f4444444-4444-4444-8444-444444444444",
    contextId: "f5555555-5555-4555-8555-555555555555",
    epoch: "0",
    revision: "9",
  };
  const viewerSeatId = "f6666666-6666-4666-8666-666666666666";
  const requestId = "f7777777-7777-4777-8777-777777777777";
  const request = playerManaQuoteRequestSchema.parse({
    viewerSeatId,
    command: {
      requestId,
      basis,
      action: {
        kind: "activate-mana-with-cost-objects",
        source: "altar",
        ability: "tap-bundle",
        objects: ["relic-2"],
        payment: { spend: [{ color: "red", amount: "1" }] },
      },
    },
  });
  const answer = playerManaQuoteSchema.parse({
    basis,
    viewerSeatId,
    requestId,
    offer: {
      action: {
        kind: "activate-mana-with-cost-objects",
        source: "altar",
        ability: "tap-bundle",
        objects: ["relic-2"],
        payment: { spend: [{ color: "red", amount: "1" }] },
        bundle: { spend: [{ color: "white", amount: "4" }] },
      },
      manaBundle: { colors: ["white", "blue", "black", "red", "green"], minimum: "4", maximum: "4" },
    },
  });
  expect(validPlayerManaQuote(answer, request)).toBe(true);
  const picked = manaBundleStep(answer.offer, ["0", "0", "0"], "0")!;
  expect(picked.complete).toBe(true);
  expect(picked.command).toEqual({
    kind: "activate-mana-with-cost-objects",
    source: "altar",
    ability: "tap-bundle",
    objects: ["relic-2"],
    payment: { spend: [{ color: "red", amount: "1" }] },
    bundle: { spend: [{ color: "green", amount: "4" }] },
  });
  expect(playerActionSchema.safeParse(picked.command).success).toBe(true);
});

const paidOutput = process.env.SPELLWAKE_MANA_QUOTE_OUTPUT;
if (paidOutput) test("both paid paths reach their own post-payment output with the original restricted lots", () => {
  const raw = JSON.parse(readFileSync(paidOutput, "utf8"));
  const snapshot = playerSnapshotSchema.parse(raw.snapshot);
  const offer = snapshot.actionOffers![0]!;
  expect(offer.quoteManaOutput).toBe(true);
  expect(raw.cases).toHaveLength(2);
  const seen = new Set<string>();
  for (const {body, response} of raw.cases) {
    const request = playerManaQuoteRequestSchema.parse(body);
    const answer = playerManaQuoteSchema.parse(response);
    const action = request.command.action;
    if (action.kind !== "activate-mana-with-payment") throw Error("payment required");
    const color = action.payment.spend[0]!.color;
    const edit = manaInputStep(offer, [])!.color === color ? "1" : "0";
    const payment = manaInputStep(offer, [], edit)?.command?.payment;
    expect<unknown>(payment).toEqual(action.payment);
    expect(validPlayerManaQuote(answer, request)).toBe(true);
    expect(validPlayerManaQuote({ ...answer, viewerSeatId: request.command.requestId }, request)).toBe(false);
    expect(validPlayerManaQuote({ ...answer, basis: { ...answer.basis, revision: "900" } }, request)).toBe(false);
    expect(validPlayerManaQuote({ ...answer, requestId: request.viewerSeatId }, request)).toBe(false);
    const wrong = structuredClone(request);
    if (wrong.command.action.kind !== "activate-mana-with-payment") throw Error("missing payment");
    wrong.command.action.payment.restrictedMana = [];
    expect(validPlayerManaQuote(answer, wrong)).toBe(false);
    const expected = color === "red" ? "3" : "2";
    expect(manaBundleStep(answer.offer, [], "4")?.valid).toBe(false);
    const end = manaBundleStep(answer.offer, ["0","0","0"], "0")?.command;
    expect(end?.bundle.spend).toEqual([{color:"green", amount:expected}]);
    expect(playerActionSchema.safeParse(end).success).toBe(true);
    seen.add(color);
  }
  expect(seen).toEqual(new Set(["red", "green"]));
});

test("matchesManaPayment tracks restricted lot index accurately when an auto-determined lot is skipped", () => {
  const lot0 = {
    color: "blue" as const,
    amount: "1",
    restriction: "predicate" as const,
    predicate: { disallowGeneric: true, allowAnySpell: true },
  };
  const lot1 = {
    color: "blue" as const,
    amount: "1",
    restriction: "predicate" as const,
    predicate: { disallowGeneric: true, allowAnyAbility: true },
  };
  const lot2 = {
    color: "blue" as const,
    amount: "1",
    restriction: "artifact-spell-or-ability" as const,
  };
  const offer = {
    action: {
      kind: "activate-mana-with-cost-objects" as const,
      source: "altar",
      ability: "tap-altar",
      objects: ["relic-1"],
      payment: {
        spend: [{ color: "blue" as const, amount: "2" }],
      },
    },
    manaInputs: [
      {
        color: "blue" as const,
        minimum: "1",
        maximum: "2",
        unrestricted: "1",
        restricted: [lot0, lot1, lot2],
      },
    ],
  };

  // Total blue spend is 2 (minimum colored 1 + 1 generic).
  // Step 0 prompts lot0 (index 0); picking "1" drops coloredLeft to 0 so lot1 is auto-skipped (0..0)
  // and Step 1 prompts lot2 (index 2). Pick "1" from lot2.
  const step0 = manaInputStep(offer, [], "1")!;
  expect(step0.valid).toBe(true);
  expect(step0.restrictedIndex).toBe(0);
  const step1 = manaInputStep(offer, ["1"], "1")!;
  expect(step1.valid).toBe(true);
  expect(step1.restrictedIndex).toBe(2);
  expect(step1.complete).toBe(true);
  expect(step1.command).not.toBeNull();

  // matchesManaPayment must recognize the exact payment produced by manaInputStep.
  expect(matchesManaPayment(offer, step1.command!.payment)).toBe(true);
});
