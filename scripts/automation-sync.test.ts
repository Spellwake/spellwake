import { describe, expect, test } from "bun:test";
import { supportAlert } from "./catalog-support-alerts.ts";

test("catalog blockers are actionable and stable across runs", () => {
  const cards = [
    { oracleId: "id1", name: "Gwyndala", reason: "unsupported-subtype" },
    { oracleId: "id2", name: "Example", reason: "unsupported-keyword" },
  ];
  const report = (items: typeof cards) => ({
    honestCardSupport: {
      requiredBaseFormatCards: 3,
      stage2EngineBound: 3 - items.length,
      unsupportedCards: items,
    },
  });
  const first = supportAlert(report(cards));
  expect(first?.bodyMarkdown).toContain("Gwyndala");
  expect(first?.fingerprint).toBe(supportAlert(report([...cards].reverse()))?.fingerprint);
  expect(first?.fingerprint).not.toBe(supportAlert(report(cards.slice(1)))?.fingerprint);
  expect(supportAlert(report([]))).toBeNull();
  expect(() => supportAlert({})).toThrow();
});
import {
  closeAlertsForPrefix,
  dispatchDeduplicatedAlert,
  renderAlertHtml,
  resendIdempotencyKey,
  sendResendEmail,
  type OperatorAlertPayload,
} from "./automation-alerts.ts";
import {
  buildCommanderBracketManifest,
  parseSpellbookTwoCardCombos,
} from "./sync-commander-brackets.ts";
import {
  buildWotcDriftAlerts,
  diffWotcSnapshots,
  extractRustKeywords,
  filterActionableCreatureTypes,
  isKeywordSupported,
  KNOWN_CARD_LAYOUTS,
  KNOWN_FOIL_PROMO_TYPES,
} from "./check-wotc-schema-drift.ts";
import {
  buildValidatedCanlanderManifest,
  parseCanlanderPayload,
} from "./sync_canlander_points.ts";
import { evaluateClientBracketPreview } from "../apps/play/src/data/commander-brackets.ts";
import { scryfallImage } from "../apps/play/src/data/scryfall-images.ts";
import { isLimitedBasicLandName } from "../apps/play/src/data/cube-importer.ts";
import { isFoilFinish, parseCardTreatment } from "../apps/play/src/cosmetics/card-foils.ts";
import { matchesScryfallQuery, parseScryfallQuery } from "../apps/play/src/collection/scryfall-query.ts";
import { resolveMtgjsonCardFinish } from "../packages/sealed-products/src/mtgjson-compiler.ts";
import { evaluateAutomatedSetRelease } from "../packages/sealed-products/src/release-automation.ts";

