import { describe, expect, test } from "bun:test";
import { createMemoryRouter } from "react-router-dom";
import {
  createUnsavedBlockerController,
  type BlockerLike,
  type BlockerLocationLike,
} from "./unsaved-blocker";

const targetShelf: BlockerLocationLike = {
  pathname: "/open-play/decks",
  search: "",
  hash: "",
  state: null,
};

function makeBlocked(overrides?: {
  onProceed?: () => void;
  onReset?: () => void;
  location?: BlockerLocationLike;
}): Extract<BlockerLike, { state: "blocked" }> {
  return {
    state: "blocked",
    location: overrides?.location ?? targetShelf,
    proceed: overrides?.onProceed ?? (() => {}),
    reset: overrides?.onReset ?? (() => {}),
  };
}

describe("createUnsavedBlockerController", () => {
  test("ignores double-click on proceed or reset before React re-renders", () => {
    const controller = createUnsavedBlockerController();
    let proceedCalls = 0;
    let resetCalls = 0;
    const blocked = makeBlocked({
      onProceed: () => {
        proceedCalls += 1;
        if (proceedCalls > 1) {
          throw new Error(
            "Invalid blocker state transition: unblocked -> proceeding",
          );
        }
      },
      onReset: () => {
        resetCalls += 1;
      },
    });

    controller.sync(blocked);
    expect(controller.proceed()).toBe(true);
    expect(controller.proceed()).toBe(false);
    expect(controller.reset()).toBe(false);
    expect(proceedCalls).toBe(1);
    expect(resetCalls).toBe(0);
  });

  test("ignores proceed and reset when blocker is unblocked or proceeding", () => {
    const controller = createUnsavedBlockerController();
    controller.sync({ state: "unblocked" });
    expect(controller.proceed()).toBe(false);
    expect(controller.reset()).toBe(false);

    controller.sync({ state: "proceeding", location: targetShelf });
    expect(controller.proceed()).toBe(false);
    expect(controller.reset()).toBe(false);
  });

  test("saveAndProceed proceeds once when still blocked after async save", async () => {
    const controller = createUnsavedBlockerController();
    let proceedCalls = 0;
    const savingStates: boolean[] = [];

    controller.sync(
      makeBlocked({
        onProceed: () => {
          proceedCalls += 1;
        },
      }),
    );

    const result = await controller.saveAndProceed({
      onSave: async () => {
        // Second click while save is in flight is ignored.
        expect(controller.proceed()).toBe(false);
        expect(controller.reset()).toBe(false);
        return true;
      },
      onSavingChange: (saving) => savingStates.push(saving),
    });

    expect(result).toBe(true);
    expect(proceedCalls).toBe(1);
    expect(savingStates).toEqual([true, false]);
  });

  test("saveAndProceed resets only if still blocked when save fails or rejects", async () => {
    const controller = createUnsavedBlockerController();
    let resetCalls = 0;
    controller.sync(
      makeBlocked({
        onReset: () => {
          resetCalls += 1;
        },
      }),
    );

    const failed = await controller.saveAndProceed({
      onSave: async () => false,
    });
    expect(failed).toBe(false);
    expect(resetCalls).toBe(1);

    // Next blocked navigation where save throws after blocker was already unblocked.
    let secondResetCalls = 0;
    controller.sync(
      makeBlocked({
        onReset: () => {
          secondResetCalls += 1;
        },
      }),
    );
    const threw = await controller.saveAndProceed({
      onSave: async () => {
        controller.sync({ state: "unblocked" });
        throw new Error("network error");
      },
    });
    expect(threw).toBe(false);
    expect(secondResetCalls).toBe(0);
  });

  test("saveAndProceed does not call stale proceed when onSave unblocks via navigation (sync or async)", async () => {
    const controller = createUnsavedBlockerController();
    let staleProceedCalled = false;
    const fallbacks: BlockerLocationLike[] = [];

    controller.sync(
      makeBlocked({
        onProceed: () => {
          staleProceedCalled = true;
          throw new Error(
            "Invalid blocker state transition: unblocked -> proceeding",
          );
        },
      }),
    );

    const result = await controller.saveAndProceed({
      onSave: async () => {
        // Simulates `navigate("/decks/:newId", { replace: true })` unblocking
        // the router BEFORE React flushes its startTransition render.
        controller.noteUnblockedNavigation();
        return true;
      },
      onAlreadyUnblocked: (loc) => {
        fallbacks.push(loc);
      },
    });

    expect(result).toBe(true);
    expect(staleProceedCalled).toBe(false);
    expect(fallbacks).toEqual([targetShelf]);
  });

  test("handles Invalid blocker state transition thrown by a stale router blocker gracefully", async () => {
    const controller = createUnsavedBlockerController();
    const fallbacks: BlockerLocationLike[] = [];

    controller.sync(
      makeBlocked({
        onProceed: () => {
          throw new Error(
            "Invalid blocker state transition: unblocked -> proceeding",
          );
        },
      }),
    );

    const result = await controller.saveAndProceed({
      onSave: async () => true,
      onAlreadyUnblocked: (loc) => {
        fallbacks.push(loc);
      },
    });

    expect(result).toBe(true);
    expect(fallbacks).toEqual([targetShelf]);
  });

  test("remains active across React Strict Mode mount -> unmount -> mount cycle and ignores post-unmount resolution", async () => {
    const controller = createUnsavedBlockerController();
    controller.mount();
    controller.unmount();
    controller.mount();

    let proceedCalls = 0;
    let resolveSave!: (value: boolean) => void;
    const savePromise = new Promise<boolean>((resolve) => {
      resolveSave = resolve;
    });

    controller.sync(
      makeBlocked({
        onProceed: () => {
          proceedCalls += 1;
        },
      }),
    );

    const savingStates: boolean[] = [];
    const pending = controller.saveAndProceed({
      onSave: () => savePromise,
      onSavingChange: (s) => savingStates.push(s),
    });

    controller.unmount();
    resolveSave(true);
    expect(await pending).toBe(false);
    expect(proceedCalls).toBe(0);
    expect(savingStates).toEqual([true]);
  });

  test("real React Router memory router: saving /decks/new while leaving never throws unblocked -> proceeding", async () => {
    const router = createMemoryRouter(
      [
        { path: "/decks/:deckId", element: null },
        { path: "/open-play/decks", element: null },
      ],
      { initialEntries: ["/decks/new"] },
    );

    const controller = createUnsavedBlockerController();
    const blockerKey = "builder-shell";
    let isLeaving = false;

    const getBlocker = () =>
      router.getBlocker(
        blockerKey,
        ({ currentLocation, nextLocation, historyAction }) => {
          if (isLeaving || currentLocation.pathname === nextLocation.pathname) {
            controller.noteUnblockedNavigation();
            return false;
          }
          const savedDeckId = (nextLocation.state as { savedDraftDeckId?: unknown } | null)
            ?.savedDraftDeckId;
          const opensSavedDeck =
            historyAction === "REPLACE" &&
            typeof savedDeckId === "string" &&
            nextLocation.pathname === `/decks/${savedDeckId}`;
          if (opensSavedDeck) {
            controller.noteUnblockedNavigation();
            return false;
          }
          return true;
        },
      );

    // 1. Register blocker and trigger a blocked navigation away from /decks/new.
    controller.sync(getBlocker() as BlockerLike);
    await router.navigate("/open-play/decks");
    const blocked = router.state.blockers.get(blockerKey);
    expect(blocked?.state).toBe("blocked");
    controller.sync(blocked as BlockerLike);

    // 2. Save & Leave: onSave replaces /decks/new -> /decks/saved-42, which
    //    unblocks React Router synchronously before React would re-render.
    const saved = await controller.saveAndProceed({
      onSave: async () => {
        await router.navigate("/decks/saved-42", {
          replace: true,
          state: { savedDraftDeckId: "saved-42" },
        });
        return true;
      },
      onAlreadyUnblocked: (loc) => {
        isLeaving = true;
        void router.navigate(loc.pathname, { state: loc.state });
      },
    });

    expect(saved).toBe(true);
    expect(router.state.location.pathname).toBe("/open-play/decks");
    router.dispose();
  });

  test("real React Router memory router: double-clicking Discard never throws unblocked -> proceeding", async () => {
    const router = createMemoryRouter(
      [
        { path: "/decks/:deckId", element: null },
        { path: "/open-play/decks", element: null },
      ],
      { initialEntries: ["/decks/deck-1"] },
    );

    const controller = createUnsavedBlockerController();
    const blockerKey = "builder-shell";

    controller.sync(
      router.getBlocker(
        blockerKey,
        ({ currentLocation, nextLocation }) =>
          currentLocation.pathname !== nextLocation.pathname,
      ) as BlockerLike,
    );

    await router.navigate("/open-play/decks");
    const blocked = router.state.blockers.get(blockerKey);
    expect(blocked?.state).toBe("blocked");
    controller.sync(blocked as BlockerLike);

    // Two synchronous clicks before React syncs the updated blocker state.
    expect(() => {
      expect(controller.proceed()).toBe(true);
      expect(controller.proceed()).toBe(false);
    }).not.toThrow();

    expect(router.state.location.pathname).toBe("/open-play/decks");
    router.dispose();
  });
});
