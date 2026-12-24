import { describe, expect, test } from "bun:test";
import {
  PLAYER_ITEMS,
  playerPromptDomainSchema,
  playerChoiceSchema,
  playerDecisionSchema,
  validPlayerChoice,
  type PlayerChoice,
  type PlayerCommand,
  type PlayerDecision,
  type PlayerDomain,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  attackCostPayment,
  combatManaQuote,
  counterLeft,
  counterReply,
  counterStep,
  distributionLeft,
  distributionReady,
  distributionReply,
  distributionStep,
  initialLibrarySearchDraft,
  initialPaymentDraft,
  availablePayment,
  resolutionPool,
  initialPromptPartitionDraft,
  librarySearchMax,
  librarySearchReady,
  librarySearchReply,
  librarySearchSetHandGraveyard,
  librarySearchToggle,
  modesReady,
  modesReply,
  modeTargetOpen,
  moved,
  parseRulesInteger,
  paymentReady,
  paymentReply,
  paymentStep,
  preventionLeft,
  preventionReply,
  preventionStep,
  promptCardNameReady,
  promptCardNameReply,
  promptCategoryLabel,
  promptDistributeLeft,
  promptDistributeReady,
  promptDistributeReply,
  promptDistributeStep,
  promptNumberReady,
  promptNumberReply,
  promptObjectsReady,
  promptObjectsReply,
  promptObjectsToggle,
  promptOptionsReady,
  promptOptionsReply,
  promptOptionsStep,
  promptOptionsToggle,
  promptPartitionAssign,
  promptPartitionReady,
  promptPartitionReply,
  promptPlayersReady,
  promptPlayersReply,
  promptPlayersToggle,
  promptTargetsReady,
  promptTargetsReply,
  promptTargetsToggle,
  promptTextReady,
  promptTextReply,
  targetListReady,
  toggledMode,
  toggledModeTarget,
  toggledTarget,
  type CounterDraft,
  type DistributionDraft,
  type ModesDraft,
  type PreventionDraft,
  type PromptSubDomain,
} from "./decision-drafts";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const OPPONENT = "22222222-2222-4222-8222-222222222222";
const ROSTER = [VIEWER, OPPONENT] as const;
const BASIS = {
  gameId: "33333333-3333-4333-8333-333333333333",
  contextId: "44444444-4444-4444-8444-444444444444",
  epoch: "1",
  revision: "1",
};

function allowsChoice(
  kind: PlayerDecision["kind"],
  domain: PlayerDomain,
  response: PlayerChoice,
  visibility: PlayerDecision["visibility"] = "public",
): boolean {
  const decision: PlayerDecision = {
    decision: "dec-1",
    basis: BASIS,
    respondingSeatIds: [VIEWER],
    visibility,
    kind,
    domain,
    deadlineAt: null,
  };
  if (!playerDecisionSchema.safeParse(decision).success) return false;
  if (!playerChoiceSchema.safeParse(response).success) return false;
  const command: PlayerCommand = {
    requestId: "55555555-5555-4555-8555-555555555555",
    basis: BASIS,
    action: { kind: "choose", decision: decision.decision, response },
  };
  return validPlayerChoice(decision, command, VIEWER, ROSTER);
}

type Domain<Kind extends PlayerDomain["kind"]> = Extract<
  PlayerDomain,
  { kind: Kind }
>;
const object = (handle: string): PlayerTarget => ({ kind: "object", handle });
const accepted = (reply: unknown): boolean =>
  playerChoiceSchema.safeParse(reply).success;

