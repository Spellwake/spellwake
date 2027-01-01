import * as T from "three";
import { GLTFLoader, type GLTF } from "three/addons/loaders/GLTFLoader.js";
import {
  createBakedPackInstance,
  buildBakedPackMaps,
  loadGrain,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
  resolveAssetUrl,
  disposeDie,
  dress,
  type Stock,
} from "@spellwake/booster-pack/three";
import {
  DEFAULT_PRODUCT_SKIN,
  SEALED_PRODUCT_MODEL_KINDS,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";
import { inkFactory } from "./panels";
import { loadMedia, pouchPrint } from "./print-media";
import { replaceWithCosmeticD20 } from "./d20-attachment";

export interface DisposableSealedProductModel {
  readonly group: T.Group;
  setOpenProgress(progress: number): void;
  readonly ready: Promise<void>;
  dispose(): void;
}
const templates = new Map<string, Promise<GLTF>>();
function template(kind: SealedProductModelKind) {
  let promise = templates.get(kind);
  if (!promise) {
    promise = new GLTFLoader()
      .loadAsync(resolveAssetUrl("/models/sealed/" + kind + ".glb"))
      .catch((error) => {
        templates.delete(kind);
        throw error;
      });
    templates.set(kind, promise);
  }
  return promise;
}

function proxyDimensions(
  kind: SealedProductModelKind,
  skin: SealedProductSkin,
): [number, number, number] {
  switch (kind) {
    case "secret_lair_bundle_box":
      return [2.438, 0.727, 1.594];
    case "modern_tournament_pack":
      return [1, 1.423, 0.431];
    case "booster_box":
      return [1.48 + Math.min(60, skin.packCount ?? 36) * 0.012, 1.46, 0.65];
    case "booster_pack":
      return [1, 1.794, { slim: 0.08, standard: 0.11, thick: 0.16 }[skin.packThickness ?? "standard"]];
    default:
      return [1, 1.46, 0.65];
  }
}

// No WebGL in headless catalogue jobs. Keep a synchronous bounds proxy there only.
function boundsProxy(kind: SealedProductModelKind, skin: SealedProductSkin) {
  const group = new T.Group(),
    mat = new T.MeshBasicMaterial();
  const [w, h, depth] = proxyDimensions(kind, skin);
  const body = new T.Mesh(new T.BoxGeometry(w, h, depth), mat);
  const lid = new T.Mesh(new T.BoxGeometry(w, 0.025, depth), mat);
  const insert = new T.Mesh(
    new T.BoxGeometry(w * 0.9, h * 0.8, depth * 0.6),
    mat,
  );
  group.add(body, lid, insert);
  return {
    group,
    ready: Promise.resolve(),
    setOpenProgress(t: number) {
      lid.position.y =
        h / 2 + (Number.isFinite(t) ? T.MathUtils.clamp(t, 0, 1) : 0) * 0.1;
    },
    dispose() {
      for (const m of [body, lid, insert]) m.geometry.dispose();
      mat.dispose();
    },
  };
}

export function buildSealedProductModel(
  kind: SealedProductModelKind,
  skin: SealedProductSkin = DEFAULT_PRODUCT_SKIN,
): DisposableSealedProductModel {
  if (typeof document === "undefined") return boundsProxy(kind, skin);
  const group = new T.Group();
  group.name = "sealed-product-" + kind;
  const cleanup: Array<() => void> = [];
  const progress = { value: 0 };
  let disposed = false;
  let animate: ((x: number) => void) | undefined;
  function dispose() {
    disposed = true;
    animate = undefined;
    group.clear();
    for (const release of cleanup.splice(0).reverse()) release();
  }
  const ready = (async () => {
    if (kind === "booster_pack") {
      const pack = await createBakedPackInstance(pouchPrint(skin), {
        resolution: skin.thumbnailMode ? 512 : 2048,
        thickness: skin.packThickness ?? "standard",
        anisotropy: 8,
      });
      if (disposed) {
        pack.dispose();
        return;
      }
      cleanup.push(pack.dispose);
      group.add(pack.group);
      animate = pack.setOpenProgress;
      animate(progress.value);
      return;
    }
    const i = SEALED_PRODUCT_MODEL_KINDS.indexOf(kind);
    const [source, media] = await Promise.all([
      template(kind),
      loadMedia(i, skin),
    ]);
    try {
      if (disposed) return;
      const root = source.scene.clone(true);
      if (kind === "multi_deck_display") layoutDisplayDecks(root, media.qty);
      if (!skin.thumbnailMode && !skin.hideInnerBoosterPacks)
        layoutPouches(root, kind, media.qty);
      const textures = new Set<T.Texture>(),
        materials = new Set<T.Material>();
      cleanup.push(() => {
        for (const m of materials) m.dispose();
        for (const t of textures) {
          disposeDie(t);
          t.dispose();
        }
      });
      const ink = inkFactory(i, media, textures);
      const meshes: T.Mesh[] = [];
      const lids: { mesh: T.Mesh; material: T.Material; mid: number }[] = [];
      const stocks = new Set<Stock>();
      let socket: T.Object3D | undefined;
      root.traverse((n) => {
        if (n.userData.socket) {
          socket = n;
          return;
        }
        if (!(n instanceof T.Mesh) || n.material.transparent) return;
        if (!n.geometry.hasAttribute("_visibility"))
          throw Error("Missing contact bake for " + kind);
        if (
          n.userData.pouch &&
          (!n.visible ||
            skin.hideInnerBoosterPacks ||
            (skin.thumbnailMode && kind !== "draft_multipack"))
        ) {
          n.visible = false;
          return;
        }
        stocks.add(n.userData.stock);
        meshes.push(n);
      });
      const grains = new Map(
        await Promise.all(
          [...stocks].map(async (s) => [s, await loadGrain(s)] as const),
        ),
      );
      if (disposed) return;
      let foil: T.MeshPhysicalMaterial | undefined;
      if (stocks.has("foil")) {
        const base = await loadBakedPackTemplates();
        if (disposed) return;
        const atlas = await buildBakedPackMaps(pouchPrint(skin, media), {
          resolution: skin.thumbnailMode ? 512 : 1024,
          anisotropy: 8,
        });
        if (disposed) {
          atlas.dispose();
          return;
        }
        cleanup.push(atlas.dispose);
        const raw = createBakedPackFoilMaterial(
          atlas,
          base.normalMap,
          base.aoMap,
        );
        foil = dress(raw, "foil", grains.get("foil")!, progress);
        raw.dispose();
        materials.add(foil);
      }
      for (const mesh of meshes) {
        if (mesh.userData.pouch && foil) {
          mesh.material = foil;
          continue;
        }
        const { stock, panel } = mesh.userData;
        const base = mesh.material as T.MeshStandardMaterial;
        const raw = new T.MeshPhysicalMaterial({
          color: base.color,
          side: T.DoubleSide,
          roughness: base.roughness,
          metalness: base.metalness,
        });
        if (panel) raw.map = ink(panel.style, panel.aspect, panel.index);
        mesh.material = dress(raw, stock, grains.get(stock)!, progress);
        if (mesh.userData.until) {
          // The display header unfolds from under the outer print. Blend
          // the two thin overlays out as it turns through the hinge.
          mesh.material.transparent = true;
          mesh.material.depthWrite = false;
          mesh.material.forceSinglePass = true;
          lids.push({ mesh, material: mesh.material, mid: mesh.userData.until });
        }
        materials.add(mesh.material);
        raw.dispose();
      }
      if (socket) {
        socket.visible = false;
        if (!skin.thumbnailMode) {
          // The animated socket carries the original die's lift and turn.
          const mount = new T.Group();
          socket.parent!.add(mount);
          const die = replaceWithCosmeticD20(mount, skin.diceId, 0.152);
          if (die) {
            socket.add(die.node);
            socket.visible = true;
            const placeholder = socket as T.Mesh;
            placeholder.material = new T.MeshBasicMaterial({ visible: false });
            materials.add(placeholder.material);
            cleanup.push(die.dispose);
            await die.ready;
          }
        }
      }
      if (disposed) return;
      const mixer = new T.AnimationMixer(root);
      const action = mixer.clipAction(source.animations[0]!);
      action.setLoop(T.LoopOnce, 1);
      action.clampWhenFinished = true;
      action.play();
      cleanup.push(() => {
        mixer.stopAllAction();
        mixer.uncacheRoot(root);
      });
      animate = (x) => {
        action.paused = false;
        mixer.setTime(x);
        for (const lid of lids) {
          const { mid } = lid;
          lid.material.opacity = 1 - T.MathUtils.smoothstep(x, mid - .09, mid + .09);
          lid.mesh.visible = lid.material.opacity > 0;
        }
      };
      animate(progress.value);
      group.add(root);
    } finally {
      media.dispose();
    }
  })().catch((error) => {
    dispose();
    throw error;
  });
  return {
    group,
    ready,
    setOpenProgress(p) {
      progress.value = Number.isFinite(p) ? T.MathUtils.clamp(p, 0, 1) : 0;
      animate?.(progress.value);
    },
    dispose,
  };
}

// Two stepped rows of three. Position the static bay so animation tracks on
// its child can still raise the carton without undoing the SKU layout.
export function layoutDisplayDecks(root: T.Object3D, count: number) {
  if (!Number.isInteger(count) || count < 2 || count >= 6) return;
  root.traverse((bay) => {
    const slot = bay.userData.deckSlot;
    if (!Number.isInteger(slot)) return;
    const rowCount = slot < 3 ? Math.ceil(count / 2) : Math.floor(count / 2);
    const column = slot % 3;
    bay.visible = column < rowCount;
    if (rowCount === 1) bay.position.x = 0;
    if (rowCount === 2) bay.position.x = (column - 0.5) * 0.8;
  });
}

// The shipped GLBs contain the standard fills. Redistribute complete pouches
// inside the same bays for other catalogue counts, sharing their baked buffers.
export function layoutPouches(
  root: T.Object3D,
  kind: SealedProductModelKind,
  count: number,
) {
  const pieces: T.Mesh[] = [];
  root.traverse((n) => {
    if (n instanceof T.Mesh && n.userData.pouch) pieces.push(n);
  });
  if (
    !pieces.length ||
    count === pieces.length ||
    !Number.isSafeInteger(count) ||
    count < 1 ||
    count > 120
  )
    return;
  // The blister has a dedicated animated well per wrapper. The tin and
  // storage tray use fixed, stacked samples alongside their card inserts.
  if (kind === "draft_multipack" || kind === "collector_tin" || kind === "toolkit_box") return;
  const flat = kind === "booster_box";
  const columns = flat ? 3 : kind === "collector_display_box" ? 2 : 1;
  const axis = flat ? "y" : columns === 2 ? "z" : "x";
  const rows = pieces.length / columns;
  for (let col = 0; col < columns; col++) {
    const stack = pieces.slice(col * rows, (col + 1) * rows);
    const n = Math.floor(count / columns) + Number(col < count % columns);
    const first = stack[0]!.parent!,
      last = stack[rows - 1]!.parent!;
    const start = first.position[axis],
      end = last.position[axis];
    const pitch = (end - start) / Math.max(1, rows - 1);
    const step = pitch * Math.min(1, (rows - 1) / Math.max(1, n - 1));
    for (let j = 0; j < Math.max(rows, n); j++) {
      const pouch = stack[j] ?? stack[rows - 1]!.clone();
      if (j >= rows) {
        const parent = new T.Group();
        parent.position.copy(last.position);
        parent.quaternion.copy(last.quaternion);
        last.parent!.add(parent);
        parent.add(pouch);
      }
      pouch.visible = j < n;
      if (!pouch.visible) continue;
      pouch.parent!.position[axis] =
        (flat && n <= rows ? start : (start + end - step * (n - 1)) / 2) +
        j * step;
      const scale = Math.min(1, (rows - 1) / Math.max(1, n - 1));
      if (kind === "scene_box") pouch.scale.x = scale;
      else pouch.scale.z = scale;
    }
  }
}
