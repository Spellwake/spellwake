import assert from "node:assert/strict";
import { isDeepStrictEqual } from "node:util";

// Listen before the last click. Ignore earlier reads that may still be in flight.
export async function expectCombatRead(page, snapshot, response, click, canSubmit = true) {
  const { basis, viewerSeatId } = snapshot;
  const { decision } = snapshot.decisions.find(d => d.respondingSeatIds.includes(viewerSeatId));
  const action = { kind: "choose", decision, response };
  const [reply] = await Promise.all([
    page.waitForResponse(result =>
      result.url().endsWith("/v1/games/" + basis.gameId + "/combat-probe") &&
      result.request().method() === "POST" &&
      isDeepStrictEqual(result.request().postDataJSON()?.command?.action, action)),
    click(),
  ]);
  const query = reply.request().postDataJSON();
  const { requestId } = query.command;
  assert(requestId);
  assert.deepEqual(query, { viewerSeatId, command: { basis, requestId, action } });
  assert.equal(reply.status(), 200);
  assert.deepEqual(await reply.json(), {
    status: "success", data: { basis, viewerSeatId, requestId, decision, canSubmit },
  });
  console.log("PASS combat read", response.kind, basis.revision, response.assignments.length, canSubmit);
}