describe("ordering", () => {
  test("moves one item and leaves the rest in order", () => {
    expect(moved(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
    expect(moved(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
  });
  test("a move past either end changes nothing", () => {
    expect(moved(["a", "b"], 0, -1)).toEqual(["a", "b"]);
    expect(moved(["a", "b"], 1, 2)).toEqual(["a", "b"]);
  });
});

describe("a list of targets", () => {
  const domain: Domain<"target-list"> = {
    kind: "target-list",
    targets: [object("a"), object("b"), object("c")],
    minimum: "1",
    maximum: "2",
  };
  test("holds no more than the most allowed, and only offered targets", () => {
    let chosen: PlayerTarget[] = [];
    for (const handle of ["a", "b", "c", "z"])
      chosen = toggledTarget(domain, chosen, object(handle));
    expect(chosen).toEqual([object("a"), object("b")]);
    expect(targetListReady(domain, chosen)).toBe(true);
    expect(accepted({ kind: "target-list", targets: chosen })).toBe(true);
  });
  test("is not ready below the least, and a second press takes a target away", () => {
    expect(targetListReady(domain, [])).toBe(false);
    expect(toggledTarget(domain, [object("a")], object("a"))).toEqual([]);
  });
});

describe("removing counters", () => {
  const domain: Domain<"counter-removal"> = {
    kind: "counter-removal",
    permanent: "p",
    maximum: 3,
    available: [
      { kind: "plus-one", count: 2 },
      { kind: "charge", count: 4 },
    ],
  };
  test("never exceeds what the permanent has or the most that may go", () => {
    let draft: CounterDraft = {};
    for (let i = 0; i < 5; i += 1)
      draft = counterStep(domain, draft, "plus-one", 1);
    for (let i = 0; i < 5; i += 1)
      draft = counterStep(domain, draft, "charge", 1);
    expect(draft).toEqual({ "plus-one": 2, charge: 1 });
    expect(counterLeft(domain, draft)).toBe(0);
    const reply = counterReply(draft);
    expect(accepted(reply)).toBe(true);
    expect(reply.counters.reduce((sum, entry) => sum + entry.count, 0)).toBe(3);
  });
  test("a kind stepped back to none is left out of the answer", () => {
    const draft = counterStep(
      domain,
      counterStep(domain, {}, "charge", 1),
      "charge",
      -1,
    );
    expect(counterReply(draft).counters).toEqual([]);
    expect(counterStep(domain, {}, "charge", -1)).toEqual({});
  });
});

describe("preventing damage", () => {
  const domain: Domain<"prevention"> = {
    kind: "prevention",
    attempts: [
      { attempt: "x", maximum: "2", label: "Bolt on Guide" },
      { attempt: "y", maximum: "5", label: "Shock on you" },
    ],
    required: "3",
  };
  test("places exactly the required amount within each attempt's most", () => {
    let draft: PreventionDraft = {};
    for (let i = 0; i < 4; i += 1)
      draft = preventionStep(domain, draft, "x", 1);
    for (let i = 0; i < 4; i += 1)
      draft = preventionStep(domain, draft, "y", 1);
    expect(draft).toEqual({ x: 2, y: 1 });
    expect(preventionLeft(domain, draft)).toBe(0);
    const reply = preventionReply(draft);
    expect(accepted(reply)).toBe(true);
    expect(reply.allocations).toEqual([
      { attempt: "x", amount: "2" },
      { attempt: "y", amount: "1" },
    ]);
  });
  test("says how much is still to place", () => {
    expect(preventionLeft(domain, { x: 1 })).toBe(2);
  });
});

describe("a trigger's modes", () => {
  const domain: Domain<"trigger-modes"> = {
    kind: "trigger-modes",
    minimum: 1,
    maximum: 2,
    distinctTargets: true,
    modes: [
      { index: 0, targetRequired: true, targets: [object("a"), object("b")] },
      { index: 1, targetRequired: false, targets: [] },
      {
        index: 2,
        targetRequired: true,
        multiple: [1, 2],
        targets: [object("a"), object("b"), object("c")],
      },
    ],
  };
  test("is ready only once each chosen mode has the targets it takes", () => {
    let draft: ModesDraft = toggledMode(domain, [], 0);
    expect(modesReady(domain, draft)).toBe(false);
    draft = toggledModeTarget(domain, draft, 0, object("a"));
    expect(modesReady(domain, draft)).toBe(true);
    expect(modesReply(domain, draft)).toEqual({
      kind: "trigger-modes",
      modes: [{ mode: 0, target: object("a") }],
    });
    expect(accepted(modesReply(domain, draft))).toBe(true);
  });
  test("a single target swaps, and a mode with none sends none", () => {
    let draft: ModesDraft = toggledMode(domain, [], 0);
    draft = toggledModeTarget(domain, draft, 0, object("a"));
    draft = toggledModeTarget(domain, draft, 0, object("b"));
    draft = toggledMode(domain, draft, 1);
    expect(modesReply(domain, draft).modes).toEqual([
      { mode: 0, target: object("b") },
      { mode: 1, target: null },
    ]);
    expect(accepted(modesReply(domain, draft))).toBe(true);
  });
  test("holds no more modes than allowed, and no target twice where they must differ", () => {
    let draft: ModesDraft = toggledMode(domain, [], 0);
    draft = toggledMode(domain, draft, 2);
    expect(toggledMode(domain, draft, 1)).toEqual(draft);
    draft = toggledModeTarget(domain, draft, 0, object("a"));
    expect(modeTargetOpen(domain, draft, 2, object("a"))).toBe(false);
    draft = toggledModeTarget(domain, draft, 2, object("a"));
    draft = toggledModeTarget(domain, draft, 2, object("b"));
    draft = toggledModeTarget(domain, draft, 2, object("c"));
    expect(modesReply(domain, draft).modes).toEqual([
      { mode: 0, target: object("a") },
      { mode: 2, target: null, targets: [object("b"), object("c")] },
    ]);
    expect(modesReady(domain, draft)).toBe(true);
    expect(accepted(modesReply(domain, draft))).toBe(true);
  });
  test("a second press takes a mode away with its targets", () => {
    const draft = toggledModeTarget(
      domain,
      toggledMode(domain, [], 0),
      0,
      object("a"),
    );
    expect(toggledMode(domain, draft, 0)).toEqual([]);
  });
});

describe("an attack cost", () => {
  const domain: Domain<"attack-cost"> = {
    kind: "attack-cost",
    generic: "2",
    whitePhyrexian: "1",
  };
  test("pays the white symbol with mana and the rest from other colours first", () => {
    const reply = attackCostPayment(
      domain,
      [
        { color: "white", amount: 2 },
        { color: "red", amount: 1 },
      ],
      0,
    );
    expect(reply).toEqual({
      kind: "pay-attack-cost",
      lifeSymbols: "0",
      payment: {
        spend: [
          { color: "white", amount: "2" },
          { color: "red", amount: "1" },
        ],
      },
    });
    expect(accepted(reply)).toBe(true);
  });
  test("combat and ordinary payments use the same allocation and reject stale spends", () => {
    const pool = [{ color: "white", amount: 2 }, { color: "blue", amount: 2 }];
    expect(attackCostPayment(domain, pool, 0, { white: 2, blue: 1 })?.payment.spend)
      .toEqual([{ color: "white", amount: "2" }, { color: "blue", amount: "1" }]);
    expect(attackCostPayment(domain, pool, 0, { white: 1, blue: 2 })?.payment.spend)
      .toEqual([{ color: "white", amount: "1" }, { color: "blue", amount: "2" }]);
    expect(attackCostPayment(domain, pool, 0, { white: 1, black: 2 })).toBeNull();
    expect(attackCostPayment(domain, pool, 0, { white: 1.5, blue: 1.5 })).toBeNull();
    expect(attackCostPayment(domain, pool, 0.5)).toBeNull();
  });
  test("allows paying one of two Phyrexian symbols with life", () => {
    const reply = attackCostPayment({ ...domain, whitePhyrexian: "2" },
      [{ color: "white", amount: 1 }, { color: "red", amount: 2 }], 1);
    expect(reply?.lifeSymbols).toBe("1");
    expect(reply?.payment.spend).toEqual([
      { color: "white", amount: "1" }, { color: "red", amount: "2" },
    ]);
  });
  test("pays the white symbol with life when asked", () => {
    const reply = attackCostPayment(domain, [{ color: "red", amount: 2 }], 1);
    expect(reply?.lifeSymbols).toBe("1");
    expect(reply?.payment.spend).toEqual([{ color: "red", amount: "2" }]);
    expect(accepted(reply)).toBe(true);
  });
  test("is not offered when the pool cannot cover it", () => {
    expect(
      attackCostPayment(domain, [{ color: "red", amount: 2 }], 0),
    ).toBeNull();
    expect(
      attackCostPayment(domain, [{ color: "red", amount: 1 }], 1),
    ).toBeNull();
    expect(attackCostPayment(domain, [], 2)).toBeNull();
  });
});

describe("prompt-choice parity", () => {
  test("category labels include Tabletop Honor System and keep generic quiet", () => {
    expect(promptCategoryLabel("tabletop-honor-system")).toBe(
      "Tabletop Honor System",
    );
    expect(promptCategoryLabel("subgame")).toBe("Subgame");
    expect(promptCategoryLabel("physical-flip")).toBe("Physical Flip");
    expect(promptCategoryLabel("villainous-choice")).toBe("Villainous Choice");
    expect(promptCategoryLabel("generic")).toBeNull();
  });

  test("objects prompt passes allows()", () => {
    const prompt: PromptSubDomain<"objects"> = {
      kind: "objects",
      candidates: ["c1", "c2", "c3"],
      minimum: "1",
      maximum: "2",
      hidden: false,
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "search",
      prompt,
    };
    let chosen: string[] = [];
    expect(promptObjectsReady(prompt, chosen)).toBe(false);
    chosen = promptObjectsToggle(prompt, chosen, "c1");
    chosen = promptObjectsToggle(prompt, chosen, "c3");
    chosen = promptObjectsToggle(prompt, chosen, "c2");
    expect(chosen).toEqual(["c1", "c3"]);
    expect(promptObjectsReady(prompt, chosen)).toBe(true);
    expect(allowsChoice("prompt-choice", domain, promptObjectsReply(chosen))).toBe(
      true,
    );
  });

  test("players prompt sends seats and passes allows()", () => {
    const prompt: PromptSubDomain<"players"> = {
      kind: "players",
      seats: [VIEWER, OPPONENT],
      minimum: 1,
      maximum: 1,
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "vote",
      prompt,
    };
    const chosen = promptPlayersToggle(prompt, [], OPPONENT);
    expect(promptPlayersReady(prompt, chosen)).toBe(true);
    expect(allowsChoice("prompt-choice", domain, promptPlayersReply(chosen))).toBe(
      true,
    );
  });

  test("options prompt supports non-repeating and repeating options", () => {
    const singlePrompt: PromptSubDomain<"options"> = {
      kind: "options",
      options: [
        { handle: "opt-a", label: "Sacrifice a creature" },
        { handle: "opt-b", label: "Lose 3 life" },
      ],
      minimum: 1,
      maximum: 1,
      allowRepeat: false,
    };
    const single: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "villainous-choice",
      prompt: singlePrompt,
    };
    const picked = promptOptionsToggle(singlePrompt, [], "opt-b");
    expect(promptOptionsReady(singlePrompt, picked)).toBe(true);
    expect(allowsChoice("prompt-choice", single, promptOptionsReply(picked))).toBe(
      true,
    );

    const repeatPrompt: PromptSubDomain<"options"> = {
      kind: "options",
      options: [
        { handle: "m1", label: "Draw a card" },
        { handle: "m2", label: "Gain 2 life" },
      ],
      minimum: 2,
      maximum: 3,
      allowRepeat: true,
    };
    const repeat: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "modal",
      prompt: repeatPrompt,
    };
    let chosen: string[] = [];
    chosen = promptOptionsStep(repeatPrompt, chosen, "m1", 1);
    chosen = promptOptionsStep(repeatPrompt, chosen, "m1", 1);
    expect(promptOptionsReady(repeatPrompt, chosen)).toBe(true);
    expect(allowsChoice("prompt-choice", repeat, promptOptionsReply(chosen))).toBe(
      true,
    );
  });

  test("number prompt validates signed bounds and passes allows()", () => {
    const prompt: PromptSubDomain<"number"> = {
      kind: "number",
      minimum: "2",
      maximum: "5",
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "tribute",
      prompt,
    };
    expect(promptNumberReady(prompt, "1")).toBe(false);
    expect(promptNumberReady(prompt, "3")).toBe(true);
    expect(allowsChoice("prompt-choice", domain, promptNumberReply("3"))).toBe(
      true,
    );
    expect(parseRulesInteger("-4")).toBe(-4n);
    expect(parseRulesInteger("1.5")).toBeNull();
  });

  test("a filtered face-name prompt survives wire validation and submission", () => {
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "generic",
      prompt: {
        kind: "card-name", nonlandOnly: false, suggestedName: "Dryad",
        nameFilter: { required: ["Legendary", "Creature"], alternatives: [], excluded: [], manaValue: "2" },
      },
    };
    expect(allowsChoice("prompt-choice", domain, promptCardNameReply("Dryad"))).toBe(true);
  });

  test("suggested names and replies share the same UTF-8 byte limit", () => {
    for (const [name, valid] of [
      ["B".repeat(257), true], ["\u00e9".repeat(512), true],
      ["\u00e9".repeat(513), false], ["Bad\0Name", false],
    ] as const) {
      const domain = { kind: "card-name", nonlandOnly: false, suggestedName: name };
      expect(playerPromptDomainSchema.safeParse(domain).success).toBe(valid);
      expect(promptCardNameReady(name)).toBe(valid);
      expect(playerChoiceSchema.safeParse(promptCardNameReply(name)).success).toBe(valid);
    }
  });

  test("every offered distribute recipient can receive a positive allocation", () => {
    for (const total of [256, 257, PLAYER_ITEMS, PLAYER_ITEMS + 1]) {
      const candidates = Array.from({ length: total }, (_, i) => "ref" + i);
      const prompt: PromptSubDomain<"distribute"> = { kind: "distribute", candidates, total };
      const draft = Object.fromEntries(candidates.map((id) => [id, 1]));
      const allowed = total <= PLAYER_ITEMS;
      expect(playerPromptDomainSchema.safeParse(prompt).success).toBe(allowed);
      expect(promptDistributeReady(prompt, draft)).toBe(true);
      expect(playerChoiceSchema.safeParse(promptDistributeReply(prompt, draft)).success).toBe(allowed);
    }
  });

  test("card-name prompt passes allows()", () => {
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "generic",
      prompt: { kind: "card-name", nonlandOnly: true },
    };
    expect(promptCardNameReady("   ")).toBe(false);
    expect(promptCardNameReady("Lightning Bolt")).toBe(true);
    expect(
      allowsChoice(
        "prompt-choice",
        domain,
        promptCardNameReply("  Lightning Bolt  "),
      ),
    ).toBe(true);
  });

  test("text prompt with tabletop-honor-system passes allows()", () => {
    const prompt: PromptSubDomain<"text"> = {
      kind: "text",
      prompt: "High-five an opponent and report the result.",
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "tabletop-honor-system",
      prompt,
    };
    expect(promptTextReady(prompt, "")).toBe(false);
    expect(promptTextReady(prompt, "High-fived!")).toBe(true);
    expect(
      allowsChoice("prompt-choice", domain, promptTextReply("High-fived!")),
    ).toBe(true);
  });

  test("artist and artist-excluding validate case-insensitively and pass allows()", () => {
    const artistDomain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "tabletop-honor-system",
      prompt: { kind: "artist" },
    };
    expect(
      allowsChoice(
        "prompt-choice",
        artistDomain,
        promptTextReply("Rebecca Guay"),
      ),
    ).toBe(true);

    const excludedPrompt: PromptSubDomain<"artist-excluding"> = {
      kind: "artist-excluding",
      excluded: "Mark Poole",
    };
    const excludedDomain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "tabletop-honor-system",
      prompt: excludedPrompt,
    };
    expect(promptTextReady(excludedPrompt, "mark poole")).toBe(false);
    expect(promptTextReady(excludedPrompt, "  MARK POOLE ")).toBe(false);
    expect(promptTextReady(excludedPrompt, "Seb McKinnon")).toBe(true);
    expect(
      allowsChoice(
        "prompt-choice",
        excludedDomain,
        promptTextReply("Seb McKinnon"),
      ),
    ).toBe(true);
  });

  test("partition prompt assigns every candidate into piles and passes allows()", () => {
    const prompt: PromptSubDomain<"partition"> = {
      kind: "partition",
      candidates: ["a", "b", "c", "d"],
      pileCount: 2,
      minPerPile: 1,
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "pile-split",
      prompt,
    };
    let draft = initialPromptPartitionDraft(prompt);
    expect(promptPartitionReady(prompt, draft)).toBe(true);
    draft = promptPartitionAssign(prompt, draft, "a", 1);
    draft = promptPartitionAssign(prompt, draft, "c", 1);
    expect(promptPartitionReady(prompt, draft)).toBe(false);
    draft = promptPartitionAssign(prompt, draft, "a", 0);
    expect(promptPartitionReady(prompt, draft)).toBe(true);
    expect(
      allowsChoice(
        "prompt-choice",
        domain,
        promptPartitionReply(prompt, draft),
      ),
    ).toBe(true);
  });

  test("distribute prompt allocates exact total and passes allows()", () => {
    const prompt: PromptSubDomain<"distribute"> = {
      kind: "distribute",
      candidates: ["a", "b"],
      total: 3,
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "generic",
      prompt,
    };
    let draft = {};
    draft = promptDistributeStep(prompt, draft, "a", 1);
    draft = promptDistributeStep(prompt, draft, "a", 1);
    draft = promptDistributeStep(prompt, draft, "b", 1);
    expect(promptDistributeLeft(prompt, draft)).toBe(0);
    expect(promptDistributeReady(prompt, draft)).toBe(true);
    expect(
      allowsChoice(
        "prompt-choice",
        domain,
        promptDistributeReply(prompt, draft),
      ),
    ).toBe(true);
  });
});

