import { expect, test } from "bun:test";
import * as THREE from "three";
import { CardLayers } from "./card-layers";
import { ALL_COSMETIC_DICE_3D_SPECS, buildDice3DAssembly } from "./cosmetic-dice-3d";
import { specialtyMaterial } from "./specialty-sleeve";
import { tableShadowUpdates } from "./table-shadows";
import { SceneVfxManager } from "./vfx";

test("shadow depth follows visible casters and stack edits while ignoring hand motion", () => {
  const scene = new THREE.Scene();
  const update = tableShadowUpdates(scene);
  const hand = new THREE.Mesh();
  const stock = new THREE.Mesh();
  stock.castShadow = true;
  const stack = new THREE.InstancedMesh(new THREE.BoxGeometry(), new THREE.MeshStandardMaterial(), 20);
  stack.castShadow = true;
  scene.add(stock, hand, stack);
  function frame() {
    scene.updateMatrixWorld();
    return update();
  }
  expect(frame()).toBe(true);
  hand.position.y++;
  expect(frame()).toBe(false);
  stock.rotation.y = Math.PI / 2;
  expect(frame()).toBe(true);
  expect(frame()).toBe(false);
  stack.count--;
  expect(frame()).toBe(true);
  stack.instanceMatrix.needsUpdate = true;
  expect(frame()).toBe(true);
  stock.visible = false;
  expect(frame()).toBe(true);
  expect(frame()).toBe(false);
  stack.removeFromParent();
  expect(frame()).toBe(true);
  stack.dispose();
});

test("opaque layers retain exact card transforms, distinct hand spaces and visibility through growth", () => {
  const scene = new THREE.Scene();
  const hand = new THREE.Group();
  const board = new THREE.Group();
  scene.add(hand, board);
  const geo = new THREE.BoxGeometry();
  const material = new THREE.MeshStandardMaterial();
  const layers = new CardLayers();
  const cards = Array.from({ length: 12 }, (_, i) => {
    const group = new THREE.Group();
    group.position.x = i * 0.43;
    group.rotation.z = i * 0.05;
    (i === 0 ? hand : board).add(group);
    return { group, layers: [new THREE.Mesh(geo, material)] };
  });
  const render = () => {
    layers.rebuild(cards);
    scene.updateMatrixWorld();
    layers.sync();
  };
  const batch = (parent: THREE.Group) =>
    parent.children.find((o): o is THREE.InstancedMesh => o instanceof THREE.InstancedMesh)!;
  render();
  expect(batch(hand).count).toBe(1);
  expect(batch(board).count).toBe(11);
  const first = batch(board);
  const version = first.instanceMatrix.version;
  layers.sync();
  expect(first.instanceMatrix.version).toBe(version);
  const expected = new THREE.Matrix4();
  first.getMatrixAt(10, expected);
  expect(Array.from(expected.elements)).toEqual(
    cards[11]!.group.matrix.elements.map(Math.fround),
  );
  cards[1]!.group.visible = false;
  hand.add(cards[2]!.group);
  cards[3]!.layers[0]!.material = new THREE.MeshStandardMaterial();
  render();
  expect(batch(hand).count).toBe(2);
  expect(first.count).toBe(8);
  expect(board.children.filter((child) => child instanceof THREE.InstancedMesh)).toHaveLength(2);
  layers.dispose();
  expect(batch(board)).toBeUndefined();
  expect(batch(hand)).toBeUndefined();
});

