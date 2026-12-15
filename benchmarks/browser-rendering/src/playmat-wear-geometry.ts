import * as THREE from "three";
import type { PlaymatPattern } from "./playmat-effects";
// Split long edges on both layers, preserving the stitched perimeter and the rubber UV seam.
export function roll(mesh: THREE.Mesh, fx: PlaymatPattern) {
  const { table, alt } = fx;
  const old = mesh.geometry,
    idx = old.getIndex()!.array;
  const width = table ? 24 / 14 : 4.55,
    height = table ? 1 : 2.84;
  const vert: THREE.Vector3[] = [],
    norm: THREE.Vector3[] = [],
    uv: THREE.Vector2[] = [],
    ind: number[] = [],
    mid = new Map<number, number>();
  const add = (v: THREE.Vector3, n: THREE.Vector3, t: THREE.Vector2) => {
    vert.push(v);
    norm.push(n);
    uv.push(t);
    return vert.length - 1;
  };
  const position = old.getAttribute("position"),
    normal = old.getAttribute("normal"),
    texcoord = old.getAttribute("uv");
  for (let i = 0; i < position.count; i++)
    add(
      new THREE.Vector3().fromBufferAttribute(position, i),
      new THREE.Vector3().fromBufferAttribute(normal, i),
      new THREE.Vector2(texcoord.getX(i), texcoord.getY(i)),
    );
  function half(i: number, j: number) {
    const key = Math.max(i, j) * 10000000 + Math.min(i, j);
    if (!mid.has(key))
      mid.set(
        key,
        add(
          vert[i]!.clone().lerp(vert[j]!, 0.5),
          norm[i]!.clone().lerp(norm[j]!, 0.5).normalize(),
          uv[i]!.clone().lerp(uv[j]!, 0.5),
        ),
      );
    return mid.get(key)!;
  }
  function tri(i: number, j: number, k: number): void {
    const a = vert[i]!.distanceToSquared(vert[j]!),
      b = vert[j]!.distanceToSquared(vert[k]!),
      c = vert[k]!.distanceToSquared(vert[i]!);
    const max = Math.max(a, b, c);
    if (max < (table ? 0.0025 : 0.0049)) {
      ind.push(i, j, k);
      return;
    }
    if (max === b) {
      const tmp = i;
      i = j;
      j = k;
      k = tmp;
    } else if (max === c) {
      const tmp = k;
      k = j;
      j = i;
      i = tmp;
    }
    const m = half(i, j);
    tri(i, m, k);
    tri(m, j, k);
  }
  for (let i = 0; i < idx.length; i += 3)
    tri(idx[i]!, idx[i + 1]!, idx[i + 2]!);
  const gauss = (x: number) => Math.exp(-x * x);
  function lift(x: number, y: number) {
    x += fx.dx * 4 * x * (1 - x / 1.6);
    y -= fx.dy * 4 * y * (1 - y);
    const dx = x - (alt ? 0.72 : 0.84) + 0.028 * (y - 0.5),
      dy = y - (alt ? 0.44 : 0.54) - 0.022 * (x - 0.8);
    const edge = Math.min(x, 1.6 - x);
    return (
      0.092 * gauss(edge / 0.068) +
      0.023 * gauss((edge - 0.18) / 0.086) +
      0.025 * gauss(dx / 0.052) +
      0.019 * gauss(dy / 0.053) +
      0.011 * Math.cos(15 * x + 0.3) * gauss((x - 0.8) / 0.69)
    );
  }
  const pos: number[] = [],
    ns: number[] = [],
    tex: number[] = [];
  vert.forEach((v, i) => {
    const x = (0.5 + v.x / width) * 1.6,
      y = 0.5 - v.y / height;
    // Preserve the live table contact plane beneath card stacks.
    v.z += lift(x, y) * (table ? 0.42 : 1);
    const n = norm[i]!,
      z = n.z;
    n.x -= (z * (lift(x + 0.002, y) - lift(x - 0.002, y))) / 0.01136;
    n.y += (z * (lift(x, y + 0.002) - lift(x, y - 0.002))) / 0.01136;
    pos.push(...v);
    ns.push(...n.normalize());
    tex.push(...uv[i]!);
  });
  const g = new THREE.BufferGeometry();
  for (const [k, v, s] of [
    ["position", pos, 3],
    ["normal", ns, 3],
    ["uv", tex, 2],
  ] as const)
    g.setAttribute(k, new THREE.Float32BufferAttribute(v, s));
  g.setIndex(ind);
  mesh.geometry = g;
  return () => {
    mesh.geometry = old;
    g.dispose();
  };
}

export function looseThreads(group: THREE.Group, seed: number, table: boolean) {
  let n = seed;
  const rand = () =>
    (n = (Math.imul(n, 1664525) + 1013904223) >>> 0) / 4294967296;
  const pos: number[] = [],
    idx: number[] = [],
    color: number[] = [];
  for (let i = 0; i < 76; i++) {
    const side = i % 4,
      vertical = side % 2,
      sign = side > 1 ? -1 : 1;
    const u = (rand() - 0.5) * (vertical ? 2.65 : 4.34);
    for (let j = 0; j < 1 + rand() * 6; j++) {
      const len = 0.012 + 0.079 * rand() ** 2,
        skew = rand() - 0.5,
        span = rand() * 0.091,
        phase = rand() * 6.28,
        w = 0.0012 + rand() * 0.0012;
      const base = pos.length / 3,
        tone = 0.19 + 0.38 * rand();
      for (let k = 0; k <= 18; k++) {
        const t = k / 18,
          q = u + span + skew * t * 0.127 + 0.012 * t * Math.sin(t * 7 + phase),
          p =
            sign *
            ((vertical ? 2.275 : 1.42) -
              0.014 +
              len * (Math.sin(t * 2.41) + 0.08 * Math.sin(t * 9 + phase)));
        const z = 0.025 + Math.sin(t * 4) * 0.016 - 0.042 * t * t;
        for (const side of [1, -1]) {
          const delta = side * w * (1 - 0.58 * t);
          pos.push(
            vertical ? p : q + delta,
            vertical ? q + delta : p,
            z + delta * 0.4,
          );
          color.push(tone, tone * 0.87, tone * 0.69);
        }
        if (k) {
          const a = base + k * 2;
          idx.push(a - 2, a - 1, a, a, a - 1, a + 1);
        }
      }
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("color", new THREE.Float32BufferAttribute(color, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  const m = new THREE.MeshStandardMaterial({
      roughness: 1,
      vertexColors: true,
      side: THREE.DoubleSide,
    }),
    threads = new THREE.Mesh(g, m);
  if (table) {
    threads.rotation.x = -Math.PI / 2;
    threads.scale.set(24 / 14 / 4.55, 1 / 2.84, 0.68);
    threads.position.y = 0.076 - 0.025 * 0.68;
  }
  group.add(threads);
  return () => {
    threads.removeFromParent();
    g.dispose();
    m.dispose();
  };
}