describe("distribution domain", () => {
  const domain: Domain<"distribution"> = {
    kind: "distribution",
    targets: [object("a"), object("b")],
    required: "4",
    minimumPerTarget: "2",
  };
  test("respects minimumPerTarget and total, passing allows()", () => {
    let draft: DistributionDraft = {};
    draft = distributionStep(domain, draft, object("a"), 1);
    expect(distributionLeft(domain, draft)).toBe(2);
    draft = distributionStep(domain, draft, object("b"), 1);
    expect(distributionLeft(domain, draft)).toBe(0);
    expect(distributionReady(domain, draft)).toBe(true);
    const reply = distributionReply(domain, draft);
    expect(allowsChoice("distribution", domain, reply)).toBe(true);
    expect(reply.allocations).toEqual([
      { target: object("a"), amount: "2" },
      { target: object("b"), amount: "2" },
    ]);
  });
});

describe("payment domain", () => {
  test("a fixed payment uses only unrestricted mana and only shows genuine allocation choices", () => {
    const price: Domain<"payment"> = {
      kind: "payment", total: "2", allowDecline: true, minimumSpend: [],
      maximumSpend: [{ color: "black", amount: "2" }, { color: "colourless", amount: "2" }],
    };
    const produced = [{ color: "black" as const, amount: "2" }];
    const blocked = resolutionPool(produced, [{ color: "black", amount: "2" }]);
    const unavailable = availablePayment(price, blocked);
    expect(paymentReady(unavailable.limited, initialPaymentDraft(unavailable.limited))).toBe(false);
    const funded = availablePayment(price, [...blocked, { color: "colourless", amount: 2 }]);
    expect(funded.rows).toHaveLength(0);
    expect(paymentReply(initialPaymentDraft(funded.limited)).payment.spend)
      .toEqual([{ color: "colourless", amount: "2" }]);
    const choice = availablePayment(price, [...resolutionPool(produced), { color: "colourless", amount: 1 }]);
    expect(choice.rows.map(row => row.color)).toEqual(["black", "colourless"]);
    expect(availablePayment({ ...price, upTo: true }, resolutionPool(produced)).rows).toHaveLength(1);
  });

  test("a missing color is reserved without counting an unmade payment", () => {
    const domain: Domain<"payment"> = {
      kind: "payment", total: "2", allowDecline: true,
      minimumSpend: [{ color: "red", amount: "1" }],
      maximumSpend: [{ color: "blue", amount: "3" }, { color: "red", amount: "0" }],
    };
    const draft = initialPaymentDraft(domain);
    expect(draft).toEqual({ blue: 1, red: 0 });
    expect(paymentReady(domain, draft)).toBe(false);
  });
  test("auto-fills generic mana up to total and supports stepping within bounds", () => {
    const domain: Domain<"payment"> = {
      kind: "payment",
      minimumSpend: [{ color: "blue", amount: "1" }],
      maximumSpend: [
        { color: "blue", amount: "2" },
        { color: "red", amount: "2" },
      ],
      total: "3",
      allowDecline: true,
    };
    let draft = initialPaymentDraft(domain);
    expect(paymentReady(domain, draft)).toBe(true);
    expect(allowsChoice("resolution-payment", domain, paymentReply(draft))).toBe(
      true,
    );
    draft = paymentStep(domain, draft, "blue", -1);
    draft = paymentStep(domain, draft, "red", 1);
    expect(paymentReady(domain, draft)).toBe(true);
    expect(allowsChoice("resolution-payment", domain, paymentReply(draft))).toBe(
      true,
    );
  });

  test("upTo payment accepts partial spend and passes allows()", () => {
    const domain: Domain<"payment"> = {
      kind: "payment",
      minimumSpend: [],
      maximumSpend: [{ color: "white", amount: "4" }],
      total: "3",
      allowDecline: false,
      upTo: true,
    };
    let draft = initialPaymentDraft(domain);
    draft = paymentStep(domain, draft, "white", 1);
    draft = paymentStep(domain, draft, "white", 1);
    expect(paymentReady(domain, draft)).toBe(true);
    expect(allowsChoice("resolution-payment", domain, paymentReply(draft))).toBe(
      true,
    );
  });
});

