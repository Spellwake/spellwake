import { expect, test } from "bun:test";
import { createClient } from "@supabase/supabase-js";
import { announcementClient } from "./system-announcements";

const accountId = crypto.randomUUID();
const notice = {
  id: crypto.randomUUID(),
  title: "Crucible has rotated",
  kind: "rotation" as const,
  formatKey: "crucible",
  summary: "Check your decks before your next game.",
  printingId: null,
  publishAt: "2026-12-14T16:15:43.145331+00:00",
  effectiveAt: null,
};

function fixture(payload: unknown) {
  const calls: { url: string; body: unknown }[] = [];
  const client = createClient("http://127.0.0.1:55431", "fixture", {
    auth: { persistSession: false, autoRefreshToken: false },
    global: {
      fetch: Object.assign(
        async (input: RequestInfo | URL, options?: RequestInit) => {
          const url = String(input);
          calls.push({ url, body: JSON.parse(String(options?.body)) });
          return Response.json(payload);
        },
        { preconnect: fetch.preconnect },
      ),
    },
  });
  return { calls, service: announcementClient(client) };
}

test("reading the bounded pending page never consumes an announcement", async () => {
  const { calls, service } = fixture({ accountId, items: [notice] });
  expect(
    await service.pending(accountId, new AbortController().signal),
  ).toEqual({ accountId, items: [notice], olderIds: [] });
  expect(calls).toHaveLength(1);
  expect(calls[0]?.url).toEndWith("/rpc/read_my_system_announcements");
});

test("rejects a changed account or untrusted announcement data", async () => {
  for (const payload of [
    { accountId: crypto.randomUUID(), items: [notice] },
    { accountId, items: [{ ...notice, printingId: "https://example.com" }] },
    { accountId, items: [{ ...notice, kind: "game-invite" }] },
    { accountId, items: [{ ...notice, publishAt: "tomorrow" }] },
    { accountId, items: Array(11).fill(notice) },
  ]) {
    const { service } = fixture(payload);
    await expect(
      service.pending(accountId, new AbortController().signal),
    ).rejects.toThrow();
  }
});

test("receipts identify only the presented notice and the expected account", async () => {
  const { calls, service } = fixture(true);
  await service.acknowledge(accountId, notice.id);
  expect(calls[0]?.url).toEndWith("/rpc/acknowledge_system_announcement");
  expect(calls[0]?.body).toEqual({ p_account: accountId, p_id: notice.id });
  await expect(
    fixture(false).service.acknowledge(accountId, notice.id),
  ).rejects.toThrow();
});

test("card and set reveals retain identities and reject untrusted image sources", async () => {
  const printingId = crypto.randomUUID();
  const card = {
    action: "Banned" as const,
    name: "Nykthos, Shrine to Nyx",
    code: null,
    printingId,
  };
  const set = {
    action: "Rotated out" as const,
    code: "THS",
    name: "Theros",
    printingId: null,
  };
  const pending = (items: unknown[]) =>
    fixture({
      accountId,
      items: [
        { ...notice, reveal: { items, summaryInItems: true, brackets: false } },
      ],
    }).service.pending(accountId, new AbortController().signal);
  expect((await pending([card])).items[0]?.reveal?.items).toEqual([card]);
  expect((await pending([set])).items[0]?.reveal?.items).toEqual([set]);
  for (const bad of [
    { ...card, printingId: "https://example.com" },
    { ...set, code: "../../sets" },
    { ...card, action: "unknown" },
  ]) {
    await expect(pending([bad])).rejects.toThrow();
  }
});

test("dismissal sends the frozen update IDs including overflow in one request", async () => {
  const vote = {
    ...notice,
    id: crypto.randomUUID(),
    kind: "supply_vote",
    closesAt: "2026-12-25T00:00:00Z",
  };
  const items = [
    notice,
    vote,
    ...Array.from({ length: 8 }, () => ({
      ...notice,
      id: crypto.randomUUID(),
    })),
  ];
  const olderIds = [crypto.randomUUID(), crypto.randomUUID()];
  const pending = await fixture({ accountId, items, olderIds }).service.pending(
    accountId,
    new AbortController().signal,
  );
  expect(pending.items[1]?.closesAt).toBe(vote.closesAt);
  const receipts = fixture(true);
  const ids = [...pending.items.map((item) => item.id), ...pending.olderIds];
  await receipts.service.dismissBatch(accountId, ids);
  expect(receipts.calls).toHaveLength(1);
  expect(receipts.calls[0]?.url).toEndWith(
    "/rpc/acknowledge_system_announcement_batch",
  );
  expect(receipts.calls[0]?.body).toEqual({
    p_account: accountId,
    p_ids: [...items.map((item) => item.id), ...olderIds],
  });
  await expect(
    fixture(false).service.dismissBatch(accountId, ids),
  ).rejects.toThrow();
});
