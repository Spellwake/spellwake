export interface BlockerLocationLike {
  pathname: string;
  search: string;
  hash: string;
  state: unknown;
}

export type BlockerLike =
  | {
      state: "unblocked";
      reset?: undefined;
      proceed?: undefined;
      location?: undefined;
    }
  | {
      state: "blocked";
      reset: () => void;
      proceed: () => void;
      location: BlockerLocationLike;
    }
  | {
      state: "proceeding";
      reset?: undefined;
      proceed?: undefined;
      location: BlockerLocationLike;
    };

export interface SaveAndProceedOptions {
  onSave: () => Promise<boolean>;
  /**
   * Called when `onSave()` succeeded after an unblocking in-place navigation
   * (e.g., `/decks/new` replacing to `/decks/:id`) already cleared the router
   * blocker, so the user's original leave destination can still be completed.
   */
  onAlreadyUnblocked?: (location: BlockerLocationLike) => void;
  onSavingChange?: (saving: boolean) => void;
}

export interface UnsavedBlockerController {
  mount(): void;
  sync(blocker: BlockerLike): void;
  noteUnblockedNavigation(): void;
  unmount(): void;
  reset(): boolean;
  proceed(): boolean;
  saveAndProceed(options: SaveAndProceedOptions): Promise<boolean>;
}

function isInvalidBlockerTransitionError(error: unknown): boolean {
  return (
    error instanceof Error &&
    error.message.includes("Invalid blocker state transition")
  );
}

/**
 * Guards React Router's `useBlocker` transitions against stale closures,
 * double-clicks, modal close races, and async `onSave()` navigations that
 * unblock the router before React flushes its `startTransition` render.
 */
export function createUnsavedBlockerController(): UnsavedBlockerController {
  let current: BlockerLike = { state: "unblocked" };
  let handledBlocked: BlockerLike | null = null;
  let unblockedByNavigation: BlockerLike | null = null;
  let saveInFlight = false;
  let mounted = true;

  function readCurrent(): BlockerLike {
    return current;
  }

  function canActOn(blocker: BlockerLike): blocker is Extract<BlockerLike, { state: "blocked" }> {
    return (
      blocker.state === "blocked" &&
      handledBlocked !== blocker &&
      unblockedByNavigation !== blocker
    );
  }

  return {
    mount() {
      mounted = true;
    },

    sync(blocker) {
      current = blocker;
    },

    noteUnblockedNavigation() {
      if (current.state === "blocked") {
        unblockedByNavigation = current;
      }
    },

    unmount() {
      mounted = false;
    },

    reset() {
      if (!mounted || saveInFlight) return false;
      if (!canActOn(current)) return false;
      handledBlocked = current;
      try {
        current.reset();
        return true;
      } catch (error) {
        if (isInvalidBlockerTransitionError(error)) return false;
        throw error;
      }
    },

    proceed() {
      if (!mounted || saveInFlight) return false;
      if (!canActOn(current)) return false;
      handledBlocked = current;
      try {
        current.proceed();
        return true;
      } catch (error) {
        if (isInvalidBlockerTransitionError(error)) return false;
        throw error;
      }
    },

    async saveAndProceed({ onSave, onAlreadyUnblocked, onSavingChange }) {
      if (!mounted || saveInFlight) return false;
      if (!canActOn(current)) return false;

      const initial = current;
      const targetLocation = initial.location;
      saveInFlight = true;
      onSavingChange?.(true);

      let isSaved = false;
      try {
        isSaved = Boolean(await onSave());
      } catch {
        isSaved = false;
      } finally {
        saveInFlight = false;
        if (mounted) onSavingChange?.(false);
      }

      if (!mounted) return false;

      const latest = readCurrent();
      const userDismissed = handledBlocked === initial;

      if (isSaved) {
        if (canActOn(latest)) {
          handledBlocked = latest;
          try {
            latest.proceed();
            return true;
          } catch (error) {
            if (!isInvalidBlockerTransitionError(error)) throw error;
            if (!userDismissed) onAlreadyUnblocked?.(targetLocation);
            return true;
          }
        }
        // If `onSave()` itself performed an allowed navigation (e.g. replacing
        // `/decks/new` with `/decks/:id`), the blocker is already unblocked
        // even though the user never dismissed the leave prompt.
        if (
          !userDismissed &&
          (latest.state === "unblocked" || unblockedByNavigation === latest)
        ) {
          onAlreadyUnblocked?.(targetLocation);
          return true;
        }
        return false;
      }

      if (canActOn(latest)) {
        handledBlocked = latest;
        try {
          latest.reset();
        } catch (error) {
          if (!isInvalidBlockerTransitionError(error)) throw error;
        }
      }
      return false;
    },
  };
}
