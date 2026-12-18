import { expect, test } from "bun:test";
import { cardTypes, counterIcons, keywordIcons, loyaltyPath, parseCardIcons } from "./card-icons";

function fixture() {
  const names = [...cardTypes, ...keywordIcons, ...counterIcons, "loyalty", "commander-dealt", "commander-taken"];
  return {
    icons: Object.fromEntries(names.map(name => [name, "M0 0L1 1Z"])),
    numerals: Object.fromEntries(Array.from("012345678X+−", (digit, i) =>
      [digit, "M" + i + " 0L1 1Z"])),
  };
}

test("the runtime requires the full icon and loyalty alphabet before rendering", () => {
  const input = fixture();
  expect(Object.keys(parseCardIcons(input).icons)).toHaveLength(34);
  expect(() => parseCardIcons({ ...input, numerals: {} })).toThrow();
  expect(() => parseCardIcons({ ...input, icons: { ...input.icons, ward: "M0 0Z\"/>" } })).toThrow();
});

test("the package requires both commander damage paths", () => {
  const input = fixture();
  for (const key of ["commander-dealt", "commander-taken"] as const) {
    const icons = { ...input.icons };
    delete icons[key];
    expect(() => parseCardIcons({ ...input, icons })).toThrow();
    expect(() => parseCardIcons({ ...input, icons: { ...icons, [key]: "invalid" } })).toThrow();
  }
});

test("loyalty preserves the sign, handles X and rotates six for nine", () => {
  const data = parseCardIcons(fixture());
  expect(loyaltyPath("-12", data)).toEqual(loyaltyPath("−12", data));
  expect(loyaltyPath("+12", data)).not.toEqual(loyaltyPath("−12", data));
  expect(loyaltyPath("9", data)).not.toEqual(loyaltyPath("6", data));
  for (const cost of ["0", "6", "12", "+3", "−6", "−12", "+99", "X", "-X"]) {
    expect(loyaltyPath(cost, data)?.match(/M/g)).toHaveLength(cost.length + 1);
  }
  for (const text of ["", "100", "-120", "1/1", "{T}", "++"]) {
    expect(loyaltyPath(text, data)).toBeNull();
  }
  expect(loyaltyPath("9", null)).toBeNull();
});
