import { expect, test } from "bun:test";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { gameResult, type GameRow } from "./game-result";
import { participantRole } from "./kingdoms";
import { previewSnapshot } from "./preview-table";
import { viewingSnapshot } from "./replay-sources";
import { publicSeatRole } from "./seat-counters";
import { layoutTable } from "./table-model";

const table = previewSnapshot(6);
const opening = ["king", "knight", "bandit", "bandit", "assassin", "usurper"] as const;
const swapped = ["usurper", "knight", "bandit", "bandit", "assassin", "king"] as const;

function projection(
  viewer: number,
  roles: typeof opening | typeof swapped,
  revealed: number[],
  departed: number[] = [],
): PlayerSnapshot {
  return {
    ...table,
    viewerSeatId: table.players[viewer]!.seatId,
    players: table.players.map((seat, index) => ({
      ...seat,
      eliminated: departed.includes(index),
      kingdomsRole: viewer === index || revealed.includes(index) ? roles[index] : undefined,
      kingdomsRevealed: revealed.includes(index),
    })),
  };
}

test("live and replay keep the active viewer's role beside their hand across camera and crown changes", () => {
  for (const viewer of opening.keys()) {
    for (const { roles, revealed, departed } of [
      { roles: opening, revealed: [0], departed: [] },
      { roles: swapped, revealed: [0, 5], departed: [] },
      { roles: swapped, revealed: [0, 2, 5], departed: [2] },
    ]) {
      const state = projection(viewer, roles, revealed, departed);
      const owner = state.players[viewer]!;
      const expected = owner.eliminated ? undefined : {
        seatId: owner.seatId, role: roles[viewer]!, revealed: revealed.includes(viewer),
      };
      for (const frame of [state, viewingSnapshot(state)]) {
        const role = participantRole(frame, false);
        expect(role).toEqual(expected);
        expect(participantRole(frame, true)).toBeUndefined();
        const camera = table.players[(viewer + 1) % opening.length]!.seatId;
        const { placements } = layoutTable(frame, { kind: "seat", seatId: camera }, {
          width: 1440, height: 900, showRoleCard: !!role,
        });
        expect(placements.filter(p => p.roleCard).map(p => p.seatId))
          .toEqual(owner.eliminated ? [] : [owner.seatId]);
        for (const [index, player] of frame.players.entries())
          expect(publicSeatRole(player, frame.archenemy))
            .toBe(revealed.includes(index) ? roles[index] : undefined);
      }
    }
  }
});

test("a fallen Bandit shares the win, and rewinding the reveal hides opponents again", () => {
  const winners = [table.players[2]!.seatId, table.players[3]!.seatId];
  const game: GameRow = {
    id: table.basis.gameId, contextId: null, gameIndex: "0", state: "completed", acceptedRevision: "7",
    result: { id: "44444444-4444-4444-8444-444444444444", outcome: "win",
      winnerSeatIds: winners, endReason: "native_concession" },
  };
  for (const viewer of opening.keys()) {
    const end = projection(viewer, swapped, [0, 1, 2, 3, 4, 5], [2, 5]);
    expect(gameResult(game, end)?.outcome).toBe(swapped[viewer] === "bandit" ? "won" : "lost");
    expect(viewingSnapshot(end).players.map(p => publicSeatRole(p, end.archenemy))).toEqual([...swapped]);
    const start = viewingSnapshot(projection(viewer, opening, [0]));
    expect(start.players.map(p => publicSeatRole(p, start.archenemy)))
      .toEqual(["king", undefined, undefined, undefined, undefined, undefined]);
    expect(participantRole(start, false)?.role).toBe(opening[viewer]);
  }
});
