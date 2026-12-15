import { flyInput } from "./stage-stripe.ts";
import { expect, test } from "bun:test";
import { configureLocalStripe, stripeSettings } from "./stripe-settings.ts";

const sandbox = {
  SPELLWAKE_STRIPE_SECRET_KEY: "sk_test_contract_only",
  SPELLWAKE_STRIPE_ACCOUNT_ID: "acct_contract",
  SPELLWAKE_STRIPE_WEBHOOK_SECRET: "whsec_contract",
  SPELLWAKE_STRIPE_SUCCESS_URL: "https://example.test/return",
  SPELLWAKE_STRIPE_CANCEL_URL: "https://example.test/cancel",
  SPELLWAKE_PAYMENT_EVIDENCE_BUCKET: "private-test",
};

test("only Stripe settings reach the API from the payments folder", () => {
  expect(
    stripeSettings({ ...sandbox, OTHER_SECRET: "redacted" }, "dev"),
  ).toEqual(sandbox);
  expect(configureLocalStripe({})).toBe(false);
  expect(configureLocalStripe({ ...sandbox })).toBe(true);
});

test("test and live keys cannot be swapped", () => {
  const live = {
    ...sandbox,
    SPELLWAKE_STRIPE_SECRET_KEY: "sk_live_contract_only",
  };
  expect(() => configureLocalStripe(live)).toThrow("wrong mode");
  expect(() => stripeSettings(sandbox, "prod")).toThrow("wrong mode");
  expect(stripeSettings(live, "prod")).toEqual(live);
  const restricted = {
    ...live,
    SPELLWAKE_STRIPE_SECRET_KEY: "rk_live_contract_only",
  };
  expect(stripeSettings(restricted, "prod")).toEqual(restricted);
  expect(() => configureLocalStripe(restricted)).toThrow("wrong mode");
  expect(() =>
    configureLocalStripe({
      ...sandbox,
      SPELLWAKE_STRIPE_ALLOW_LOCAL_FIXTURE: "1",
    }),
  ).toThrow("fixture");
});

test("incomplete configuration fails without echoing the supplied value", () => {
  expect(() =>
    stripeSettings({ ...sandbox, SPELLWAKE_STRIPE_WEBHOOK_SECRET: "" }, "dev"),
  ).toThrow("WEBHOOK_SECRET");
  expect(() =>
    stripeSettings({ ...sandbox, SPELLWAKE_STRIPE_PRICES: "bad" }, "dev"),
  ).toThrow("price map");
});

test("Fly import replaces stale price maps and preserves quoted JSON", () => {
  expect(flyInput({})).toBe("SPELLWAKE_STRIPE_PRICES='{}'\n");
  const prices = JSON.stringify({ wick: "price_synthetic" });
  expect(flyInput({ SPELLWAKE_STRIPE_PRICES: prices })).toBe(
    `SPELLWAKE_STRIPE_PRICES='${prices}'\n`,
  );
  expect(() =>
    flyInput({ SPELLWAKE_STRIPE_SUCCESS_URL: "bad'\nOTHER=unwanted" }),
  ).toThrow("Invalid Fly secret format");
});