describe("library-search domain", () => {
  test("multi-card batch search selects up to maximum and passes allows()", () => {
    const domain: Domain<"library-search"> = {
      kind: "library-search",
      mode: "hand-batch",
      maximum: 2,
      inspected: ["Forest", "Plains", "Mountain"],
      eligible: [
        { handle: "c1", label: "Forest" },
        { handle: "c2", label: "Plains" },
        { handle: "c3", label: "Mountain" },
      ],
    };
    expect(librarySearchMax(domain)).toBe(2);
    let draft = initialLibrarySearchDraft(domain);
    draft = librarySearchToggle(domain, draft, "c1");
    draft = librarySearchToggle(domain, draft, "c2");
    draft = librarySearchToggle(domain, draft, "c3");
    expect(draft.selected).toEqual(["c1", "c2"]);
    expect(librarySearchReady(domain, draft)).toBe(true);
    expect(
      allowsChoice(
        "library-search",
        domain,
        librarySearchReply(domain, draft),
        "responding-seat",
      ),
    ).toBe(true);
  });

  test("hand-graveyard mode emits search-hand-graveyard and passes allows()", () => {
    const domain: Domain<"library-search"> = {
      kind: "library-search",
      mode: "hand-graveyard",
      inspected: ["Card A", "Card B"],
      eligible: [
        { handle: "c1", label: "Card A" },
        { handle: "c2", label: "Card B" },
      ],
    };
    let draft = initialLibrarySearchDraft(domain);
    expect(librarySearchReady(domain, draft)).toBe(false);
    draft = librarySearchSetHandGraveyard(domain, draft, "hand", "c1");
    draft = librarySearchSetHandGraveyard(domain, draft, "graveyard", "c2");
    expect(librarySearchReady(domain, draft)).toBe(true);
    const reply = librarySearchReply(domain, draft);
    expect(reply).toEqual({
      kind: "search-hand-graveyard",
      hand: "c1",
      graveyard: "c2",
    });
    expect(
      allowsChoice("library-search", domain, reply, "responding-seat"),
    ).toBe(true);
  });

  test("battlefield-or-hand mode emits search-to-destination and passes allows()", () => {
    const domain: Domain<"library-search"> = {
      kind: "library-search",
      mode: "battlefield-or-hand",
      inspected: ["Forest"],
      eligible: [{ handle: "c1", label: "Forest" }],
    };
    let draft = initialLibrarySearchDraft(domain);
    expect(
      allowsChoice(
        "library-search",
        domain,
        librarySearchReply(domain, draft),
        "responding-seat",
      ),
    ).toBe(true);
    draft = librarySearchToggle(domain, draft, "c1");
    const reply = librarySearchReply(domain, draft);
    expect(reply).toEqual({
      kind: "search-to-destination",
      object: "c1",
      battlefield: true,
    });
    expect(
      allowsChoice("library-search", domain, reply, "responding-seat"),
    ).toBe(true);
  });

  test("entryColorOffers and entryRevealOffers emit matching variants and pass allows()", () => {
    const colorDomain: Domain<"library-search"> = {
      kind: "library-search",
      mode: "single",
      inspected: ["Thriving Grove"],
      eligible: [{ handle: "c1", label: "Thriving Grove" }],
      entryColorOffers: [{ object: "c1", colors: ["blue", "red"] }],
    };
    let colorDraft = initialLibrarySearchDraft(colorDomain);
    colorDraft = librarySearchToggle(colorDomain, colorDraft, "c1");
    const colorReply = librarySearchReply(colorDomain, colorDraft);
    expect(colorReply.kind).toBe("search-with-entry-colors");
    expect(
      allowsChoice("library-search", colorDomain, colorReply, "responding-seat"),
    ).toBe(true);

    const revealDomain: Domain<"library-search"> = {
      kind: "library-search",
      mode: "single",
      inspected: ["Choked Estuary"],
      eligible: [{ handle: "c1", label: "Choked Estuary" }],
      entryColorOffers: [{ object: "c1", colors: ["black"] }],
      entryRevealOffers: [{ object: "c1", cards: ["swamp-1"] }],
    };
    let revealDraft = initialLibrarySearchDraft(revealDomain);
    revealDraft = librarySearchToggle(revealDomain, revealDraft, "c1");
    revealDraft = {
      ...revealDraft,
      reveals: { ...revealDraft.reveals, c1: "swamp-1" },
    };
    const revealReply = librarySearchReply(revealDomain, revealDraft);
    expect(revealReply.kind).toBe("search-with-entry-choices");
    expect(
      allowsChoice(
        "library-search",
        revealDomain,
        revealReply,
        "responding-seat",
      ),
    ).toBe(true);
  });
});

