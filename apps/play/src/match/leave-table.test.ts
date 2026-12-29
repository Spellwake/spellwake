import { expect, test } from "bun:test";
import { concedeAndLeave } from "./leave-table";

test("leaving waits for a live table and a confirmed concession", async () => {
  const calls: string[] = [];
  const table = {
    connectionState: "live" as const,
    commandPending: false,
    sendAction: async () => { calls.push("send"); },
    onLeave: () => { calls.push("leave"); },
  };
  expect(await concedeAndLeave({ ...table, connectionState: "reconnecting" })).toBe(false);
  expect(await concedeAndLeave({ ...table, commandPending: true })).toBe(false);
  expect(calls).toEqual([]);
  // The transport can drop after confirmation without sending the command.
  expect(await concedeAndLeave(table)).toBe(false);
  expect(calls).toEqual(["send"]);
  expect(await concedeAndLeave({
    ...table,
    async sendAction(action, accepted) {
      calls.push(action.kind);
      accepted?.();
    },
  })).toBe(true);
  expect(calls).toEqual(["send", "concede", "leave"]);
});
