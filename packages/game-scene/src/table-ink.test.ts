import { afterAll, beforeAll, expect, test } from "bun:test";
import { setTargetLinksHidden, tableInk } from "./table-ink";

type Point = [number, number];

// Records path points so shaft geometry can be checked without a canvas.
class RecordedPath {
  points: Point[] = [];
  constructor(readonly d?: string) {}
  moveTo(x: number, y: number) { this.points.push([x, y]); }
  lineTo(x: number, y: number) { this.points.push([x, y]); }
}

const original = globalThis.Path2D;
beforeAll(() => { globalThis.Path2D = RecordedPath as unknown as typeof Path2D; });
afterAll(() => { globalThis.Path2D = original; });

function recordLink(tip: Point, lightOnly: boolean, t = 1.3) {
  const strokes: { path: RecordedPath; width: number }[] = [];
  const gradient = { addColorStop() {} };
  const g = {
    lineWidth: 1,
    createRadialGradient: () => gradient,
    createLinearGradient: () => gradient,
    stroke(path: RecordedPath) { strokes.push({ path, width: this.lineWidth }); },
    fill() {}, fillRect() {}, save() {}, restore() {}, translate() {}, rotate() {}, scale() {},
  };
  const [x, y] = tip;
  tableInk(g as unknown as CanvasRenderingContext2D)
    .link([0, 0], [x / 3, y / 3 - 40], [(x * 2) / 3, (y * 2) / 3 - 40], tip, t, 0, lightOnly);
  return strokes;
}

test("the link's shaft and flames stop at the arrowhead instead of crossing the target", () => {
  for (const tip of [[420, -360], [-300, 20], [0, -240], [24, 6]] as Point[]) {
    const size = Math.min(1, Math.hypot(...tip) / 70);
    for (const lightOnly of [true, false]) {
      const shafts = recordLink(tip, lightOnly).filter(({ path }) => path.points.length > 60);
      expect(shafts.length).toBeGreaterThan(6);
      for (const { path, width } of shafts) {
        const [x, y] = path.points.at(-1)!;
        const gap = Math.hypot(x - tip[0], y - tip[1]);
        // Flush with the notch, with every round cap ending at the tip or before.
        expect(gap).toBeGreaterThan(20 * size);
        if (Math.hypot(...tip) > 70) expect(gap).toBeGreaterThan(width / 2 - 1);
      }
    }
  }
});

test("links hide while any card is inspected, including still links and ones drawn meanwhile", () => {
  const gradient = { addColorStop() {} };
  const draw = (canvas: { isConnected: boolean; style: { visibility: string } }) =>
    tableInk({
      canvas, createRadialGradient: () => gradient, createLinearGradient: () => gradient,
      stroke() {}, fill() {}, fillRect() {}, save() {}, restore() {}, translate() {}, rotate() {}, scale() {},
    } as unknown as CanvasRenderingContext2D).link([0, 0], [30, -40], [60, -40], [90, 0], 0, 0, true);
  const canvas = () => ({ isConnected: true, style: { visibility: "" } });
  const [first, second, a, b] = [canvas(), canvas(), {}, {}];
  draw(first);
  setTargetLinksHidden(a, true);
  setTargetLinksHidden(b, true);
  draw(second);
  expect([first.style.visibility, second.style.visibility]).toEqual(["hidden", "hidden"]);
  setTargetLinksHidden(a, false);
  expect(first.style.visibility).toBe("hidden");
  setTargetLinksHidden(b, false);
  expect([first.style.visibility, second.style.visibility]).toEqual(["", ""]);
});
