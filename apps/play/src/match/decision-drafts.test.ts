import { resolutionStages, resolutionTargets } from "./resolution-cast";
import { targetListView, toggleTargetRow } from "./target-list";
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
  castFacePayment,
  castFacePrice,
  castFaceReady,
  castFaceReply,
  counterLeft,
  counterReply,
  counterStep,
  distributionLeft,
  distributionReady,
  distributionReply,
  distributionStep,
  initialCastDraft,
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
  type CastFaceDomain,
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

describe("cast-on-resolution domains", () => {
  test("impulse-cast with target and X passes allows()", () => {
    const domain: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp-1",
      targetRequired: true,
      targets: [object("t1"), object("t2")],
      generic: "1",
      required: [{ color: "red", amount: "1" }],
      allowsX: true,
    };
    let draft = initialCastDraft(domain);
    expect(castFaceReady(domain, draft)).toBe(false);
    draft = { ...draft, target: object("t1"), chosenX: "3" };
    expect(castFaceReady(domain, draft)).toBe(true);
    const reply = castFaceReply(domain, draft, [
      { color: "red", amount: 1 },
      { color: "blue", amount: 1 },
    ]);
    expect(allowsChoice("optional-effect", domain, reply)).toBe(true);
    expect(allowsChoice("optional-effect", domain, { kind: "decline" })).toBe(
      true,
    );
  });

  test("impulse-cast supports repeating modes and hybridSymbols", () => {
    const domain: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp-hyb",
      targetRequired: false,
      targets: [],
      generic: "0",
      required: [],
      hybridSymbols: [
        { first: "white", alternateColor: "blue" },
        { first: "red", alternateColor: null },
      ],
      modes: {
        minimum: 2,
        maximum: 2,
        allowRepeat: true,
        modes: [
          {
            index: 0,
            targetRequired: true,
            targets: [object("t1"), object("t2")],
          },
        ],
      },
    };
    const draft = {
      ...initialCastDraft(domain),
      hybridChoices: ["second", "first"] as ("first" | "second")[],
      modes: [
        { mode: 0, targets: [object("t1")] },
        { mode: 0, targets: [object("t2")] },
      ],
    };
    expect(castFaceReady(domain, draft)).toBe(true);
    const reply = castFaceReply(domain, draft, []);
    expect(allowsChoice("optional-effect", domain, reply)).toBe(true);
  });

  test("Street Spasm overload pays twice the chosen X", () => {
    const face: Domain<"impulse-cast"> = {
      kind: "impulse-cast", spell: "spell", targetRequired: true, targets: [],
      allowsX: true, xManaSymbols: 1, generic: "0", required: [{ color: "red", amount: "1" }],
      allowsAlternative: true, alternativeTargetless: true,
      alternativePrice: { generic: "0", required: [{ color: "red", amount: "2" }], xManaSymbols: 2 },
    };
    const draft = { ...initialCastDraft(face), chosenX: "2" };
    expect(castFacePrice(face, draft)).toEqual({ generic: 2, required: [["red", 1]] });
    draft.useAlternative = true;
    const reply = castFaceReply(face, draft, [{ color: "red", amount: 6 }]);
    expect(reply).toMatchObject({ payment: { spend: [{ color: "red", amount: "6" }] } });
    expect(allowsChoice("optional-effect", face, reply)).toBe(true);
  });

  test("optional casts replace hybrid pips and only pay mana X symbols", () => {
    const face: Domain<"impulse-cast"> = {
      kind: "impulse-cast", spell: "spell", targetRequired: false, targets: [],
      allowsX: true, xManaSymbols: 2, generic: "0", required: [{ color: "white", amount: "1" }],
      hybridSymbols: [{ first: "white", alternateColor: "blue", phyrexian: true }],
    };
    const draft = { ...initialCastDraft(face), chosenX: "2" };
    expect(castFacePrice(face, draft)).toEqual({ generic: 4, required: [["white", 1]] });
    draft.hybridChoices[0] = "second";
    const reply = castFaceReply(face, draft, [{ color: "blue", amount: 5 }]);
    expect(reply).toMatchObject({ payment: { spend: [{ color: "blue", amount: "5" }] } });
    expect(allowsChoice("optional-effect", face, reply)).toBe(true);
    const lifeX = { ...face, xManaSymbols: 0 };
    draft.hybridChoices[0] = "third";
    expect(castFacePrice(lifeX, draft)).toBeNull();
    expect(allowsChoice("optional-effect", lifeX, castFaceReply(lifeX, draft, []))).toBe(true);
    draft.hybridChoices[0] = "second";
    const alternate = { first: "white", alternateColor: null } as const;
    expect(castFacePrice({ ...lifeX, hybridSymbols: [alternate] }, draft))
      .toEqual({ generic: 2, required: [] });
    expect(castFacePrice({ ...lifeX, hybridSymbols: [{ ...alternate, secondIsLife: true }] }, draft))
      .toBeNull();
    expect(castFacePrice({ kind: "madness-cast", spell: "spell", targetRequired: false,
      targets: [], generic: "1", required: [], allowsX: true, xManaSymbols: 0 }, draft))
      .toEqual({ generic: 1, required: [] });
  });

  test("a free cast omits previously selected mana activations", () => {
    const face: Domain<"impulse-cast"> = {
      kind: "impulse-cast", spell: "spell", targetRequired: false, targets: [],
      allowsX: true, generic: "0", required: [],
    };
    const reply = castFaceReply(face, { ...initialCastDraft(face), chosenX: "0" }, [], undefined, [{
      source: "land", ability: "tap", output: { produces: [{ color: "blue", amount: "1" }] },
    }]);
    expect(reply).not.toHaveProperty("manaAbilities");
    expect(reply).toMatchObject({ payment: null, chosenX: "0" });
  });

  test("Madness pays with a color choice in the same reply as the spell", () => {
    const face: Domain<"madness-cast"> = {
      kind: "madness-cast", spell: "spell", targetRequired: false, targets: [],
      generic: "0", required: [{ color: "green", amount: "1" }],
    };
    const reply = castFaceReply(face, initialCastDraft(face), [], undefined, [{
      source: "land", ability: "tap", output: {
        chosenColor: "green", produces: [{ color: "green", amount: "1" }],
      },
    }]);
    expect(reply).toMatchObject({
      kind: "madness-cast",
      payment: { spend: [{ color: "green", amount: "1" }] },
      manaAbilities: [{ source: "land", ability: "tap", color: "green" }],
    });
    expect(allowsChoice("optional-effect", face, reply)).toBe(true);
  });

  test("special casts retain required divided targets and an empty optional slot", () => {
    const a = object("first");
    const b = object("second");
    const slots = [
      { slotIndex: 0, minimum: 1, maximum: 2, targets: [a, b], divisionTotal: 3 },
      { slotIndex: 1, minimum: 0, maximum: 1, targets: [a] },
    ];
    for (const kind of ["suspended-cast", "rebound-cast", "cascade-cast", "madness-cast"] as const) {
      const base = { spell: "spell", targetRequired: false, targets: [], targetSlots: slots };
      const face: CastFaceDomain = kind === "madness-cast"
        ? { ...base, kind, generic: "0", required: [] } : { ...base, kind };
      const draft = initialCastDraft(face);
      expect(draft.slotTargets).toEqual([[], []]);
      expect(castFaceReady(face, draft)).toBeFalse();
      const picker = resolutionTargets(face, draft)!;
      const picked = picker.update([[a, b], []], [1, 2]);
      expect(castFaceReady(face, picked)).toBeTrue();
      const reply = castFaceReply(face, picked, []);
      expect(reply).toMatchObject({ target: null, slotTargets: [[a, b], []], targetDivision: [1, 2] });
      expect(allowsChoice("optional-effect", face, reply)).toBeTrue();
    }
  });

  test("madness-cast, suspended-cast, rebound-cast, cascade-cast pass allows()", () => {
    const madness: Domain<"madness-cast"> = {
      kind: "madness-cast",
      spell: "sp-m",
      targetRequired: false,
      targets: [],
      generic: "0",
      required: [{ color: "black", amount: "1" }],
    };
    expect(
      allowsChoice(
        "optional-effect",
        madness,
        castFaceReply(madness, initialCastDraft(madness), [
          { color: "black", amount: 1 },
        ]),
      ),
    ).toBe(true);

    const suspended: CastFaceDomain = {
      kind: "suspended-cast",
      spell: "sp-s",
      targetRequired: false,
      targets: [],
    };
    const suspendedReply = castFaceReply(
      suspended,
      initialCastDraft(suspended),
      [],
    );
    expect(suspendedReply.kind).toBe("suspend-cast");
    expect(allowsChoice("optional-effect", suspended, suspendedReply)).toBe(
      true,
    );

    const rebound: CastFaceDomain = {
      kind: "rebound-cast",
      spell: "sp-r",
      targetRequired: true,
      targets: [object("t1")],
    };
    expect(
      allowsChoice(
        "optional-effect",
        rebound,
        castFaceReply(
          rebound,
          { ...initialCastDraft(rebound), target: object("t1") },
          [],
        ),
      ),
    ).toBe(true);

    const cascade: CastFaceDomain = {
      kind: "cascade-cast",
      spell: "sp-c",
      targetRequired: false,
      targets: [],
    };
    expect(
      allowsChoice(
        "optional-effect",
        cascade,
        castFaceReply(cascade, initialCastDraft(cascade), []),
      ),
    ).toBe(true);

    const impulse: CastFaceDomain = {
      kind: "impulse-cast",
      spell: "sp-i",
      generic: "1",
      required: [],
      allowsX: false,
      targetRequired: false,
      targets: [],
    };
    const impulseReply = castFaceReply(
      impulse,
      initialCastDraft(impulse),
      [
        { color: "red", amount: 1 },
        { color: "green", amount: 1 },
      ],
      undefined,
      [],
      [{ color: "red", amount: 1 }],
    );
    expect(impulseReply).toMatchObject({
      kind: "impulse-cast",
      payment: { spend: [{ color: "green", amount: "1" }] },
    });

    const entwineDomain: CastFaceDomain = {
      kind: "impulse-cast",
      spell: "sp-entwine",
      generic: "0",
      required: [],
      allowsX: false,
      targetRequired: false,
      targets: [],
      modes: {
        entwineIndex: 2,
        entwinePrice: { generic: "2", required: [] },
        minimum: 1,
        maximum: 1,
        allowRepeat: false,
        modes: [
          { index: 0, targetRequired: true, targets: [object("t1")] },
          { index: 1, targetRequired: false, targets: [] },
        ],
      },
    };
    const plainDraft = {
      ...initialCastDraft(entwineDomain),
      modes: [{ mode: 1, targets: [] }],
    };
    expect(castFacePrice(entwineDomain, plainDraft)).toBeNull();
    const partialEntwine = {
      ...initialCastDraft(entwineDomain),
      entwine: true,
      modes: [{ mode: 0, targets: [object("t1")] }],
    };
    expect(castFaceReady(entwineDomain, partialEntwine)).toBe(false);
    const fullEntwine = {
      ...initialCastDraft(entwineDomain),
      entwine: true,
      modes: [
        { mode: 0, targets: [object("t1")] },
        { mode: 1, targets: [] },
      ],
    };
    expect(castFaceReady(entwineDomain, fullEntwine)).toBe(true);
    expect(resolutionStages(entwineDomain, fullEntwine)).toContain("payment");
    expect(castFacePrice(entwineDomain, fullEntwine)).toEqual({
      generic: 2,
      required: [],
    });
    expect(
      castFacePayment(
        entwineDomain,
        [{ color: "green", amount: 1 }],
        false,
        fullEntwine,
      ),
    ).toBeNull();
    const entwineReply = castFaceReply(entwineDomain, fullEntwine, [
      { color: "green", amount: 2 },
    ]);
    expect(entwineReply).toMatchObject({
      kind: "impulse-cast",
      additional: [{ index: 2, times: "1" }],
      payment: { spend: [{ color: "green", amount: "2" }] },
      modes: [
        { mode: 0, target: object("t1") },
        { mode: 1, target: null },
      ],
    });
    expect(allowsChoice("optional-effect", entwineDomain, entwineReply)).toBe(
      true,
    );

    const paidEntwineDomain: CastFaceDomain = {
      ...entwineDomain,
      generic: "1",
      required: [{ color: "white", amount: "1" }],
      modes: {
        ...entwineDomain.modes!,
        entwinePrice: {
          generic: "1",
          required: [{ color: "white", amount: "1" }],
        },
      },
    };
    expect(castFacePrice(paidEntwineDomain, fullEntwine)).toEqual({
      generic: 2,
      required: [["white", 2]],
    });
    expect(
      castFacePayment(
        paidEntwineDomain,
        [
          { color: "white", amount: 2 },
          { color: "green", amount: 2 },
        ],
        false,
        fullEntwine,
      ),
    ).toEqual({
      spend: [
        { color: "white", amount: "2" },
        { color: "green", amount: "2" },
      ],
    });
  });

  test("split-cast and adventure-cast pass allows() for both faces and decline", () => {
    const split: Domain<"split-cast"> = {
      kind: "split-cast",
      left: {
        kind: "cascade-cast",
        spell: "sp-split",
        targetRequired: false,
        targets: [],
      },
      right: {
        kind: "cascade-cast",
        spell: "sp-split",
        targetRequired: true,
        targets: [object("t1")],
      },
    };
    expect(
      allowsChoice(
        "optional-effect",
        split,
        castFaceReply(split.left!, initialCastDraft(split.left!), [], {
          face: "split-left",
        }),
      ),
    ).toBe(true);
    expect(
      allowsChoice(
        "optional-effect",
        split,
        castFaceReply(
          split.right,
          { ...initialCastDraft(split.right), target: object("t1") },
          [],
          { face: "split-right" },
        ),
      ),
    ).toBe(true);

    const adventure: Domain<"adventure-cast"> = {
      kind: "adventure-cast",
      normal: {
        kind: "impulse-cast",
        spell: "sp-adv",
        targetRequired: false,
        targets: [],
        generic: "2",
        required: [],
      },
      adventure: {
        kind: "impulse-cast",
        spell: "sp-adv",
        targetRequired: true,
        targets: [object("t1")],
        generic: "1",
        required: [{ color: "green", amount: "1" }],
      },
    };
    expect(
      allowsChoice(
        "optional-effect",
        adventure,
        castFaceReply(adventure.normal!, initialCastDraft(adventure.normal!), [
          { color: "green", amount: 2 },
        ]),
      ),
    ).toBe(true);
    expect(
      allowsChoice(
        "optional-effect",
        adventure,
        castFaceReply(
          adventure.adventure,
          { ...initialCastDraft(adventure.adventure), target: object("t1") },
          [{ color: "green", amount: 2 }],
          { adventure: true },
        ),
      ),
    ).toBe(true);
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

  test("target-list with targetSlots and secondaryTargets enforces Rust parity", () => {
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
    expect(
      allowsChoice("trigger-target", slotted, {
        kind: "target-list",
        targets: [t1],
        slotTargets: [[t1], []],
      }),
    ).toBe(false);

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
    expect(
      allowsChoice("trigger-target", secondary, {
        kind: "target-list",
        targets: [t2, t1],
      }),
    ).toBe(false);
  });

  test("a cast with no selectable targets still answers every optional slot", () => {
    const face: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:1",
      generic: "0",
      required: [],
      targetRequired: false,
      targets: [],
      targetSlots: [{ slotIndex: 0, minimum: 0, maximum: 0, targets: [] }],
    };
    const draft = initialCastDraft(face);
    expect(resolutionTargets(face, draft)).toBeNull();
    expect(castFaceReady(face, draft)).toBeTrue();
    const reply = castFaceReply(face, draft, []);
    expect(reply).toMatchObject({ slotTargets: [[]] });
    expect(allowsChoice("optional-effect", face, reply)).toBeTrue();
  });

  test("one picker preserves divided permanent targets and empty optional rows", () => {
    const targets = [object("obj:a"), object("obj:b")];
    const base = { kind: "impulse-cast", spell: "sp:1", generic: "0",
      targetRequired: false, targets: [], required: [] } satisfies Domain<"impulse-cast">;
    const permanentTargets = { minimum: 1, maximum: 2, divisionTotal: 3, targets };
    const face = { ...base, permanentTargets };
    const picker = resolutionTargets(face, initialCastDraft(face))!;
    const chosen = picker.update([targets], [1, 2]);
    expect(castFaceReady(face, { ...chosen, targetDivision: [] })).toBeFalse();
    expect(castFaceReady(face, chosen)).toBeTrue();
    const reply = castFaceReply(face, chosen, []);
    expect(reply).toMatchObject({ permanentTargets: targets, targetDivision: [1, 2] });
    expect(allowsChoice("optional-effect", face, reply)).toBeTrue();
    const slots = { ...base, targetSlots: [
      { slotIndex: 0, minimum: 0, maximum: 1, targets }, { slotIndex: 1, ...permanentTargets },
    ] };
    const picked = resolutionTargets(slots, initialCastDraft(slots))!.update([[], targets], [1, 2]);
    expect(castFaceReady(slots, picked)).toBeTrue();
    expect(allowsChoice("optional-effect", slots, castFaceReply(slots, picked, []))).toBeTrue();
  });

  test("impulse-cast enforces targetSlots, targetDivision, and phyrexian third-side parity", () => {
    const t1: PlayerTarget = object("obj:a");
    const t2: PlayerTarget = object("obj:b");
    const domain: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:1",
      targetRequired: false,
      targets: [],
      generic: "1",
      required: [],
      hybridSymbols: [
        { first: "white", alternateColor: "blue", phyrexian: true },
        { first: "red", alternateColor: "green" },
      ],
      targetSlots: [
        {
          slotIndex: 0,
          minimum: 1,
          maximum: 2,
          targets: [t1, t2],
          divisionTotal: 3,
        },
      ],
    };
    expect(
      allowsChoice("optional-effect", domain, {
        kind: "impulse-cast",
        target: null,
        payment: null,
        hybridChoices: ["third", "second"],
        slotTargets: [[t1, t2]],
        targetDivision: [2, 1],
      }),
    ).toBe(true);
    const initial = initialCastDraft(domain);
    expect(castFaceReady(domain, initial)).toBeFalse();
    const picker = resolutionTargets(domain, initial)!;
    const first = toggleTargetRow(picker.domain, picker.selection, 0, t1);
    const second = toggleTargetRow(picker.domain, first, 0, t2);
    const view = targetListView(picker.domain, second);
    const draft = picker.update(view.chosen, view.shares);
    expect(castFaceReady(domain, draft)).toBeTrue();
    expect(castFaceReady(domain, { ...draft, targetDivision: [0, 3] })).toBeFalse();
    const generated = castFaceReply(domain, draft, []);
    expect(generated).toMatchObject({ slotTargets: [[t1, t2]], targetDivision: [2, 1] });
    expect(allowsChoice("optional-effect", domain, generated)).toBeTrue();
    // Non-phyrexian second symbol cannot choose "third".
    expect(
      allowsChoice("optional-effect", domain, {
        kind: "impulse-cast",
        target: null,
        payment: null,
        hybridChoices: ["third", "third"],
        slotTargets: [[t1, t2]],
        targetDivision: [2, 1],
      }),
    ).toBe(false);
    // Division must sum to divisionTotal (3) and contain no zeros.
    expect(
      allowsChoice("optional-effect", domain, {
        kind: "impulse-cast",
        target: null,
        payment: null,
        slotTargets: [[t1, t2]],
        targetDivision: [3, 0],
      }),
    ).toBe(false);
  });

  test("build112 castFacePayment and CastRecovery payment rail honor ManaSpendPolicy (anyColor + colorlessOnly)", () => {
    const dawnPolicy = {
      conversions: [
        { from: ["white" as const] },
        { from: ["blue" as const, "black" as const, "red" as const, "green" as const], colorlessOnly: true },
      ],
    };

    // 1. Mid-resolution impulse-cast under SpendManaAsAnyColor pays {U} with {G}.
    const anyColorFace: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:opt",
      generic: "0",
      required: [{ color: "blue", amount: "1" }],
      targetRequired: false,
      targets: [],
      manaSpend: { anyColor: false },
    };
    expect(castFacePayment(anyColorFace, [{ color: "green", amount: 1 }], false)).toEqual({
      spend: [{ color: "green", amount: "1" }],
    });

    // 2. Mid-resolution impulse-cast under Celestial Dawn rejects {U} for {U}, picks {W} from mixed {U}+{W}, and uses {R} for {C}.
    const dawnBlueFace: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:opt",
      generic: "0",
      required: [{ color: "blue", amount: "1" }],
      targetRequired: false,
      targets: [],
      manaSpend: dawnPolicy,
    };
    expect(castFacePayment(dawnBlueFace, [{ color: "blue", amount: 1 }], false)).toBeNull();
    expect(
      castFacePayment(
        dawnBlueFace,
        [
          { color: "blue", amount: 1 },
          { color: "white", amount: 1 },
        ],
        false,
      ),
    ).toEqual({
      spend: [{ color: "white", amount: "1" }],
    });

    const dawnColorlessFace: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:wail",
      generic: "0",
      required: [{ color: "colourless", amount: "1" }],
      targetRequired: false,
      targets: [],
      manaSpend: dawnPolicy,
    };
    expect(castFacePayment(dawnColorlessFace, [{ color: "red", amount: 1 }], false)).toEqual({
      spend: [{ color: "red", amount: "1" }],
    });

    // 3. CastRecovery manual-mana payment rail under Sunglasses of Urza & Celestial Dawn.
    const sunglassesPayment: Domain<"payment"> = {
      kind: "payment",
      minimumSpend: [{ color: "red", amount: "1" }],
      maximumSpend: [{ color: "white", amount: "1" }],
      total: "1",
      allowDecline: true,
      manaSpend: { conversions: [{ from: ["white"], to: ["red"] }] },
    };
    const sunAvail = availablePayment(sunglassesPayment, [{ color: "white", amount: 1 }]);
    expect(sunAvail.shortColor).toBe(false);
    const sunDraft = initialPaymentDraft(sunAvail.limited);
    expect(paymentReady(sunAvail.limited, sunDraft)).toBe(true);
    expect(paymentReply(sunDraft)).toEqual({
      kind: "pay",
      payment: { spend: [{ color: "white", amount: "1" }] },
    });

    const dawnPayment: Domain<"payment"> = {
      kind: "payment",
      minimumSpend: [{ color: "blue", amount: "1" }],
      maximumSpend: [
        { color: "blue", amount: "1" },
        { color: "white", amount: "1" },
      ],
      total: "1",
      allowDecline: true,
      manaSpend: dawnPolicy,
    };
    expect(availablePayment(dawnPayment, [{ color: "blue", amount: 1 }]).shortColor).toBe(true);
    const dawnMixed = availablePayment(dawnPayment, [
      { color: "blue", amount: 1 },
      { color: "white", amount: 1 },
    ]);
    expect(dawnMixed.shortColor).toBe(false);
    const dawnDraft = initialPaymentDraft(dawnMixed.limited);
    expect(paymentReady(dawnMixed.limited, dawnDraft)).toBe(true);
    expect(paymentReply(dawnDraft)).toEqual({
      kind: "pay",
      payment: { spend: [{ color: "white", amount: "1" }] },
    });
    expect(paymentReady(dawnMixed.limited, { blue: 1 })).toBe(false);
    // Stepping down white and attempting blue leaves payment unready.
    const stepped = paymentStep(dawnMixed.limited, dawnDraft, "white", -1);
    expect(paymentReady(dawnMixed.limited, stepped)).toBe(false);
  });

  test("build113 combatManaQuote forwards manaSpend, castFacePrice honors genericOffset/minimumTotal, and castFacePayment solves non-transitive chains", () => {
    // 1. Norn's Annex {W/P} under Chromatic Orrery paid with {G}.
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

    // 2. castFacePrice under Ruby Medallion (-1), Trinisphere (min 3), and both combined on {X}{R}.
    const medallionFace: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:xr",
      allowsX: true,
      xManaSymbols: 1,
      generic: "0",
      genericOffset: "-1",
      required: [{ color: "red", amount: "1" }],
      targetRequired: false,
      targets: [],
    };
    expect(castFacePrice(medallionFace, { chosenX: "0", hybridChoices: [], useAlternative: false })).toEqual({
      generic: 0,
      required: [["red", 1]],
    });
    expect(castFacePrice(medallionFace, { chosenX: "2", hybridChoices: [], useAlternative: false })).toEqual({
      generic: 1,
      required: [["red", 1]],
    });

    const triniMedallionFace: Domain<"impulse-cast"> = {
      ...medallionFace,
      generic: "2",
      genericOffset: "-3",
      minimumTotal: "3",
    };
    expect(castFacePrice(triniMedallionFace, { chosenX: "0", hybridChoices: [], useAlternative: false })).toEqual({
      generic: 2,
      required: [["red", 1]],
    });
    expect(castFacePrice(triniMedallionFace, { chosenX: "2", hybridChoices: [], useAlternative: false })).toEqual({
      generic: 2,
      required: [["red", 1]],
    });
    expect(castFacePrice(triniMedallionFace, { chosenX: "4", hybridChoices: [], useAlternative: false })).toEqual({
      generic: 3,
      required: [["red", 1]],
    });

    // 3. Non-transitive chain W->R + R->U paying {R}{U} with {W:1, R:1}.
    const chainFace: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:ru",
      generic: "0",
      required: [
        { color: "red", amount: "1" },
        { color: "blue", amount: "1" },
      ],
      targetRequired: false,
      targets: [],
      manaSpend: {
        conversions: [
          { from: ["white"], to: ["red"] },
          { from: ["red"], to: ["blue"] },
        ],
      },
    };
    expect(
      castFacePayment(
        chainFace,
        [
          { color: "white", amount: 1 },
          { color: "red", amount: 1 },
        ],
        false,
      ),
    ).toEqual({
      spend: [
        { color: "white", amount: "1" },
        { color: "red", amount: "1" },
      ],
    });
  });

  test("build114 R8-R7-D1 Street Spasm Overload X honors alternativePrice.genericOffset and minimumTotal under Ruby Medallion and Trinisphere", () => {
    // Ruby Medallion ({1} less): Overload {X}{X}{R}{R} at X=0 -> generic 0, genericOffset -1.
    const medallionSpasm: Domain<"impulse-cast"> = {
      kind: "impulse-cast",
      spell: "sp:spasm-med",
      allowsX: true,
      xManaSymbols: 1,
      allowsAlternative: true,
      alternativeTargetless: true,
      alternativePrice: {
        xManaSymbols: 2,
        generic: "0",
        genericOffset: "-1",
        required: [{ color: "red", amount: "2" }],
      },
      generic: "0",
      genericOffset: "-1",
      required: [{ color: "red", amount: "1" }],
      targetRequired: true,
      targets: [],
    };
    expect(castFacePrice(medallionSpasm, { chosenX: "0", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 0,
      required: [["red", 2]],
    });
    expect(castFacePrice(medallionSpasm, { chosenX: "1", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 1,
      required: [["red", 2]],
    });
    expect(castFacePrice(medallionSpasm, { chosenX: "2", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 3,
      required: [["red", 2]],
    });

    // Trinisphere (minimumTotal = 3): Overload {X}{X}{R}{R} at X=0 -> generic 1, genericOffset -1.
    const triniSpasm: Domain<"impulse-cast"> = {
      ...medallionSpasm,
      alternativePrice: {
        xManaSymbols: 2,
        generic: "1",
        genericOffset: "-1",
        required: [{ color: "red", amount: "2" }],
      },
      minimumTotal: "3",
    };
    expect(castFacePrice(triniSpasm, { chosenX: "0", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 1,
      required: [["red", 2]],
    });
    expect(castFacePrice(triniSpasm, { chosenX: "1", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 2,
      required: [["red", 2]],
    });

    // Ruby Medallion + Trinisphere: at X=0 -> generic 1, genericOffset -2; at X=1 -> {1}{R}{R} (3); at X=2 -> {3}{R}{R} (5).
    const bothSpasm: Domain<"impulse-cast"> = {
      ...triniSpasm,
      alternativePrice: {
        xManaSymbols: 2,
        generic: "1",
        genericOffset: "-2",
        required: [{ color: "red", amount: "2" }],
      },
    };
    expect(castFacePrice(bothSpasm, { chosenX: "0", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 1,
      required: [["red", 2]],
    });
    expect(castFacePrice(bothSpasm, { chosenX: "1", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 1,
      required: [["red", 2]],
    });
    expect(castFacePrice(bothSpasm, { chosenX: "2", hybridChoices: [], useAlternative: true })).toEqual({
      generic: 3,
      required: [["red", 2]],
    });
  });
});
