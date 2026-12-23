import { describe, expect, it } from "bun:test";
import {
  applyPriorityShortcut,
  createInitialPriorityState,
  previewAutoTapMana,
  resetYieldsOnNewTurn,
  resolvePriorityShortcut,
  shouldAutoPassPriority,
  toggleAlwaysYieldSource,
  togglePhaseStop,
} from "./priority-shortcuts";

describe("priority-shortcuts", () => {
  it("resolves Space/Enter, F6, Shift+F6, Ctrl, Shift+Ctrl, and ignores inputs and buttons", () => {
    const base = {
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
      metaKey: false,
      repeat: false,
    };
    expect(resolvePriorityShortcut({ ...base, key: "z", code: "KeyZ", ctrlKey: true }))
      .toEqual({ kind: "undo_mana" });
    expect(resolvePriorityShortcut({ ...base, key: "z", code: "KeyZ" })).toBeNull();
    expect(resolvePriorityShortcut({ ...base, key: " ", code: "Space" })).toEqual({
      kind: "pass_or_resolve",
    });
    expect(resolvePriorityShortcut({ ...base, key: "Enter" })).toEqual({
      kind: "pass_or_resolve",
    });
    expect(resolvePriorityShortcut({ ...base, key: "F6" })).toEqual({
      kind: "toggle_smart_yield_eot",
    });
    expect(
      resolvePriorityShortcut({ ...base, key: "F6", shiftKey: true }),
    ).toEqual({ kind: "toggle_hard_yield_eot" });
    // Shift+Ctrl resolves regardless of which modifier fired second (even if newly pressed key flag isn't set yet).
    expect(
      resolvePriorityShortcut({
        ...base,
        key: "Control",
        ctrlKey: false,
        shiftKey: true,
      }),
    ).toEqual({ kind: "toggle_full_control" });
    expect(
      resolvePriorityShortcut({
        ...base,
        key: "Shift",
        ctrlKey: true,
        shiftKey: false,
      }),
    ).toEqual({ kind: "toggle_full_control" });
    // Never hijacks inputs or focused interactive buttons/links/roles.
    expect(
      resolvePriorityShortcut({
        ...base,
        key: " ",
        target: { tagName: "INPUT" },
      }),
    ).toBeNull();
    expect(
      resolvePriorityShortcut({
        ...base,
        key: " ",
        target: { tagName: "BUTTON" },
      }),
    ).toBeNull();
    expect(
      resolvePriorityShortcut({
        ...base,
        key: "Enter",
        target: { tagName: "SPAN", closest: () => ({ tagName: "BUTTON" }) },
      }),
    ).toBeNull();
    expect(
      resolvePriorityShortcut({ ...base, key: "F6" }, { modalOpen: true }),
    ).toBeNull();
  });

  it("passes only confirmed empty windows by default, even with an opposing spell", () => {
    const state = createInitialPriorityState();
    const empty = {
      hasPriority: true,
      hasPriorityAction: false,
      stackTopSourceKey: "opposing-spell",
      opponentActedOnStack: true,
      blockersRequired: false,
      mandatoryChoicePending: false,
      currentStepKey: "upkeep",
    };
    expect(shouldAutoPassPriority(state, empty)).toBe(true);
    for (const holders of [["a", "b", "c"], ["b", "c"], ["c"]]) {
      for (const yielding of [state, applyPriorityShortcut(state, {kind:"toggle_hard_yield_eot"})]) {
        expect(holders.filter((_, priorityIndex) =>
          shouldAutoPassPriority(yielding, { ...empty, priorityIndex }),
        )).toEqual([holders[0]!]);
      }
    }
    for (const override of [
      { hasPriority: false }, { hasPriorityAction: undefined }, { hasPriorityAction: true },
      { mandatoryChoicePending: true }, { blockersRequired: true },
    ]) {
      expect(shouldAutoPassPriority(state, { ...empty, ...override })).toBe(false);
    }
    expect(shouldAutoPassPriority(togglePhaseStop(state, "upkeep"), empty)).toBe(false);
    const once = applyPriorityShortcut(state, { kind: "arm_full_control_once" });
    expect(shouldAutoPassPriority(once, empty)).toBe(false);
    const locked = applyPriorityShortcut(state, { kind: "toggle_full_control" });
    expect(shouldAutoPassPriority(resetYieldsOnNewTurn(locked), empty)).toBe(false);
    const unlocked = applyPriorityShortcut(locked, { kind: "toggle_full_control" });
    expect(shouldAutoPassPriority(unlocked, empty)).toBe(true);
  });

  it("enforces smart/hard F6 yield, Always Yield source, Full Control, and turn reset", () => {
    let state = createInitialPriorityState();
    state = applyPriorityShortcut(state, { kind: "toggle_smart_yield_eot" });
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: null,
        opponentActedOnStack: false,
        blockersRequired: false,
        mandatoryChoicePending: false,
      }),
    ).toBe(true);
    // Smart F6 pauses when opponent acts on the stack.
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: "obj-1",
        opponentActedOnStack: true,
        blockersRequired: false,
        mandatoryChoicePending: false,
      }),
    ).toBe(false);
    // Smart F6 pauses when the player has armed a stop on the current phase or combat step.
    state = togglePhaseStop(state, "declare-blockers");
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: null,
        opponentActedOnStack: false,
        blockersRequired: false,
        mandatoryChoicePending: false,
        currentPhaseKey: "combat",
        currentStepKey: "declare-blockers",
      }),
    ).toBe(false);
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: null,
        opponentActedOnStack: false,
        blockersRequired: false,
        mandatoryChoicePending: false,
        currentPhaseKey: "combat",
        currentStepKey: "beginning-combat",
      }),
    ).toBe(true);
    state = togglePhaseStop(state, "declare-blockers");

    // Hard Shift+F6 passes even when opponent acts, but still never skips blockers.
    state = applyPriorityShortcut(state, { kind: "toggle_hard_yield_eot" });
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: "obj-1",
        opponentActedOnStack: true,
        blockersRequired: false,
        mandatoryChoicePending: false,
      }),
    ).toBe(true);
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: null,
        opponentActedOnStack: false,
        blockersRequired: true,
        mandatoryChoicePending: false,
      }),
    ).toBe(false);

    // Full Control disables auto-pass completely.
    state = applyPriorityShortcut(state, { kind: "toggle_full_control" });
    expect(state.fullControl).toBe(true);
    expect(state.yieldMode).toBe("none");

    // Always Yield source passes for that specific trigger only when Full Control is off.
    state = applyPriorityShortcut(state, { kind: "toggle_full_control" });
    state = toggleAlwaysYieldSource(state, "trigger-soul-warden");
    expect(
      shouldAutoPassPriority(state, {
        hasPriority: true,
        stackTopSourceKey: "trigger-soul-warden",
        opponentActedOnStack: true,
        blockersRequired: false,
        mandatoryChoicePending: false,
      }),
    ).toBe(true);

    // Turn reset clears EOT yields but keeps Always Yield trigger subscriptions.
    state = applyPriorityShortcut(state, { kind: "toggle_smart_yield_eot" });
    state = resetYieldsOnNewTurn(state);
    expect(state.yieldMode).toBe("none");
    expect(state.alwaysYieldSources.has("trigger-soul-warden")).toBe(true);
  });

  it("previews hover Auto-Tap preferring basic lands over duals and pain/utility lands", () => {
    const result = previewAutoTapMana(
      [
        {
          id: "dual-pain",
          produces: ["U", "R"],
          isTapped: false,
          isBasicLand: false,
          paysLife: true,
        },
        {
          id: "utility-island",
          produces: ["U"],
          isTapped: false,
          isBasicLand: false,
          hasUtilityAbility: true,
        },
        {
          id: "basic-island",
          produces: ["U"],
          isTapped: false,
          isBasicLand: true,
        },
        {
          id: "basic-mountain",
          produces: ["R"],
          isTapped: false,
          isBasicLand: true,
        },
      ],
      { colored: { U: 1 }, generic: 1 },
    );
    expect(result.canPay).toBe(true);
    expect(result.tappedIds).toEqual(["basic-island", "basic-mountain"]);
  });

  it("finds exact colored mana matching without greedy false-negatives on overlapping duals", () => {
    const result = previewAutoTapMana(
      [
        {
          id: "watery-grave",
          produces: ["U", "B"],
          isTapped: false,
          isBasicLand: false,
        },
        {
          id: "mystic-sanctuary",
          produces: ["U"],
          isTapped: false,
          isBasicLand: false,
          hasUtilityAbility: true,
        },
        {
          id: "overgrown-tomb",
          produces: ["B", "G"],
          isTapped: false,
          isBasicLand: false,
        },
      ],
      { colored: { U: 1, B: 2 }, generic: 0 },
    );
    expect(result.canPay).toBe(true);
    expect(result.remainingUnpaid).toBe(0);
    expect(result.tappedIds.length).toBe(3);
    expect(new Set(result.tappedIds)).toEqual(
      new Set(["mystic-sanctuary", "watery-grave", "overgrown-tomb"]),
    );
  });

  it("resolves large 12-land 8-pip Commander mana bases immediately without combinatorial blowup", () => {
    const lands = Array.from({ length: 12 }, (_, idx) => ({
      id: `island-${idx}`,
      produces: ["U" as const],
      isTapped: false,
      isBasicLand: true,
    }));
    const started = performance.now();
    const result = previewAutoTapMana(lands, { colored: { U: 8 }, generic: 2 });
    const elapsedMs = performance.now() - started;
    expect(result.canPay).toBe(true);
    expect(result.tappedIds.length).toBe(10);
    expect(elapsedMs).toBeLessThan(50);
  });
});