test("CardLayers respects layer visibility, renderOrder, uncullable parents, and parent-scoped sync", () => {
  const scene = new THREE.Scene();
  const hand = new THREE.Group();
  const board = new THREE.Group();
  scene.add(hand, board);
  const geo = new THREE.BoxGeometry();
  const mat = new THREE.MeshStandardMaterial();
  const layers = new CardLayers(new Set([hand]));

  const handGroup = new THREE.Group();
  handGroup.position.set(1, 2, -3);
  hand.add(handGroup);
  const visibleFilm = new THREE.Mesh(geo, mat);
  visibleFilm.renderOrder = 3;
  const hiddenFilm = new THREE.Mesh(geo, mat);
  hiddenFilm.visible = false;

  const boardGroup = new THREE.Group();
  boardGroup.position.set(4, 0, 5);
  board.add(boardGroup);
  const boardMesh = new THREE.Mesh(geo, mat);

  layers.rebuild([
    { group: handGroup, layers: [visibleFilm, hiddenFilm] },
    { group: boardGroup, layers: [boardMesh] },
  ]);
  scene.updateMatrixWorld();
  layers.sync();

  const handBatch = hand.children.find(
    (o): o is THREE.InstancedMesh => o instanceof THREE.InstancedMesh,
  )!;
  const boardBatch = board.children.find(
    (o): o is THREE.InstancedMesh => o instanceof THREE.InstancedMesh,
  )!;
  expect(handBatch.count).toBe(1);
  expect(handBatch.renderOrder).toBe(3);
  expect(handBatch.frustumCulled).toBe(false);
  expect(boardBatch.count).toBe(1);
  expect(boardBatch.frustumCulled).toBe(true);

  const boardVerBefore = boardBatch.instanceMatrix.version;
  const handVerBefore = handBatch.instanceMatrix.version;
  handGroup.position.y += 0.5;
  boardGroup.position.x += 0.5;
  scene.updateMatrixWorld();
  layers.sync(hand);
  expect(handBatch.instanceMatrix.version).toBeGreaterThan(handVerBefore);
  expect(boardBatch.instanceMatrix.version).toBe(boardVerBefore);

  layers.sync();
  expect(boardBatch.instanceMatrix.version).toBeGreaterThan(boardVerBefore);
  layers.dispose();
});

test("tableShadowUpdates skips excluded subtrees such as camera/hand groups", () => {
  const scene = new THREE.Scene();
  const camera = new THREE.Group();
  const handCaster = new THREE.Mesh();
  handCaster.castShadow = true;
  camera.add(handCaster);
  const boardCaster = new THREE.Mesh();
  boardCaster.castShadow = true;
  scene.add(camera, boardCaster);

  const update = tableShadowUpdates(scene, new Set([camera]));
  scene.updateMatrixWorld();
  expect(update()).toBe(true);
  expect(update()).toBe(false);

  handCaster.position.x += 2;
  scene.updateMatrixWorld();
  expect(update()).toBe(false);

  boardCaster.position.x += 2;
  scene.updateMatrixWorld();
  expect(update()).toBe(true);
});

test("fastTabletop glass dice avoid Three.js full-scene transmission pass", () => {
  const glassSpec = ALL_COSMETIC_DICE_3D_SPECS.find((s) => (s.material?.transmission ?? 0) > 0)!;
  expect(glassSpec).toBeDefined();
  const tabletopAssembly = buildDice3DAssembly(glassSpec, {
    includeD6: false,
    includeCoin: false,
    includeLights: false,
    fastTabletop: true,
  });
  let diePhysicalCount = 0;
  tabletopAssembly.d20.traverse((obj) => {
    if (obj instanceof THREE.Mesh && obj.material instanceof THREE.MeshPhysicalMaterial) {
      diePhysicalCount += 1;
      expect(obj.material.transmission).toBe(0);
    }
  });
  expect(diePhysicalCount).toBeGreaterThan(0);
  tabletopAssembly.dispose();
});

test("specialty sleeve vertex shader supports WebGL instancing", () => {
  const dummy = new THREE.DataTexture(new Uint8Array(4), 1, 1);
  const mat = specialtyMaterial(0, dummy, dummy);
  expect(mat.vertexShader).toContain("#ifdef USE_INSTANCING");
  expect(mat.vertexShader).toContain("instanceMatrix");
  mat.dispose();
  dummy.dispose();
});

test("SceneVfxManager pools rings, arcs, and spark bursts across repeated triggers", () => {
  const vfx = new SceneVfxManager();
  expect(vfx.trigger({ kind: "spell-cast", from: { x: 0, z: 0 }, to: { x: 3, z: 2 }, impactTier: "heavy" })).toBe(true);
  expect(vfx.hasActive).toBe(true);
  const firstChildren = [...vfx.group.children];
  expect(firstChildren.length).toBeGreaterThan(0);
  vfx.step(2.0);
  expect(vfx.hasActive).toBe(false);
  expect(vfx.group.children.length).toBe(0);

  expect(vfx.trigger({ kind: "spell-cast", from: { x: -1, z: 1 }, to: { x: 2, z: -2 }, impactTier: "heavy" })).toBe(true);
  const secondChildren = [...vfx.group.children];
  const reused = secondChildren.filter((c) => firstChildren.includes(c));
  expect(reused.length).toBeGreaterThan(0);
  for (const child of secondChildren) {
    if (child instanceof THREE.Line || child instanceof THREE.Points) {
      expect(child.frustumCulled).toBe(false);
    }
  }
  vfx.dispose();
});
