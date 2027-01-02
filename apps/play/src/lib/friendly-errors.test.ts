import { describe, expect, test } from "bun:test";
import { friendlyErrorMessage, friendlyFailMessage } from "./friendly-errors";

describe("friendlyErrorMessage", () => {
  test("rewrites new-account UTC day prediction limit with coin symbol token", () => {
    expect(
      friendlyErrorMessage(
        "new accounts may place up to 500 coins in prediction orders per UTC day",
        "Couldn’t place bet.",
      ),
    ).toBe("New accounts can place up to 500 ¤ in predictions per day.");
  });

  test("rewrites known snake_case and backend jargon codes", () => {
    expect(
      friendlyErrorMessage("active_card_limit_reached", "Couldn’t save."),
    ).toBe("You’ve reached your active custom card limit.");
    expect(
      friendlyErrorMessage(
        "listing quantity or revision changed",
        "Couldn’t buy.",
      ),
    ).toBe("This listing changed. Refresh and try again.");
    expect(
      friendlyErrorMessage(
        "price is outside the fair-market band for new accounts",
        "Couldn’t list.",
      ),
    ).toBe("Price is outside the allowed range (trade-restricted new account).");
    expect(
      friendlyErrorMessage(
        "price must be between 68 and 160 coins (60%-140% of fair value for new accounts)",
        "Couldn’t place bid.",
      ),
    ).toBe(
      "Price must be between 68 ¤ and 160 ¤ (trade-restricted new account).",
    );
    expect(
      friendlyErrorMessage(
        "contract bid must be between 1 and 99 whole coins",
        "Couldn’t place bet.",
      ),
    ).toBe("Contract bid must be between 1 ¤ and 99 ¤.");
  });

  test("falls back on unrecognized raw snake_case or token codes", () => {
    expect(
      friendlyErrorMessage("some_unknown_internal_code", "Couldn’t complete action."),
    ).toBe("Couldn’t complete action.");
    expect(friendlyErrorMessage("stale", "Couldn’t complete action.")).toBe(
      "Couldn’t complete action.",
    );
  });

  test("extracts and normalizes first string from fail data objects", () => {
    expect(
      friendlyFailMessage(
        {
          restriction:
            "new accounts may place up to 500 coins in prediction orders per UTC day",
        },
        "Couldn’t place bet.",
      ),
    ).toBe("New accounts can place up to 500 ¤ in predictions per day.");
  });
});
