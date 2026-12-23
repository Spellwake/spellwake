// From the repository root, run bun scripts/verify-target-coverage.ts.
// The browser flow is separate. This checks one immutable native state
// through the exact offer parser and draft controls without starting a server.
// Add --with-object-costs for compiled face-up object costs and restricted face-down payments.
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const objects = process.argv.includes("--with-object-costs");
const vocabulary =
  process.env.SPELLWAKE_CREATURE_VOCABULARY_INPUT ??
  join(
    homedir(),
    ".cache",
    "sw-native-runtime",
    "creature-vocabulary.input.v1.json",
  );
if (objects && !existsSync(vocabulary))
  throw Error(
    "Set SPELLWAKE_CREATURE_VOCABULARY_INPUT for the compiled payment test.",
  );
const work = mkdtempSync(join(tmpdir(), "target-coverage-"));
const env = {
  ...process.env,
  ...(objects
    ? {
        SPELLWAKE_CREATURE_VOCABULARY_INPUT: vocabulary,
        SPELLWAKE_OBJECT_COVERAGE_OUTPUT: join(work, "objects.json"),
        SPELLWAKE_MANA_BUNDLE_OUTPUT: join(work, "mana-bundle.json"),
        SPELLWAKE_SEARCH_PAYMENT_OUTPUT: join(work, "search-payment.json"),
        SPELLWAKE_MANA_QUOTE_OUTPUT: join(work, "mana-quote.json"),
        SPELLWAKE_MANA_INPUT_OUTPUT: join(work, "mana-input.json"),
      }
    : {}),
  RUST_MIN_STACK: process.env.RUST_MIN_STACK ?? "67108864",
  SPELLWAKE_WIDE_GROUP_OUTPUT: join(work, "wide-groups.json"),
  SPELLWAKE_WIDE_DIVISION_OUTPUT: join(work, "wide-division.json"),
  SPELLWAKE_DYNAMIC_PAGE_OUTPUT: join(work, "dynamic.json"),
  SPELLWAKE_PRICE_PAGE_OUTPUT: join(work, "price-page.json"),
  SPELLWAKE_PRICE_PAGES_OUTPUT: join(work, "price-pages.json"),
  SPELLWAKE_ACTIVATION_GROUP_OUTPUT: join(work, "activation-group.json"),
  SPELLWAKE_TARGET_COVERAGE_OUTPUT: join(work, "offer.json"),
  SPELLWAKE_PAIR_COVERAGE_OUTPUT: join(work, "pairs.json"),
  SPELLWAKE_ORDERED_COVERAGE_OUTPUT: join(work, "ordered.json"),
  SPELLWAKE_ORDERED_TRIPLE_OUTPUT: join(work, "triple.json"),
  SPELLWAKE_ORDERED_RESOURCE_OUTPUT: join(work, "paid-triple.json"),
  SPELLWAKE_ORDERED_CHAIN_OUTPUT: join(work, "chain.json"),
  SPELLWAKE_ORDERED_WIDE_OUTPUT: join(work, "wide.json"),
  SPELLWAKE_ORDERED_POWER_OUTPUT: join(work, "power.json"),
  SPELLWAKE_TARGET_LIFE_OUTPUT: join(work, "life.json"),
  SPELLWAKE_TARGET_PRICE_OUTPUT: join(work, "target-prices.json"),
  SPELLWAKE_TARGET_X_PRICE_OUTPUT: join(work, "target-x-price.json"),
  SPELLWAKE_REQUIRED_COVERAGE_OUTPUT: join(work, "required.json"),
  SPELLWAKE_VARIABLE_COVERAGE_OUTPUT: join(work, "variable.json"),
  SPELLWAKE_PAID_X_COVERAGE_OUTPUT: join(work, "exact-x.json"),
  SPELLWAKE_UP_TO_X_COVERAGE_OUTPUT: join(work, "up-to-x.json"),
  SPELLWAKE_EXCESS_X_COVERAGE_OUTPUT: join(work, "excess-x.json"),
  SPELLWAKE_NINE_X_COVERAGE_OUTPUT: join(work, "nine-x.json"),
  SPELLWAKE_UP_TO_NINE_X_COVERAGE_OUTPUT: join(work, "up-to-nine-x.json"),
};
try {
  for (const cmd of [
    [
      "cargo",
      "test",
      "--locked",
      "--profile",
      "dev-fast",
      "--manifest-path",
      "services/application/Cargo.toml",
      "--lib",
      "--",
      "wide_multi_slot_pages_keep_a_dependent_ninth_click",
      "divided_and_fixed_targets_cover_nine_separate_obligations",
      "dynamic_target_pages_join_every_ordered_pair_on_the_original_scope",
      "price_pages_join_price_scoped_target_queries_and_export",
      "two_optional_counter_payments_reach_every_page_without_a_product_of_offers",
      "six_seat_independent_target_coverage",
      "six_seat_paid_x_target_coverage",
      "ordered_pairs::",
      "independent_activation_preserves_late_objects_and_rejects_duplicate_targets",
      "own_and_opposing_requirements_preserve_all_independent_target_sets",
      "must_target_excludes_a_teammate_in_two_headed_giant",
      "four_distinct_target_requirements_can_share_one_paid_announcement",
      ...(objects
        ? [
            "compound_face_up_costs_follow_printed_order",
            "paid_mana_activation_combines_only_the_two_eligible_late_lots",
            "paid_mana_object_costs_spend_the_selected_permanent_and_the_quoted_input_together",
            "large_mana_bundles_round_trip_beyond_both_enumeration_limits",
            "private_search_cast_opens_real_payment_and_resumes_after_cancel_or_pay",
            "dynamic_mana_bundle_uses_post_payment_power_and_reserved_lots",
            "generic_mana_input_reaches_every_allocation_without_a_product_of_offers",
            "restricted_face_down_cast_preserves_the_staged_mana_and_conceals_the_spell",
            "--include-ignored",
          ]
        : []),
    ],
    [
      "bun",
      "test",
      "./apps/play/src/data/target-pages.test.ts",
      "./apps/play/src/data/price-pages.test.ts",
      "./apps/play/src/data/wide-target-pages.test.ts",
      "./apps/play/src/match/target-coverage.test.ts",
      "./apps/play/src/match/cast-variants.test.ts",
      "./apps/play/src/match/activation-targets.test.ts",
      ...(objects ? ["./apps/play/src/match/library-answers.test.ts", "./apps/play/src/match/object-cost.test.ts", "./apps/play/src/match/mana-bundle.test.ts"] : []),
    ],
  ]) {
    if (cmd[0] === "bun") {
      for (const [name, path] of Object.entries(env)) {
        if (name.startsWith("SPELLWAKE_") && name.endsWith("_OUTPUT") &&
            path?.startsWith(work) && !existsSync(path))
          throw Error("The native check did not export " + name);
      }
    }
    const result = Bun.spawnSync(cmd, {
      env,
      stdout: "inherit",
      stderr: "inherit",
    });
    if (!result.success) throw Error(`Check failed: ${cmd.join(" ")}`);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
