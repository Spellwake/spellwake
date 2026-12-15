import { afterEach, beforeEach, expect, test } from "bun:test";
import * as THREE from "three";
import { drainUploads, hasPendingPrograms, preparePrograms, prepareSurfaces } from "./first-table-frame";

const originalRequest = globalThis.requestAnimationFrame;
const originalCancel = globalThis.cancelAnimationFrame;
const frames = new Map<number, FrameRequestCallback>();
beforeEach(() => {
  globalThis.requestAnimationFrame = (callback) => {
    const id = frames.size + 1;
    frames.set(id, callback);
    return id;
  };
  globalThis.cancelAnimationFrame = (id) => { frames.delete(id); };
});
afterEach(() => {
  frames.clear();
  if (originalRequest) globalThis.requestAnimationFrame = originalRequest;
  else Reflect.deleteProperty(globalThis, "requestAnimationFrame");
  if (originalCancel) globalThis.cancelAnimationFrame = originalCancel;
  else Reflect.deleteProperty(globalThis, "cancelAnimationFrame");
});

test("upload fences poll without blocking and release on room replacement", async () => {
  const controller = new AbortController();
  const operations: string[] = [];
  const marker = {};
  const work = drainUploads({
    SYNC_GPU_COMMANDS_COMPLETE: 0x9117,
    TIMEOUT_EXPIRED: 0x911b,
    fenceSync: () => marker,
    flush: () => operations.push("flush"),
    clientWaitSync(sync, flags, timeout) {
      expect(sync).toBe(marker);
      operations.push(`poll(${flags},${timeout})`);
      return this.TIMEOUT_EXPIRED;
    },
    deleteSync(sync) {
      expect(sync).toBe(marker);
      operations.push("delete");
    },
  }, controller.signal);
  expect(operations).toEqual(["flush", "poll(0,0)"]);
  expect(frames.size).toBe(1);
  controller.abort();
  await work;
  expect(frames.size).toBe(0);
  expect(operations).toEqual(["flush", "poll(0,0)", "delete"]);
});

test("reflection waits for shader readiness and skips programs retired between frames", async () => {
  const reflected: string[] = [];
  let linked = false;
  const programs = [
    { isReady: () => linked, getUniforms: () => reflected.push("retired") },
    { isReady: () => linked, getUniforms: () => reflected.push("table") },
    { getUniforms: () => reflected.push("card") },
  ];
  const work = preparePrograms({ info: { programs } }, new AbortController().signal, {
    isContextLost: () => false,
  });
  expect(hasPendingPrograms({ info: { programs } })).toBe(true);
  expect(reflected).toEqual(["card"]);
  programs.shift();
  programs.push({ isReady: () => false, getUniforms: () => reflected.push("later") });
  linked = true;
  expect(hasPendingPrograms({ info: { programs: programs.slice(0, 2) } })).toBe(false);
  frames.get(1)?.(16);
  await work;
  expect(reflected).toEqual(["card", "table"]);
});

test("links late variants before draw even when material changes never marked the camera dirty", async () => {
  const reflected: number[] = [];
  const programs = [{ getUniforms: () => reflected.push(0) }];
  let refreshes = 0;
  await preparePrograms({ info: { programs } }, new AbortController().signal, {
    isContextLost: () => false,
  }, () => {
    const id = ++refreshes;
    if (id <= 2) programs.push({ getUniforms: () => reflected.push(id) });
  });
  expect(reflected).toEqual([0, 1, 2]);
  expect(refreshes).toBe(3);
});

test("warms visible cards and custom room maps once and computes missing culling bounds", async () => {
  function map() {
    const tex = new THREE.DataTexture(new Uint8Array(4), 1, 1);
    tex.needsUpdate = true;
    return tex;
  }
  const card = map();
  const detail = map();
  const target = new THREE.WebGLRenderTarget(1, 1);
  target.texture.needsUpdate = true;
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(), [
    new THREE.MeshBasicMaterial({ map: card }),
    new THREE.MeshBasicMaterial({ map: card, alphaMap: target.texture }),
    new THREE.MeshBasicMaterial({ map: new THREE.Texture() }),
  ]);
  const hidden = new THREE.Mesh(new THREE.BoxGeometry(), new THREE.MeshBasicMaterial({ map: map() }));
  hidden.visible = false;
  const scene = new THREE.Scene().add(mesh, hidden);
  const uploads: THREE.Texture[] = [];
  const warming = prepareSurfaces({ initTexture: (tex) => uploads.push(tex) }, scene, [detail], new AbortController().signal);
  // On a busy machine each upload and the bounds calculation can yield a frame.
  for (let i = 1; frames.size && i <= 3; i++) {
    frames.get(1)?.(i * 16);
    await Promise.resolve();
  }
  expect(frames.size).toBe(0);
  await warming;
  expect(uploads).toEqual([detail, card]);
  expect(mesh.geometry.boundingSphere).not.toBeNull();
  expect(hidden.geometry.boundingSphere).toBeNull();
  target.dispose();
});
