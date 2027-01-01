import { describe, expect, test } from "bun:test";
import { PerspectiveCamera, Vector3 } from "three";
import { dicePlacement, dieRadii, tablePieces } from "./table-dice-layout";
import { MAT_CENTER, THREE_SEAT_GAP } from "./table-dimensions";
import { seatLanes } from "./seat-seals-3d";
import {
  alignedRowDepth,
  alignPileBases,
  dragTable,
  frameTable,
  planGlide,
  sampleGlide,
  tablePoint,
  type TablePose,
} from "./table-camera";

const desktop = { width: 1536, height: 960 };
const fov = 24;
function mats(count: number) {
  return Array.from({ length: count }, (_, index) => ({
    seatId: String(index),
    isViewer: index === 0,
    cx: (Math.floor(index / 2) - (count / 2 - 1) * 0.5) * (count === 6 ? 20.74 + THREE_SEAT_GAP : 21.92),
    cz: (index % 2 ? -1 : 1) * MAT_CENTER,
    mw: 20.74,
    mh: 12.1,
  }));
}
function projection(pose: TablePose, stage = desktop) {
  const { width, height } = stage;
  const camera = new PerspectiveCamera(fov, width / height, 1.5, 1024);
  camera.position.set(
    pose.x,
    pose.distance * Math.cos(pose.pitch),
    pose.z + pose.distance * Math.sin(pose.pitch),
  );
  camera.lookAt(pose.x, 0, pose.z);
  camera.updateMatrixWorld(true);
  return (x: number, z: number, y = 0) => {
    const image = new Vector3(x, y, z).project(camera);
    return {
      x: ((image.x + 1) * width) / 2,
      y: ((1 - image.y) * height) / 2,
      depth: image.z,
    };
  };
}
function frame(n: number, id: string | null) {
  return frameTable(
    mats(n),
    {
      stage: desktop,
      focusedSeatId: id,
      tilted: id !== null,
      clearBottom: 160,
    },
    fov,
  );
}

