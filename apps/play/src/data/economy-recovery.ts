/** Explicit recovery reuses the original immutable request; reload alone performs no I/O. */
import type {
  AccountSession,
  EconomyCommandDisposition,
} from "@spellwake/application-contracts";
import type { ApplicationServices } from "../auth/services";
import { ownerBearer } from "./account";
import { withAccountStorageLock } from "./account-storage";
import { recoverIntent, type RecoverableAction } from "./intent-recovery";
import type { IntentJournalAction, IntentJournal } from "./intent-journal";
import {
  createEconomyJournal,
  type ScopedEconomyIntent,
  type JournalIntent,
} from "./economy-journal";

type Errors = Extract<
  EconomyCommandDisposition,
  { state: "rejected" }
>["response"]["data"];
export type EconomyJournal = IntentJournal<ScopedEconomyIntent, Errors>;
type Owner = Exclude<AccountSession, { state: "needs_registration" }>;

/** SDK/network waits remain outside short owner locks; account/session closure fences every write. */
export async function recoverEconomyIntent(
  input: RecoverableAction<JournalIntent, ScopedEconomyIntent, Errors>,
  options: {
    journal: ReturnType<typeof createEconomyJournal>;
    owner: Owner;
    services: Pick<ApplicationServices, "api"> & {
      auth: Pick<ApplicationServices["auth"], "getSession">;
    };
    act: (
      action: IntentJournalAction<ScopedEconomyIntent, Errors>,
    ) => EconomyJournal | null;
    isCurrent: () => boolean;
    refresh: () => void | Promise<void>;
  },
): Promise<EconomyJournal> {
  const { journal, owner, services } = options;
  const changed = () =>
    new Error("Your account changed. Reopen the transaction.");
  if (
    journal.origin !== services.api.origin ||
    journal.accountId !== owner.accountId ||
    journal.subjectId !== owner.subjectId ||
    !options.isCurrent()
  )
    throw changed();
  const bearer = async () => {
    if (!options.isCurrent()) throw changed();
    const token = await ownerBearer(services, owner);
    if (!options.isCurrent()) throw changed();
    return token;
  };
  const maySend = () => {
    if (owner.state !== "active")
      throw new Error("This account cannot start another economic action.");
  };
  if (input.type === "submit") maySend();
  return recoverIntent(input, {
    key: journal.key,
    preserveAmbiguousWrite: true,
    build: (intent) => ({ subjectId: owner.subjectId, intent }),
    act: (action) =>
      withAccountStorageLock(journal.origin, journal.accountId, () => {
        if (!options.isCurrent()) throw changed();
        return options.act(action);
      }),
    abandon: (reason) => {
      // Preserve unresolved slots on transport/5xx errors so reload/Check Status
      // can recover a delayed commit; clear only on explicit server rejections ("fail").
      if (reason !== "fail") return;
      return withAccountStorageLock(journal.origin, journal.accountId, () => {
        if (!options.isCurrent()) return;
        try {
          window.localStorage.removeItem(journal.key);
        } catch {
          // Ignore storage unavailability when clearing an unapplied slot.
        }
        options.act({ type: "refresh" });
      });
    },
    send: async (command) => {
      if (command.subjectId !== owner.subjectId) throw changed();
      maySend();
      const token = await bearer();
      if (command.intent.kind === "listing_partial") {
        const { listingId, ...input } = command.intent.command;
        const reply = await services.api.buyListingPartial(
          token,
          listingId,
          input,
        );
        return reply.status === "success"
          ? { status: "success", data: { resourceId: reply.data.resourceId } }
          : reply;
      }
      if (command.intent.kind === "sealed_buy") {
        const reply = await services.api.buySealedProduct(
          token,
          command.intent.command,
        );
        return reply.status === "success"
          ? { status: "success", data: { resourceId: reply.data.operationId } }
          : reply;
      }
      return services.api.economyCommand(token, command.intent);
    },
    lookup: async (command) => {
      if (command.subjectId !== owner.subjectId) throw changed();
      if (command.intent.kind === "listing_partial") {
        const { listingId, ...input } = command.intent.command;
        const reply = await services.api.partialPurchaseReceipt(
          await bearer(),
          listingId,
          input,
        );
        if (reply.status !== "success") return reply;
        const receipt = reply.data;
        if (receipt.state === "accepted")
          return {
            status: "success",
            data: {
              state: "accepted",
              response: {
                status: "success",
                data: { resourceId: receipt.response.data.resourceId },
              },
            },
          };
        if (receipt.state === "rejected") {
          const errors = receipt.response.data;
          const data: Errors = errors.restriction
            ? { restriction: errors.restriction }
            : errors.account
              ? { account: "market accounts unavailable" }
              : errors.assets
                ? { assets: "market assets no longer available" }
                : { listing: "listing terms or state changed" };
          return {
            status: "success",
            data: { state: "rejected", response: { status: "fail", data } },
          };
        }
        return {
          status: "success",
          data: { state: receipt.state, response: null },
        };
      }
      if (command.intent.kind === "sealed_buy") {
        const reply = await services.api.sealedPurchaseReceipt(
          await bearer(),
          command.intent.command,
        );
        if (reply.status !== "success") return reply;
        const receipt = reply.data;
        if (receipt.state === "accepted")
          return {
            status: "success",
            data: {
              state: "accepted",
              response: {
                status: "success",
                data: { resourceId: receipt.response.data.operationId },
              },
            },
          };
        if (receipt.state === "rejected") {
          const errors = receipt.response.data;
          let data: Errors;
          if ("coins" in errors) data = { coins: "not enough available coins" };
          else if ("account" in errors)
            data = { account: "account unavailable" };
          else if ("price" in errors || "quote" in errors || "stock" in errors)
            data = { quote: "stock or price changed; request a new quote" };
          else data = { product: "product unavailable" };
          return {
            status: "success",
            data: { state: "rejected", response: { status: "fail", data } },
          };
        }
        return {
          status: "success",
          data: { state: receipt.state, response: null },
        };
      }
      return services.api.economyCommandDisposition(
        await bearer(),
        command.intent,
      );
    },
    refreshCurrent: async () => {
      await bearer();
      await options.refresh();
      if (!options.isCurrent()) throw changed();
    },
  });
}
