import type { CommandAck } from "@spellwake/application-contracts";
import type { ApiResponse } from "./application-api";
import type {
  IntentDisposition,
  IntentJournal,
  IntentJournalAction,
} from "./intent-journal";

export class RejectedIntentError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "RejectedIntentError";
  }
}

export type RecoverableAction<Draft, Command, Errors> =
  | {
      type: "submit";
      expected: IntentJournal<Command, Errors> | null;
      draft: Draft;
    }
  | {
      type: "recover";
      expected: IntentJournal<Command, Errors>;
      /** When true, only checks the prior attempt's disposition instead of re-sending an unknown one. */
      checkOnly?: boolean;
    };

/** Exact immutable attempts are serialized under one durable slot, independent of domain dispatch. */
export async function recoverIntent<Draft, Command, Errors>(
  input: RecoverableAction<Draft, Command, Errors>,
  options: {
    key: string;
    preserveAmbiguousWrite?: boolean;
    build: (draft: Draft) => Command;
    act: (
      action: IntentJournalAction<Command, Errors>,
    ) => Promise<IntentJournal<Command, Errors> | null>;
    /** Clears an unapplied or definitively rejected attempt when its error shape cannot be stored. */
    abandon?: (reason?: "fail" | "error") => Promise<void> | void;
    send: (command: Command) => Promise<ApiResponse<CommandAck>>;
    lookup: (
      command: Command,
    ) => Promise<ApiResponse<IntentDisposition<Errors>>>;
    refreshCurrent: () => Promise<void>;
  },
): Promise<IntentJournal<Command, Errors>> {
  // Forms can change while the exclusive lock is being acquired.
  const requested = structuredClone(input);
  if (!navigator.locks)
    throw new Error("Saving isn’t supported in this browser.");
  return navigator.locks.request(options.key, async () => {
    let saved: IntentJournal<Command, Errors> | null;
    if (requested.type === "submit") {
      saved = await options.act({
        type: "prepare",
        expected: requested.expected,
        command: options.build(requested.draft),
      });
    } else {
      saved = await options.act({ type: "refresh" });
      if (JSON.stringify(saved) !== JSON.stringify(requested.expected))
        throw new Error("This changed in another window. Reload and retry.");
    }
    if (!saved) {
      const latest = await options.act({ type: "refresh" });
      if (latest) {
        await options.refreshCurrent();
        throw new Error(
          latest.state === "unresolved"
            ? "A previous save is still finishing. Try again."
            : "This changed in another window. Reload and retry.",
        );
      }
      throw new Error("Couldn’t save right now. Try again.");
    }
    const command = saved.command;
    const observe = async (disposition: IntentDisposition<Errors>) => {
      const confirmed = await options.act({
        type: "observe",
        command,
        disposition,
      });
      if (!confirmed)
        throw new Error("Couldn’t confirm the save. Try again.");
      return confirmed;
    };
    const send = async () => {
      const response = await options.send(command);
      if (response.status === "success")
        return observe({ state: "accepted", response });
      const disposition = await options.lookup(command);
      if (disposition.status === "success") {
        if (disposition.data.state === "unknown") {
          // Economic writes can still commit after a timeout and an early receipt miss.
          if (options.preserveAmbiguousWrite && response.status === "error") return saved;
          const fallbackErrors =
            response.status === "fail"
              ? response.data
              : {
                  request:
                    response.message ||
                    "Couldn’t save right now. Try again.",
                };
          const settled = await options.act({
            type: "observe",
            command,
            disposition: {
              state: "rejected",
              response: { status: "fail", data: fallbackErrors as Errors },
            },
          });
          if (settled) return settled;
          // The server confirmed no receipt was recorded; clear the unapplied slot so future saves are not blocked.
          await options.abandon?.(response.status);
          if (response.status === "fail") {
            const detail =
              response.data && typeof response.data === "object"
                ? Object.values(response.data as Record<string, unknown>).find(
                    (v): v is string =>
                      typeof v === "string" && v.trim().length > 0,
                  )
                : null;
            throw new RejectedIntentError(
              detail || "Couldn’t save right now. Try again.",
            );
          }
          throw new Error(
            response.message || "Couldn’t save right now. Try again.",
          );
        }
        return observe(disposition.data);
      }
      // If both send and lookup returned client rejections ("fail"), the server rejected the request shape
      // before writing state; clear the slot so this attempt never traps subsequent saves.
      if (response.status === "fail" && disposition.status === "fail") {
        await options.abandon?.();
        throw new Error("Couldn’t save right now. Try again.");
      }
      throw new Error("Couldn’t reach the server. Try again.");
    };
    let result = saved;
    if (saved.state === "unresolved") {
      if (requested.type === "recover") {
        const disposition = await options.lookup(command);
        if (disposition.status !== "success") {
          if (disposition.status === "fail") {
            await options.abandon?.();
            throw new Error("Couldn’t save right now. Try again.");
          }
          throw new Error("Couldn’t reach the server. Try again.");
        }
        if (disposition.data.state === "unknown") {
          if (requested.checkOnly) {
            await options.abandon?.();
            return saved;
          }
          result = await send();
        } else {
          result = await observe(disposition.data);
        }
      } else result = await send();
    }
    if (result.state === "unresolved")
      throw new Error("Still saving. Try again in a moment.");
    // Each domain rechecks the initiating session before refreshing current UI.
    await options.refreshCurrent();
    return result;
  });
}
