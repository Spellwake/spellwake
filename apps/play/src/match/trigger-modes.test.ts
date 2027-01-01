import { expect, test } from "bun:test";
import {
  playerChoiceSchema,
  type PlayerDomain,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  modeTargetOpen,
  modesReady,
  modesReply,
  removedMode,
  toggledMode,
  toggledModeTarget,
} from "./decision-drafts";

const first: PlayerTarget = { kind: "object", handle: "first" };
const second: PlayerTarget = { kind: "object", handle: "second" };
const third: PlayerTarget = { kind: "object", handle: "third" };
const domain: Extract<PlayerDomain, { kind: "trigger-modes" }> = {
  kind: "trigger-modes",
  minimum: 1,
  maximum: 3,
  allowRepeat: true,
  distinctTargets: true,
  modes: [
    { index: 1, targetRequired: false, targets: [] },
    { index: 3, targetRequired: true, targets: [first, second, third] },
    {
      index: 5,
      targetRequired: true,
      multiple: [1, 2],
      targets: [first, second, third],
    },
  ],
};

test("a repeated targetless mode counts twice and undo removes just one", () => {
  const once = toggledMode(domain, [], 1);
  const twice = toggledMode(domain, once, 1);
  expect(modesReady(domain, twice)).toBe(true);
  expect(modesReady({ ...domain, allowRepeat: false }, twice)).toBe(false);
  expect(playerChoiceSchema.parse(modesReply(domain, twice))).toEqual({
    kind: "trigger-modes",
    modes: [
      { mode: 1, target: null },
      { mode: 1, target: null },
    ],
  });
  expect(removedMode(twice, 1)).toEqual(once);
});

test("repeated targeted picks preserve order and enforce distinct targets across copies", () => {
  let draft = toggledMode(domain, [], 3);
  draft = toggledModeTarget(domain, draft, 3, first, 0);
  draft = toggledMode(domain, draft, 1);
  const before = draft;
  draft = toggledMode(domain, draft, 3);
  expect(toggledMode(domain, draft, 3)).toEqual(draft);
  expect(modesReady(domain, draft)).toBe(false);
  expect(modeTargetOpen(domain, draft, 3, first, 2)).toBe(false);
  expect(toggledModeTarget(domain, draft, 3, first, 2)).toEqual(draft);
  draft = toggledModeTarget(domain, draft, 3, second, 2);
  expect(modesReady(domain, draft)).toBe(true);
  expect(playerChoiceSchema.parse(modesReply(domain, draft))).toEqual({
    kind: "trigger-modes",
    modes: [
      { mode: 3, target: first },
      { mode: 1, target: null },
      { mode: 3, target: second },
    ],
  });
  expect(removedMode(draft, 3)).toEqual(before);
});

test("multiple targets may repeat across copies only when allowed and never within a pick", () => {
  const shared = { ...domain, distinctTargets: false };
  let draft = toggledMode(shared, toggledMode(shared, [], 5), 5);
  draft = toggledModeTarget(shared, draft, 5, first, 0);
  draft = toggledModeTarget(shared, draft, 5, second, 0);
  expect(modeTargetOpen(shared, draft, 5, third, 0)).toBe(false);
  expect(modeTargetOpen(shared, draft, 5, first, 0)).toBe(true);
  draft = toggledModeTarget(shared, draft, 5, first, 1);
  expect(modesReady(shared, draft)).toBe(true);
  expect(modesReady(domain, draft)).toBe(false);
  expect(modesReady(shared, [{ mode: 5, targets: [first, first] }])).toBe(
    false,
  );
  expect(modesReply(shared, draft).modes).toEqual([
    { mode: 5, target: null, targets: [first, second] },
    { mode: 5, target: null, targets: [first] },
  ]);
});

test("optional trigger-modes allows declining with zero chosen modes", () => {
  const optionalDomain: Extract<PlayerDomain, { kind: "trigger-modes" }> = {
    ...domain,
    minimum: 1,
    maximum: 1,
    optional: true,
  };
  expect(modesReady(domain, [])).toBe(false);
  expect(modesReady(optionalDomain, [])).toBe(true);
  expect(playerChoiceSchema.parse(modesReply(optionalDomain, []))).toEqual({
    kind: "trigger-modes",
    modes: [],
  });
});