describe("Resend & GitHub deduplicated alerting", () => {
  test("sendResendEmail sends exact Quzzar Resend contract with Idempotency-Key", async () => {
    const calls: Array<{ url: string; init?: RequestInit }> = [];
    const fakeFetch = async (url: string, init?: RequestInit) => {
      calls.push({ url, init });
      return new Response(JSON.stringify({ id: "email_12345" }), { status: 200 });
    };

    const id = await sendResendEmail(
      {
        to: "founder@spellwake.com",
        subject: "[WotC Drift] New keyword spoiled",
        html: "<p>Hello</p>",
        text: "Hello",
        idempotencyKey: resendIdempotencyKey("wotc-drift:keywords:warp"),
      },
      {
        RESEND_API_KEY: "re_test_key",
        EMAIL_FROM: "Spellwake Alerts <alerts@spellwake.com>",
        EMAIL_REPLY_TO: "ops@spellwake.com",
      },
      fakeFetch,
    );

    expect(id).toBe("email_12345");
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toBe("https://api.resend.com/emails");
    const headers = calls[0]!.init?.headers as Record<string, string>;
    expect(headers.Authorization).toBe("Bearer re_test_key");
    expect(headers["Idempotency-Key"]).toMatch(/^spellwake-alert-[0-9a-f]{32}$/);
    const body = JSON.parse(String(calls[0]!.init?.body));
    expect(body.reply_to).toBe("ops@spellwake.com");
    expect(body.to).toEqual(["founder@spellwake.com"]);
  });

  test("dispatchDeduplicatedAlert creates GitHub issue + emails once, and skips re-email when issue is already open", async () => {
    const alert: OperatorAlertPayload = {
      fingerprint: "wotc-drift:keywords:warp",
      kind: "wotc_drift",
      severity: "warning",
      title: "[WotC Drift] 1 new keyword mechanic(s) spoiled: Warp",
      summary: "Warp is not yet supported.",
      bodyMarkdown: "New keyword: `Warp`",
    };

    let openIssues: Array<{ number: number; html_url: string; body: string }> = [];
    let resendCalls = 0;

    const fakeFetch = async (url: string, init?: RequestInit) => {
      if (url.includes("/issues") && init?.method === "GET") {
        return new Response(JSON.stringify(openIssues), { status: 200 });
      }
      if (url.includes("/issues") && init?.method === "POST") {
        const payload = JSON.parse(String(init.body)) as { body: string };
        const created = {
          number: 42,
          html_url: "https://github.com/Spellwake/spellwake/issues/42",
          body: payload.body,
        };
        openIssues = [created];
        return new Response(JSON.stringify(created), { status: 201 });
      }
      if (url === "https://api.resend.com/emails") {
        resendCalls += 1;
        return new Response(JSON.stringify({ id: `re_msg_${resendCalls}` }), { status: 200 });
      }
      return new Response("not found", { status: 404 });
    };

    const env = {
      GITHUB_TOKEN: "ghp_test",
      GITHUB_REPOSITORY: "Spellwake/spellwake",
      RESEND_API_KEY: "re_test",
      ALERT_EMAIL_TO: "founder@spellwake.com",
    };

    const first = await dispatchDeduplicatedAlert(alert, env, fakeFetch);
    expect(first.githubIssueNumber).toBe(42);
    expect(first.githubIssueCreated).toBe(true);
    expect(first.resendEmailId).toBe("re_msg_1");
    expect(resendCalls).toBe(1);

    // Second run sees open issue carrying fingerprint -> zero duplicate issue, zero duplicate email.
    const second = await dispatchDeduplicatedAlert(alert, env, fakeFetch);
    expect(second.githubIssueNumber).toBe(42);
    expect(second.githubIssueCreated).toBe(false);
    expect(second.resendEmailId).toBeNull();
    expect(resendCalls).toBe(1);
  });

  test("dispatchDeduplicatedAlert closes superseded open issues under the same prefix and closeAlertsForPrefix closes resolved ones", async () => {
    const openIssues: Array<{ number: number; html_url: string; body: string; state: string }> = [
      {
        number: 330,
        html_url: "https://github.com/Spellwake/spellwake/issues/330",
        body: "Old alert\n\n<!-- spellwake-alert:wotc-drift:keywords:oldhash123 -->\n",
        state: "open",
      },
      {
        number: 400,
        html_url: "https://github.com/Spellwake/spellwake/issues/400",
        body: "Unrelated foil alert\n\n<!-- spellwake-alert:wotc-drift:foils:otherhash -->\n",
        state: "open",
      },
    ];
    const closedComments: Array<{ issue: number; body: string }> = [];

    const fakeFetch = async (url: string, init?: RequestInit) => {
      if (url.includes("/issues?state=open") && init?.method === "GET") {
        return new Response(
          JSON.stringify(openIssues.filter((i) => i.state === "open")),
          { status: 200 },
        );
      }
      if (url.endsWith("/issues") && init?.method === "POST") {
        const payload = JSON.parse(String(init.body)) as { body: string };
        const created = {
          number: 548,
          html_url: "https://github.com/Spellwake/spellwake/issues/548",
          body: payload.body,
          state: "open",
        };
        openIssues.push(created);
        return new Response(JSON.stringify(created), { status: 201 });
      }
      const commentMatch = url.match(/\/issues\/(\d+)\/comments$/);
      if (commentMatch && init?.method === "POST") {
        const payload = JSON.parse(String(init.body)) as { body: string };
        closedComments.push({ issue: Number(commentMatch[1]), body: payload.body });
        return new Response(JSON.stringify({ id: 1 }), { status: 201 });
      }
      const patchMatch = url.match(/\/issues\/(\d+)$/);
      if (patchMatch && init?.method === "PATCH") {
        const issue = openIssues.find((i) => i.number === Number(patchMatch[1]));
        if (issue) issue.state = "closed";
        return new Response(JSON.stringify(issue ?? {}), { status: 200 });
      }
      return new Response("not found", { status: 404 });
    };

    const env = {
      GITHUB_TOKEN: "ghp_test",
      GITHUB_REPOSITORY: "Spellwake/spellwake",
    };

    const result = await dispatchDeduplicatedAlert(
      {
        fingerprint: "wotc-drift:keywords:newhash456",
        supersedesPrefix: "wotc-drift:keywords:",
        kind: "wotc_drift",
        severity: "warning",
        title: "[WotC Drift] 1 new keyword mechanic(s) spoiled: Warp",
        summary: "Warp",
        bodyMarkdown: "New keyword: `Warp`",
      },
      env,
      fakeFetch,
    );

    expect(result.githubIssueNumber).toBe(548);
    expect(result.githubIssueCreated).toBe(true);
    expect(result.closedSupersededIssueNumbers).toEqual([330]);
    expect(openIssues.find((i) => i.number === 330)?.state).toBe("closed");
    // Unrelated category (`foils`) must NOT be touched.
    expect(openIssues.find((i) => i.number === 400)?.state).toBe("open");
    expect(closedComments.some((c) => c.issue === 330 && c.body.includes("#548"))).toBe(true);

    // Once keyword drift drops to 0, closeAlertsForPrefix closes #548 while leaving #400 open.
    const resolvedClosed = await closeAlertsForPrefix(
      "wotc_drift",
      "wotc-drift:keywords:",
      "Resolved: 0 remaining keyword drift items.",
      env,
      fakeFetch,
    );
    expect(resolvedClosed).toEqual([548]);
    expect(openIssues.find((i) => i.number === 548)?.state).toBe("closed");
    expect(openIssues.find((i) => i.number === 400)?.state).toBe("open");
  });

  test("renderAlertHtml escapes untrusted error strings", () => {
    const html = renderAlertHtml(
      {
        fingerprint: "ops:test",
        kind: "ops_sync_failure",
        severity: "critical",
        title: "Sync <script>alert(1)</script>",
        summary: "Failed",
        bodyMarkdown: "<b>raw</b>",
      },
      "https://github.com/Spellwake/spellwake/issues/1",
    );
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });
});

