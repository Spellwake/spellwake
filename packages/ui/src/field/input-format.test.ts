import { describe, expect, test } from "bun:test";
import {
  applyInputMask,
  formatTextFieldValue,
  isNumericOnlyMask,
  stepNumericValue,
} from "./input-format";

describe("input-format", () => {
  test("integer format strips letters and symbols and respects maxDigits", () => {
    expect(formatTextFieldValue("1a2b3!.", { format: "integer" })).toBe("123");
    expect(formatTextFieldValue("-42", { format: "integer" })).toBe("42");
    expect(
      formatTextFieldValue("-42", { format: "integer", allowNegative: true }),
    ).toBe("-42");
    expect(
      formatTextFieldValue("123456", { format: "integer", maxDigits: 4 }),
    ).toBe("1234");
  });

  test("decimal format allows a single decimal point and caps fractional digits", () => {
    expect(
      formatTextFieldValue("$12.345.6", { format: "decimal", maxDecimals: 2 }),
    ).toBe("12.34");
    expect(formatTextFieldValue(".5", { format: "decimal", maxDecimals: 2 })).toBe(
      ".5",
    );
    expect(formatTextFieldValue("abc", { format: "decimal" })).toBe("");
  });

  test("mask formats hex format codes and handles pasting with or without hyphen", () => {
    const mask = "HHHHHHHH-HHHH";
    expect(applyInputMask("a1b2c3d4e5f6", mask)).toBe("A1B2C3D4-E5F6");
    expect(applyInputMask("a1b2c3d4-e5f6", mask)).toBe("A1B2C3D4-E5F6");
    expect(applyInputMask("zz1234", mask)).toBe("1234");
    expect(applyInputMask("A1B2C3D4-", mask, "A1B2C3D4-E")).toBe("A1B2C3D4");
    expect(applyInputMask("A1B2C3D4-", mask, "A1B2C3D4")).toBe("A1B2C3D4-");
  });

  test("isNumericOnlyMask detects numeric-only patterns", () => {
    expect(isNumericOnlyMask("###-####")).toBe(true);
    expect(isNumericOnlyMask("HHHHHHHH-HHHH")).toBe(false);
    expect(isNumericOnlyMask("---")).toBe(false);
  });

  test("stepNumericValue clamps to bounds and rounds cleanly", () => {
    expect(stepNumericValue("", 1, { format: "integer", min: 0 })).toBe("1");
    expect(stepNumericValue("0", -1, { format: "integer", min: 0 })).toBe("0");
    expect(
      stepNumericValue("19", 5, { format: "integer", min: 0, max: 20 }),
    ).toBe("20");
    expect(
      stepNumericValue("1.25", 0.5, { format: "decimal", maxDecimals: 2 }),
    ).toBe("1.75");
  });
});
