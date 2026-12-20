import { expect, test } from "bun:test";
import { recentReportMessageIds } from "./report-messages";

test("reports keep the latest ten matching chat messages in order", () => {
  const messages = Array.from({ length: 13 }, (_, i) => ({
    id: String(i),
    sender: "reported",
    kind: "message",
  }));
  const chat = [
    ...messages,
    { id: "13", sender: "other", kind: "message" },
    { id: "14", sender: "reported", kind: "system" },
    messages[12]!,
  ];
  const ids = recentReportMessageIds(
    chat,
    (m) => m.kind === "message" && m.sender === "reported",
  );
  expect(ids).toEqual(messages.slice(3).map((m) => m.id));
  expect(recentReportMessageIds(chat, () => false)).toEqual([]);
  expect(recentReportMessageIds([], () => true)).toEqual([]);
});