describe("Commander Brackets live sync (Scryfall oracle_tags + Commander Spellbook)", () => {
  test("parses strict 2-card combos from Spellbook variants and feeds client evaluator", () => {
    const combos = parseSpellbookTwoCardCombos({
      variants: [
        {
          uses: [{ card: { name: "Demonic Consultation" } }, { card: { name: "Thassa's Oracle" } }],
          bracketTag: "R",
          legalities: { commander: true },
        },
        {
          // 3-card combo ignored for 2-card floor
          uses: [{ card: { name: "A" } }, { card: { name: "B" } }, { card: { name: "C" } }],
          bracketTag: "R",
        },
        {
          // Illegal in Commander ignored
          uses: [{ card: { name: "Flash" } }, { card: { name: "Protean Hulk" } }],
          bracketTag: "R",
          legalities: { commander: false },
        },
        {
          uses: [{ card: { name: "Custom Combo A" } }, { card: { name: "Custom Combo B" } }],
          bracketTag: "O",
          manaNeeded: "{4}{W}{W}{B}{B}",
          legalities: { commander: true },
        },
      ],
    });

    expect(combos).toHaveLength(2);
    expect(combos[0]).toEqual({
      cardA: "custom combo a",
      cardB: "custom combo b",
      earlyGame: false,
    });
    expect(combos[1]).toEqual({
      cardA: "demonic consultation",
      cardB: "thassa's oracle",
      earlyGame: true,
    });

    const manifest = buildCommanderBracketManifest({
      mldCardNames: Array.from({ length: 16 }, (_, i) => `mld card ${i}`),
      extraTurnCardNames: Array.from({ length: 16 }, (_, i) => `extra turn ${i}`),
      nonlandTutorCardNames: Array.from({ length: 22 }, (_, i) => `tutor ${i}`),
      twoCardCombos: [
        ...combos,
        ...Array.from({ length: 9 }, (_, i) => ({
          cardA: `pair a ${i}`,
          cardB: `pair b ${i}`,
          earlyGame: false,
        })),
      ],
      gameChangerCount: 53,
    });
    expect(manifest.sourceDigest).toMatch(/^sha256:[0-9a-f]{64}$/);

    // Client evaluator detects a brand-new synced MLD card and brand-new Spellbook combo automatically.
    const assessed = evaluateClientBracketPreview(
      [
        { name: "MLD Card 0", quantity: 1 },
        { name: "Custom Combo A", quantity: 1 },
        { name: "Custom Combo B", quantity: 1 },
      ],
      manifest,
    );
    expect(assessed.deterministicFloor).toBe(5);
    expect(assessed.publicTags).toContain("Mass Land Denial");
    expect(assessed.publicTags).toContain("2-Card Combo");
    const comboOnly = evaluateClientBracketPreview(
      [
        { name: "Custom Combo A", quantity: 1 },
        { name: "Custom Combo B", quantity: 1 },
      ],
      manifest,
    );
    expect(comboOnly.deterministicFloor).toBe(4);
  });
});