describe("fixed-compass tabletop camera", () => {
  test("full size corner dice stay in frame at the middle seat and both ends", () => {
    const seats = mats(6);
    for (const stage of [desktop, { width: 390, height: 844 }, { width: 1440, height: 854 }]) {
      for (const room of ["floating-islands", "vampire-study", "the-glasshouse"]) {
        for (const seat of seats) {
          const view = { stage, focusedSeatId: seat.seatId, tilted: true };
          const project = projection(frameTable(seats, view, fov, room), stage);
          const place = dicePlacement(room, seat, false, seats);
          for (const key of tablePieces) {
            const { x, z } = place(key);
            const radius = dieRadii[key];
            for (const sign of [-1, 1]) {
              const pos = project(x + sign * radius, z + radius, radius * 2);
              expect(pos.x).toBeGreaterThan(0);
              expect(pos.x).toBeLessThan(stage.width);
            }
          }
        }
      }
    }
  });

  test("exile and a sideways graveyard align with their library's base at every seat", () => {
    const seats = mats(6);
    for (const focusedSeatId of ["0", "1", null]) {
      const pose = frame(6, focusedSeatId);
      const project = projection(pose);
      const rows = seats.flatMap(({ seatId, cz, mh }, i) => {
        const sign = Math.sign(cz);
        const rowZ = cz + sign * 4.075 * mh / 14;
        const halfDepth = (i % 2 ? 3.49 : 3.65) * mh / 28;
        const short = (i % 2 ? 2.5 : 2.62) * mh / 28;
        return [
          { seatId, kind: "graveyard" as const, face: {
            rowZ: rowZ + sign * 0.515 * mh / 14, faceY: 0.183 + i * 0.05, halfDepth: short, offsetZ: 0,
          } },
          { seatId, kind: "exile" as const, face: { rowZ, faceY: 0.151, halfDepth, offsetZ: 0 } },
          { seatId, kind: "library" as const, face: { rowZ, faceY: 0.49 - i * 0.05, halfDepth, offsetZ: 0 } },
        ];
      });
      if (focusedSeatId === "1") rows.reverse();
      alignPileBases(rows);
      for (const [i, mat] of seats.entries()) {
        const sign = Math.sign(mat.cz);
        const rowZ = mat.cz + sign * 4.075 * mat.mh / 14;
        const half = (i % 2 ? 3.49 : 3.65) * mat.mh / 28;
        const short = (i % 2 ? 2.5 : 2.62) * mat.mh / 28;
        const baseZ = alignedRowDepth(pose, rowZ, 0.175, 0.49 - i * 0.05, half);
        const edge = (kind: "library" | "graveyard" | "exile", side: number) => {
          const { face } = rows.find(r => r.kind === kind && r.seatId === mat.seatId)!;
          const z = alignedRowDepth(pose, face.rowZ, 0.175, face.faceY, face.halfDepth) + face.offsetZ;
          return project(mat.cx, z + side * (kind === "graveyard" ? short : half), 0.175).y;
        };
        expect(edge("library", sign)).toBeCloseTo(project(mat.cx, baseZ + sign * half, 0.175).y, 6);
        expect(edge("graveyard", sign)).toBeCloseTo(edge("library", sign), 6);
        expect(edge("exile", sign)).toBeCloseTo(edge("library", sign), 6);
        expect(edge("exile", -sign)).toBeCloseTo(edge("library", -sign), 6);
      }
    }
  });

  test("planar and scheme discard recesses align with their shared deck base", () => {
    const pose = frame(2, "0");
    const project = projection(pose);
    const halfDepth = 1.1;
    const rows = [
      { seatId: "planar", kind: "exile" as const, face: { rowZ: 0, faceY: 0.151, halfDepth, offsetZ: 0 } },
      { seatId: "planar", kind: "library" as const, face: { rowZ: 0, faceY: 0.62, halfDepth, offsetZ: 0 } },
      { seatId: "planar", kind: "graveyard" as const, face: { rowZ: 0, faceY: 0.19, halfDepth, offsetZ: 0 } },
    ];
    alignPileBases(rows);
    const baseZ = alignedRowDepth(pose, 0, 0.175, 0.62, halfDepth);
    for (const row of rows) {
      const z = alignedRowDepth(pose, row.face.rowZ, 0.175, row.face.faceY, row.face.halfDepth) + row.face.offsetZ;
      expect(z).toBeCloseTo(baseZ, 6);
      expect(project(0, z - halfDepth, 0.175).y).toBeCloseTo(project(0, baseZ - halfDepth, 0.175).y, 6);
      expect(project(0, z + halfDepth, 0.175).y).toBeCloseTo(project(0, baseZ + halfDepth, 0.175).y, 6);
    }
  });

  test("the library and overlapping lands share a projected centerline", () => {
    for (const stage of [desktop, { width: 390, height: 844 }, { width: 844, height: 390 }]) {
      const seats = mats(2);
      for (const focusedSeatId of ["0", "1", null]) {
        const pose = frameTable(seats, { stage, focusedSeatId, tilted: focusedSeatId !== null }, fov);
        const project = projection(pose, stage);
        for (const mat of seats) {
          const rowZ = mat.cz + Math.sign(mat.cz) * 4.075 * mat.mh / 14;
          const center = project(0, rowZ, 0.175).y;
          // Recess, single card, full deck, overlapping and tapped lands.
          for (const [faceY, span] of [
            [0.1, 2.62], [0.183, 3.65], [0.49, 3.65], [0.28, 3.65 * 0.88], [0.41, 2.62 * 0.68],
          ] as const) {
            const halfDepth = span * mat.mh / 28;
            const z = alignedRowDepth(pose, rowZ, 0.175, faceY, halfDepth);
            const top = project(0, z - halfDepth, faceY).y;
            const bottom = project(0, z + halfDepth, faceY).y;
            expect((top + bottom) / 2).toBeCloseTo(center, 6);
            expect(Math.abs(z - mat.cz) + halfDepth).toBeLessThan(mat.mh / 2);
          }
        }
      }
    }
  });

  test("opening frame includes each seat and keeps visits and overview independent", () => {
    for (const count of [4, 6]) {
      const seats = mats(count);
      const view = {
        stage: desktop,
        focusedSeatId: "0",
        tilted: true,
        clearTop: 96,
        clearBottom: 160,
        openingFrame: true,
      };
      const opening = frameTable(seats, view, fov);
      expect(opening.overview).toBeFalse();
      expect(opening.distance).toBeGreaterThan(frame(count, "0").distance);
      const project = projection(opening);
      for (const mat of seats) {
        const extent = mat.mh / 2 + (mat.isViewer ? 2.12 : 7.44);
        for (const side of [-1, 1]) {
          const x = mat.cx + (side * mat.mw) / 2;
          const z = mat.cz + Math.sign(mat.cz) * extent;
          for (const y of [0, 0.86]) {
            const corner = project(x, z, y);
            expect(corner.x).toBeGreaterThan(0);
            expect(corner.x).toBeLessThan(desktop.width);
            expect(corner.y).toBeGreaterThanOrEqual(view.clearTop);
            expect(corner.y).toBeLessThanOrEqual(desktop.height - view.clearBottom);
          }
        }
      }
      for (const other of [
        { ...view, focusedSeatId: "1" },
        { ...view, tilted: false },
      ]) {
        expect(frameTable(seats, other, fov)).toEqual(
          frameTable(seats, { ...other, openingFrame: false }, fov),
        );
      }
    }
  });

  test("upright openings center the viewer and the opposing column", () => {
    const stage = { width: 390, height: 844 };
    const seats = mats(4);
    const view = {
      stage, focusedSeatId: "0", tilted: true, clearTop: 90,
      clearBottom: 145, openingFrame: true,
    };
    const opening = frameTable(seats, view, fov);
    const project = projection(opening, stage);
    for (const mat of seats.slice(0, 2)) {
      const { sealX, z } = seatLanes(mat);
      const seal = project(sealX, z);
      expect(seal.x).toBeCloseTo(stage.width / 2);
      expect(seal.y).toBeGreaterThan(view.clearTop);
      expect(seal.y).toBeLessThan(stage.height - view.clearBottom);
    }
  });

  test("home fits both duel mats, visiting a single seat brings it closer", () => {
    const home = frame(2, "0"),
      visit = frame(2, "1"),
      overview = frame(2, null);
    expect((home.pitch * 180) / Math.PI).toBeCloseTo(50);
    expect((visit.pitch * 180) / Math.PI).toBeCloseTo(35);
    expect((overview.pitch * 180) / Math.PI).toBeCloseTo(4);
    // Measure the actual size of the opponent’s mat on screen. Pitch and
    // target offsets change the apparent scale independently of distance.
    const farMatWidth = (pose: TablePose) => {
      const project = projection(pose);
      return project(10.37, -6).x - project(-10.37, -6).x;
    };
    expect(farMatWidth(visit)).toBeGreaterThan(farMatWidth(home) * 1.15);
    expect(farMatWidth(home)).toBeGreaterThan(farMatWidth(overview) * 1.1);
    expect(visit.z).toBeLessThan(0);
    expect(projection(visit)(0, -6).x).toBeCloseTo(desktop.width / 2);
  });
  test("projected corners stay between the HUD and hand, with reversible mat picks", () => {
    for (const stage of [
      desktop,
      { width: 320, height: 844 },
      { width: 736, height: 360 },
    ]) {
      const clearTop = Math.min(96, stage.height * 0.18),
        clearBottom = Math.min(170, stage.height * 0.2);
      for (const n of [2, 4, 6]) {
        const seats = mats(n);
        for (const id of [null, ...seats.map((m) => m.seatId)]) {
          const pose = frameTable(
            seats,
            {
              stage,
              focusedSeatId: id,
              tilted: id !== null,
              clearTop,
              clearBottom,
            },
            fov,
          );
          const project = projection(pose, stage);
          for (const mat of seats) {
            if (id !== null && !(n === 2 && id === "0") && id !== mat.seatId)
              continue;
            const ends = [-mat.mh / 2, mat.mh / 2];
            // The local fan is in screen space. Its seat needs room for
            // the seal. Remote fans extend beyond the back of each mat.
            const reach = mat.isViewer
              ? 2.12
              : n === 2 && id === "0"
                ? 2.92
                : id === null || mat.cz > 0
                  ? 7.44
                  : 6.28;
            ends.push(Math.sign(mat.cz) * (mat.mh / 2 + reach));
            for (const dx of [-mat.mw / 2, mat.mw / 2])
              for (const dz of ends)
                for (const y of [0, 0.86]) {
                  const p = project(mat.cx + dx, mat.cz + dz, y);
                  expect(p.depth).toBeLessThan(1);
                  expect(p.x).toBeGreaterThan(0);
                  expect(p.x).toBeLessThan(stage.width);
                  expect(p.y).toBeGreaterThanOrEqual(clearTop);
                  expect(p.y).toBeLessThanOrEqual(stage.height - clearBottom);
                  if (y === 0) {
                    const hit = tablePoint(pose, stage, fov, p.x, p.y);
                    expect(hit.x).toBeCloseTo(mat.cx + dx, 6);
                    expect(hit.z).toBeCloseTo(mat.cz + dz, 6);
                  }
                }
          }
        }
      }
    }
  });
  test("seals clear the land row and each pet occupies its own top-right corner", () => {
    for (const mat of mats(6)) {
      const { sealX, petX, z, petZ } = seatLanes(mat);
      expect(sealX).toBe(mat.cx);
      expect(Math.sign(z)).toBe(Math.sign(mat.cz));
      const edge = mat.cz + (Math.sign(mat.cz) * mat.mh) / 2;
      const sign = Math.sign(mat.cz);
      expect((z - edge) * sign).toBeGreaterThan(0.9);
      expect((petX - mat.cx) * sign).toBeGreaterThan(mat.mw * 0.42);
      expect(Math.abs(petX - mat.cx) + 1.5).toBeLessThan(mat.mw / 2);
      expect((mat.cz - petZ) * sign).toBeGreaterThan(mat.mh * 0.33);
      expect(Math.abs(petZ)).toBeGreaterThan(1.62);
    }
  });
  test("a diagonal pull keeps the grabbed point aligned and resists the outer edge", () => {
    const home = frame(6, "0");
    const drag = { originX: 640, originY: 420, dx: -210, dy: 160 };
    const before = tablePoint(home, desktop, fov, drag.originX, drag.originY);
    const moved = dragTable(home, mats(6), desktop, fov, drag);
    const after = projection(moved)(before.x, before.z);
    expect(after.x).toBeCloseTo(drag.originX + drag.dx);
    expect(after.y).toBeCloseTo(drag.originY + drag.dy);
    const boundary = dragTable(home, mats(6), desktop, fov, {
      dx: 3000,
      dy: 0,
    });
    expect(boundary.x).toBeLessThan(home.x);
    expect(boundary.x).toBeGreaterThanOrEqual(home.x - 2.3);
    const map = frame(6, null);
    expect(dragTable(map, mats(6), desktop, fov, drag)).toBe(map);
  });
  test("opening pullback covers equal scale ratios on either side of halfway", () => {
    const home = frame(4, "0");
    const dice = { ...home, distance: home.distance / 4, overview: true };
    const trip = { ...planGlide(dice, home, 0, false), logarithmicDistance: true };
    const mid = sampleGlide(trip, trip.duration / 2);
    expect(mid.distance / dice.distance).toBeCloseTo(home.distance / mid.distance);
    expect(sampleGlide(trip, trip.duration)).toBe(home);
  });
  test("travel rises between seats, peeks shorten the flight and interruption preserves its pose", () => {
    const home = frame(6, "0"),
      far = frame(6, "5");
    const trip = planGlide(home, far, 0, false);
    const peek = planGlide(home, far, 0, true);
    const mid = sampleGlide(trip, trip.duration / 2);
    expect(mid.distance).toBeGreaterThan((home.distance + far.distance) / 2);
    expect(mid.pitch).toBeLessThan(home.pitch);
    expect(mid.x).toBeCloseTo((home.x + far.x) / 2);
    expect(peek.duration).toBeLessThan(trip.duration);
    expect(peek.rise).toBeLessThan(trip.rise);
    expect(sampleGlide(trip, trip.duration)).toBe(far);
    const back = planGlide(mid, home, 300, true);
    expect(sampleGlide(back, 300)).toEqual(mid);
    expect(sampleGlide(back, 900)).toBe(home);
    expect(planGlide(home, frame(6, null), 0, false).rise).toBe(0);
  });
});