describe("phase 4 wire parity: prompt-choice targets and library-top scry/surveil", () => {
  test("prompt-choice targets toggles, validates bounds, and passes allows()", () => {
    const t1: PlayerTarget = object("obj:a");
    const t2: PlayerTarget = {
      kind: "seat",
      seatId: "00000000-0000-4000-8000-000000000001",
    };
    const prompt: Extract<
      Domain<"prompt-choice">["prompt"],
      { kind: "targets" }
    > = {
      kind: "targets",
      candidates: [t1, t2],
      minimum: "1",
      maximum: "2",
    };
    const domain: Domain<"prompt-choice"> = {
      kind: "prompt-choice",
      category: "generic",
      prompt,
    };
    let chosen: PlayerTarget[] = [];
    expect(promptTargetsReady(prompt, chosen)).toBe(false);
    chosen = promptTargetsToggle(prompt, chosen, t1);
    expect(promptTargetsReady(prompt, chosen)).toBe(true);
    chosen = promptTargetsToggle(prompt, chosen, t2);
    expect(chosen).toHaveLength(2);
    const reply = promptTargetsReply(chosen);
    expect(playerChoiceSchema.safeParse(reply).success).toBe(true);
    expect(allowsChoice("prompt-choice", domain, reply)).toBe(true);
  });

  test("library-top scry and surveil parse and pass allows()", () => {
    const domain: Domain<"library-top"> = {
      kind: "library-top",
      inspected: [
        { handle: "c1", label: "Island" },
        { handle: "c2", label: "Lightning Bolt" },
      ],
    };
    const scryReply: PlayerChoice = {
      kind: "scry",
      top: ["c2"],
      bottom: ["c1"],
    };
    const surveilReply: PlayerChoice = {
      kind: "surveil",
      top: ["c1"],
      graveyard: ["c2"],
    };
    expect(playerChoiceSchema.safeParse(scryReply).success).toBe(true);
    expect(playerChoiceSchema.safeParse(surveilReply).success).toBe(true);
    expect(allowsChoice("scry", domain, scryReply)).toBe(true);
    expect(allowsChoice("surveil", domain, surveilReply)).toBe(true);
    // Reject overlapping handles across scry/surveil partitions at schema parse time.
    expect(
      playerChoiceSchema.safeParse({
        kind: "scry",
        top: ["c1"],
        bottom: ["c1"],
      }).success,
    ).toBe(false);
  });

  test("target-list with targetSlots and secondaryTargets passes structural wire validation", () => {
    const t1: PlayerTarget = object("obj:a");
    const t2: PlayerTarget = object("obj:b");
    const slotted: Domain<"target-list"> = {
      kind: "target-list",
      targets: [],
      minimum: "1",
      maximum: "2",
      targetSlots: [
        { slotIndex: 0, minimum: 1, maximum: 1, targets: [t1] },
        { slotIndex: 1, minimum: 0, maximum: 1, targets: [t2] },
      ],
    };
    expect(
      allowsChoice("trigger-target", slotted, {
        kind: "target-list",
        targets: [],
        slotTargets: [[t1], [t2]],
      }),
    ).toBe(true);

    const secondary: Domain<"target-list"> = {
      kind: "target-list",
      targets: [t1],
      minimum: "1",
      maximum: "2",
      secondaryTargets: [{ primary: t1, targets: [t2] }],
    };
    expect(
      allowsChoice("trigger-target", secondary, {
        kind: "target-list",
        targets: [t1, t2],
      }),
    ).toBe(true);
  });

  test("combatManaQuote forwards manaSpend and payment domain builds clean replies", () => {
    const annexDomain: Domain<"attack-cost"> = {
      kind: "attack-cost",
      generic: "0",
      whitePhyrexian: "1",
      manaSpend: { anyColor: false },
    };
    const quote = combatManaQuote(annexDomain, [{ color: "green", amount: 1 }], 0)!;
    expect(quote.manaSpend).toEqual({ anyColor: false });
    expect(attackCostPayment(annexDomain, [{ color: "green", amount: 1 }], 0)).toEqual({
      kind: "pay-attack-cost",
      lifeSymbols: "0",
      payment: { spend: [{ color: "green", amount: "1" }] },
    });
  });
});