describe("WotC schema drift detector & zero-upkeep frontend helpers", () => {
  test("separates trivial PR drift from engineering action alerts including unseen foil promoTypes", () => {
    const report = diffWotcSnapshots(
      {
        creatureTypes: new Set(["Goblin", "Elf", "Vau-N’Akat"]),
        keywords: new Set(["flying", "haste", "cumulative upkeep"]),
        manaSymbols: new Set(["{W}", "{U}"]),
        knownFoilPromoTypes: KNOWN_FOIL_PROMO_TYPES,
        knownLayouts: KNOWN_CARD_LAYOUTS,
      },
      {
        creatureTypes: ["Goblin", "Elf", "Capybara", "Vau-N'Akat"],
        keywordAbilities: ["Flying", "Cumulative Upkeep", "Warp"],
        keywordActions: [],
        manaSymbols: ["{W}", "{U}", "{P}"],
        foilPromoTypes: ["galaxyfoil", "holographicfoilx"],
        layouts: ["normal", "trifold"],
      },
    );

    expect(report.newCreatureTypes).toEqual(["Capybara"]);
    expect(report.newManaSymbols).toEqual(["{P}"]);
    expect(report.newKeywords).toEqual(["Warp"]);
    expect(report.newFoilPromoTypes).toEqual(["holographicfoilx"]);
    expect(report.newLayouts).toEqual(["trifold"]);
    expect(report.requiresTrivialPr).toBe(true);
    expect(report.requiresEngineeringAction).toBe(true);

    const extracted = extractRustKeywords(
      'const MULTI: &[&[&str]] = &[&["cumulative", "upkeep"], &["for", "mirrodin!"]]; const X = "start your engines!";',
    );
    expect(extracted.has("cumulative upkeep")).toBe(true);
    expect(extracted.has("start your engines!")).toBe(true);

    const alerts = buildWotcDriftAlerts(report);
    expect(alerts.length).toBe(4);
    expect(alerts.some((a) => a.fingerprint.startsWith("wotc-drift:creatures:"))).toBe(true);
    expect(alerts.some((a) => a.fingerprint.startsWith("wotc-drift:keywords:"))).toBe(true);
    expect(alerts.some((a) => a.fingerprint.startsWith("wotc-drift:foils:"))).toBe(true);
    expect(alerts.some((a) => a.fingerprint.startsWith("wotc-drift:layouts:"))).toBe(true);
  });

  test("recognizes parameterized keyword families (*cycling, Hexproof from, Partner with, *walk, * offering) without false positives", () => {
    const repoKeywords = new Set([
      "cycling",
      "affinity",
      "hexproof",
      "partner",
      "landwalk",
      "offering",
      "double team",
      "intensity",
      "forecast",
      "max speed",
      "solved",
      "power-up",
      "specialize",
    ]);
    const repoCreatures = new Set(["halfling", "sliver", "wizard", "fox"]);

    for (const supported of [
      "Typecycling",
      "Forestcycling",
      "Plainscycling",
      "Islandcycling",
      "Mountaincycling",
      "Swampcycling",
      "Slivercycling",
      "Wizardcycling",
      "Halflingcycling",
      "Affinitycycling",
      "Legendarycycling",
      "Artifact landcycling",
      "Hexproof from",
      "Partner with",
      "Fox offering",
      "Double team",
      "Intensity",
      "Forecast",
      "Max speed",
      "Solved",
      "Power-up",
      "Specialize",
    ]) {
      expect(isKeywordSupported(supported, repoKeywords, repoCreatures)).toBe(true);
    }

    // Genuinely unsupported / unknown keywords still trigger drift.
    expect(isKeywordSupported("Warp", repoKeywords, repoCreatures)).toBe(false);
    expect(isKeywordSupported("Foozlebopcycling", repoKeywords, repoCreatures)).toBe(false);
  });

  test("filterActionableCreatureTypes ignores non-constructed and unreleased subtypes while keeping released constructed drift", async () => {
    const fakeFetch = (async (url: string | URL | Request) => {
      const href = String(url);
      if (href.includes("Brainiac") || href.includes("Naga")) {
        return new Response(JSON.stringify({ object: "error", code: "not_found", status: 404 }), {
          status: 404,
        });
      }
      if (href.includes("Mindless-One")) {
        return new Response(
          JSON.stringify({ data: [{ name: "Future Card", released_at: "2027-04-09" }] }),
          { status: 200 },
        );
      }
      if (href.includes("Capybara")) {
        return new Response(
          JSON.stringify({ data: [{ name: "Released Card", released_at: "2026-11-15" }] }),
          { status: 200 },
        );
      }
      return new Response("upstream error", { status: 503 });
    }) as typeof fetch;

    const result = await filterActionableCreatureTypes(
      ["Brainiac", "Naga", "Mindless-One", "Capybara"],
      fakeFetch,
      "2026-12-16",
    );
    expect(result).toEqual({
      actionable: ["Capybara"],
      ignoredNonConstructed: ["Brainiac", "Naga"],
      unreleased: ["Mindless-One"],
    });

    // Transient Scryfall errors fail closed rather than silently ignoring candidates.
    await expect(
      filterActionableCreatureTypes(["TransientErrorType"], fakeFetch, "2026-12-16"),
    ).rejects.toThrow("HTTP 503");
  });

  test("CanLander fail-closed sync validates anchors and rejects truncated payloads", () => {
    const valid = [
      "10 points",
      "Black Lotus",
      "7 points",
      "Ancestral Recall",
      "Time Walk",
      ...Array.from({ length: 18 }, (_, i) => `Pointed Staple ${i} (1)`),
    ].join("\n");
    const manifest = buildValidatedCanlanderManifest(
      parseCanlanderPayload(valid),
      "https://example.com",
      "2026-11-29T00:00:00Z",
    );
    expect(manifest.entries.length).toBe(21);
    expect(() =>
      buildValidatedCanlanderManifest(
        [["Black Lotus", 10]],
        "https://example.com",
        "2026-11-29T00:00:00Z",
      ),
    ).toThrow();
  });

  test("nonfoil sheets, promo-only tags, DFC back-face URLs, Snow-Covered Wastes, Scryfall queries & release timestamps", () => {
    const uuid = "7a69a618-d588-4745-8ede-0ff0a9f356f1";
    expect(scryfallImage(uuid, "normal", "front")).toContain("/normal/front/");
    expect(scryfallImage(uuid, "normal", "back")).toContain("/normal/back/");

    expect(isLimitedBasicLandName("Wastes")).toBe(true);
    expect(isLimitedBasicLandName("Snow-Covered Island")).toBe(true);
    expect(isLimitedBasicLandName("Snow-Covered Wastes")).toBe(true);
    expect(isLimitedBasicLandName("Sol Ring")).toBe(false);

    // Nonfoil slots and multi-finish MTGJSON cards NEVER turn foil by mistake.
    expect(
      resolveMtgjsonCardFinish({
        sheetKey: "common",
        sheetFoil: false,
        finishes: ["nonfoil", "foil"],
      }).finishKind,
    ).toBe("nonfoil");
    expect(
      resolveMtgjsonCardFinish({
        sheetKey: "nonfoilShowcase",
        sheetFoil: false,
        finishes: ["nonfoil", "foil"],
      }).finishKind,
    ).toBe("nonfoil");
    expect(parseCardTreatment("normal").finish).toBe("nonfoil");
    expect(parseCardTreatment("non_foil").finish).toBe("nonfoil");
    expect(parseCardTreatment("matte").finish).toBe("nonfoil");
    expect(isFoilFinish("normal")).toBe(false);
    expect(isFoilFinish("galaxy")).toBe(true);

    // Promo-only tags & underscore aliases resolve to exact shaders.
    expect(parseCardTreatment(null, ["textured"]).finish).toBe("textured");
    expect(parseCardTreatment(null, ["oil_slick"]).finish).toBe("oil_slick");
    expect(parseCardTreatment(null, ["neon_ink_blue"])).toEqual({
      finish: "neon_ink",
      neonColor: "blue",
    });
    expect(parseCardTreatment(null, ["step_and_compleat"])).toEqual({
      finish: "pattern_foil",
      patternKind: "step_and_compleat",
    });
    expect(parseCardTreatment("nonfoil", ["galaxyfoil"]).finish).toBe("galaxy");
    expect(parseCardTreatment("foil", ["dragonscalefoil"])).toEqual({
      finish: "pattern_foil",
      patternKind: "dragonscale",
    });

    // Dynamic serialCap denominator matching (`1_of_500` -> 500, `of_100` -> 100, `serialized250` -> 250).
    expect(
      resolveMtgjsonCardFinish({ sheetKey: "serialized_1_of_500", sheetFoil: true }).serialCap,
    ).toBe(500);
    expect(
      resolveMtgjsonCardFinish({ sheetKey: "serialized_of_100", sheetFoil: true }).serialCap,
    ).toBe(100);
    expect(
      resolveMtgjsonCardFinish({ sheetKey: "serialized_of_1", sheetFoil: true }).serialCap,
    ).toBe(1);
    expect(
      resolveMtgjsonCardFinish({ sheetKey: "serialized250", sheetFoil: true }).serialCap,
    ).toBe(250);

    // Scryfall query supports r:special, r:bonus distinctly, and is:foil matches specialty shaders.
    const specialCard = {
      id: "c1",
      name: "Timeshifted Bolt",
      copies: 1,
      type: "Instant",
      rules: null,
      manaValue: 1,
      colors: ["R" as const],
      identity: ["R" as const],
      legality: null,
      printings: [
        {
          id: "p1",
          setCode: "TSR",
          setName: "Time Spiral Remastered",
          number: "1",
          finish: "galaxy",
          rarity: "special" as const,
          copies: 1,
          faceUrl: null,
          backUrl: null,
        },
      ],
    };
    expect(
      matchesScryfallQuery(
        parseScryfallQuery("r:special is:foil"),
        specialCard,
        specialCard.printings[0]!,
      ),
    ).toBe(true);
    expect(
      matchesScryfallQuery(
        parseScryfallQuery("r:bonus"),
        specialCard,
        specialCard.printings[0]!,
      ),
    ).toBe(false);

    // awaiting_collation_verification never emits inverted timestamps (startsAtIso < endsAtIso).
    const delayed = evaluateAutomatedSetRelease(
      {
        setCode: "TST",
        setName: "Test Future Set",
        setType: "expansion",
        globalReleaseDate: "2027-06-18",
        spoiledCardCount: 150,
        expectedSetSize: 280,
        hasVerifiedCollationSheets: false,
        activeCollectionMau: 1000,
      },
      "2027-06-11T12:00:00.000Z",
    );
    expect(delayed.phase).toBe("awaiting_collation_verification");
    expect(delayed.scheduledEvents).toHaveLength(1);
    expect(
      Date.parse(delayed.scheduledEvents[0]!.startsAtIso) <
        Date.parse(delayed.scheduledEvents[0]!.endsAtIso),
    ).toBe(true);
  });
});
