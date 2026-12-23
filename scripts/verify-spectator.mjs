// Run against an active private Kingdoms match created by the isolated lab.
import assert from "node:assert/strict";
import { localTable } from "./multiplayer-browser.mjs";

const project = process.env.SPELLWAKE_TEST_LAB_PROJECT;
assert.match(project, /^spellwake-audit-[a-f0-9]{24}$/);
assert.equal(process.env.SPELLWAKE_TEST_SUPABASE_PORT, "47481");
assert.equal(process.env.SPELLWAKE_TEST_API_PORT, "18109");
const match = process.argv[2];
assert.match(match, /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
await localTable(
  { count: 1, deck: false, prefix: "watch" },
  async ({ p, row, views, eventually, web, capture }) => {
    const path = web + "/spectate/" + match;
    await p.goto(path, { waitUntil: "commit" });
    for (let i = 0; i < 2; i++) {
      if (i) {
        views.delete(p);
        await p.reload({ waitUntil: "commit" });
      }
      await eventually(
        "authorized spectator view",
        () => row(p)?.players?.length === 6,
        390000,
      );
      const s = row(p);
      // This fixture watches the opening, before the Usurper swaps roles.
      assert(
        Number(s.throughEventSequence) <= 7,
        "expected the delayed opening",
      );
      assert.deepEqual(
        s.players.flatMap((u) => (u.kingdomsRole ? [u.kingdomsRole] : [])),
        ["king"],
      );
      for (const u of s.players)
        assert.equal(!!u.kingdomsRole, !!u.kingdomsRevealed);
      assert(
        !s.decisions.length && !s.actionOffers?.length && !s.castOffers?.length,
      );
      const hands = s.zones.filter((z) => z.zoneType === "hand");
      assert.equal(hands.length, 6);
      assert(hands.every((z) => z.objects));
      await p.locator("button[data-camera-seat]").first().waitFor();
      assert.equal(await p.locator("button[data-camera-seat]").count(), 6);
      await capture("visible-" + i);
      console.log(
        "PASS spectator",
        i,
        "position",
        s.throughEventSequence,
        "roles",
        s.players.map((u) => u.kingdomsRole ?? "hidden"),
      );
    }
  },
);
