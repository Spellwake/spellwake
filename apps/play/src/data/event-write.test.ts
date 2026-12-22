import { expect, test } from "bun:test";
import { ApplicationApi } from "./application-api";

const event = "8b0ab1bc-8bf0-4159-b951-4d15ca766c1d";
const refused = { status: "fail", data: { body: "invalid" } };
const accepted = { status: "success", data: {
  id: "7b0ab1bc-8bf0-4159-b951-4d15ca766c1d", eventId: event,
  senderAccountId: null, kind: "message", body: "hello", createdAt: "2026-01-01T00:00:00Z",
} };

function chat(...replies: unknown[]) {
  const sent: { requestId?: string; body: string }[] = [];
  const api = ApplicationApi.create("https://api.example", async (_, init) => {
    sent.push(JSON.parse(String(init?.body)));
    return Response.json(replies.shift() ?? null);
  })!;
  return { sent, send: (signal?: AbortSignal) => api.sendEventChatMessage("session", event, "hello", signal) };
}

test("a lost event reply keeps the same receipt until acknowledged", async () => {
  const { sent, send } = chat(null, null, accepted, accepted);
  expect((await send()).status).toBe("error");
  expect((await send()).status).toBe("success");
  expect((await send()).status).toBe("success");
  expect(sent).toHaveLength(4);
  expect(sent[0]?.requestId).toBeTruthy();
  expect(sent[1]).toEqual(sent[0]);
  expect(sent[2]).toEqual(sent[0]);
  expect(sent[3]?.requestId).not.toBe(sent[0]?.requestId);
});

test("an ambiguous write never falls back to an unprotected request", async () => {
  const { sent, send } = chat(null, refused, accepted);
  expect((await send()).status).toBe("fail");
  expect(sent).toHaveLength(2);
  expect(sent[1]).toEqual(sent[0]);
});

test("only a definite rejection of the first envelope permits a legacy write", async () => {
  const { sent, send } = chat(refused, accepted);
  expect((await send()).status).toBe("success");
  expect(sent).toHaveLength(2);
  expect(sent[1]).toEqual({ body: "hello" });
});

test("aborting a write prevents background resubmission", async () => {
  const { sent, send } = chat(null, accepted);
  await send(AbortSignal.abort());
  expect(sent.length).toBeLessThanOrEqual(1);
});
