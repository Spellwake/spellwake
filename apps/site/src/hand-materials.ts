import * as THREE from "three";
import {
  attachTableFoil,
  createFoilCache,
  loadFoilField,
  type TablePrint,
} from "@spellwake/booster-pack/table-foil";
import {
  computePhysicalCardTilt,
  createCardDragGripState,
  updateCardDragGrip,
  type CardDragGripState,
} from "@spellwake/game-scene/physical-card";
import {
  CARD_HEIGHT,
  CARD_WIDTH,
  CARD_THICKNESS_SCALE,
  SLEEVE_WIDTH,
  SLEEVE_HEIGHT,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
} from "spellwake-renderer-benchmark/card-geometry";
import {
  applyWear,
  cardWearTierSpec,
  configureWearMap,
  createCardWearProfile,
  createNestedSleeveStackPlate,
  createSleeveWearProfile,
  createWornSleeveGeometries,
  filmWear,
  paperWear,
  sleeveWearTierSpec,
} from "spellwake-renderer-benchmark/wear-effects";
import type { HandCondition } from "../hand-cards";
import { etchCard } from "./etching";
import type { CardDrag, ModelPose } from "./models";

declare const SLEEVE_PIGMENT: number;
declare const HAND_PRINTS: readonly (TablePrint & { condition: HandCondition })[];
declare const HAND_MAPS: { foil: Record<string, string>; film: string; paper: string };
const acquire = createFoilCache((key) => loadFoilField(key, HAND_MAPS.foil[key]));
const rad = Math.PI / 180;
const TANH_1 = Math.tanh(1);
const INSPECT_MAX_PITCH_DEG = 13 / TANH_1;
const INSPECT_MAX_YAW_DEG = 12 / TANH_1;
const sleeveStep = 0.023;
const hover = matchMedia("(hover: hover)");
export const handExtent = 3.95 * SLEEVE_WIDTH;

// Project the real corners so the invisible keyboard and touch targets follow the meshes.
const point = new THREE.Vector3();
const corners = [
  [-1, 1],
  [1, 1],
  [1, -1],
  [-1, -1],
];
function hitRegion(
  button: HTMLButtonElement,
  matrix: THREE.Matrix4,
  camera: THREE.Camera,
  size: number,
  x: number,
  y: number,
) {
  const polygon = corners.map(([a, b]) => {
    point
      .set((a * SLEEVE_WIDTH) / 2, (b * SLEEVE_HEIGHT) / 2, 0)
      .applyMatrix4(matrix)
      .project(camera);
    return `${x + (point.x * size) / 2}px ${y - (point.y * size) / 2}px`;
  });
  button.style.clipPath = "polygon(" + polygon.join(",") + ")";
}

const returnDuration = 0.36;
const carryDepth = 2.5;
interface Carry {
  drag: CardDrag;
  grip: THREE.Vector3;
  position: THREE.Vector3;
  gripState: CardDragGripState;
  start: number;
  time: number;
}

export function prepareHand(
  buttons: HTMLButtonElement[],
  scene: THREE.Scene,
  camera: THREE.PerspectiveCamera,
  signal: AbortSignal,
  warm: () => void,
) {
  const group = new THREE.Group();
  scene.add(group);
  const shape = createCardSilhouette();
  const stock = createCardStockGeometry(shape, "table");
  const face = createMappedFaceGeometry(shape, CARD_WIDTH, CARD_HEIGHT, 8);
  const tier = sleeveWearTierSpec("lp");
  const profile = createSleeveWearProfile(tier.defaultSeed);
  const worn = createWornSleeveGeometries(profile, tier.cornerBend, tier.lipWave);
  const paper = new THREE.MeshStandardMaterial({ color: 0x252328, roughness: 0.85 });
  const loader = new THREE.TextureLoader();
  const online = buttons.some((button) => button.querySelector("img")!.src);
  function wearMap(url: string) {
    if (!online) return null;
    return loader.load(url, (map) => {
      if (signal.aborted) return;
      configureWearMap(map);
      warm();
    });
  }
  const filmMap = wearMap(HAND_MAPS.film);
  const paperMap = wearMap(HAND_MAPS.paper);
  const shell = new THREE.MeshPhysicalMaterial({
    color: SLEEVE_PIGMENT,
    metalness: 0.04,
    roughness: 0.63,
    specularIntensity: 0.42,
    side: THREE.DoubleSide,
  });

  // Use the tabletop's nested sleeve plates beneath the face-up card.
  // The same profile gives the exposed cover and the stack matching edges.
  const remaining = 60 - 1;
  const plate = createNestedSleeveStackPlate(profile, tier.cornerBend, tier.lipWave, sleeveStep);
  const layers = new THREE.InstancedMesh(plate, shell, remaining);
  const layer = new THREE.Object3D();
  const edge = new THREE.Color();
  for (let i = 0; i < remaining; i++) {
    layer.position.set(0.008 * Math.sin(i * 5.7), 0.008 * Math.sin(i * 1.9), -sleeveStep * (i + 1));
    layer.rotation.z = 0.003 * Math.sin(i * 2.4);
    layer.updateMatrix();
    layers.setMatrixAt(i, layer.matrix);
    // Slightly different amounts of light catch each pressed edge.
    layers.setColorAt(i, edge.setScalar(1.55 + 0.85 * Math.sin(2.94 * i)));
  }
  layers.computeBoundingSphere();
  layers.visible = false;
  group.add(layers);
  const dispose: Array<() => void> = [];
  signal.addEventListener(
    "abort",
    () => {
      for (const release of dispose) release();
      for (const geometry of [stock, face, plate]) geometry.dispose();
      paper.dispose();
      shell.dispose();
      layers.dispose();
      worn.dispose();
      filmMap?.dispose();
      paperMap?.dispose();
    },
    { once: true },
  );

  async function build(button: HTMLButtonElement, i: number) {
    const image = button.querySelector("img")!;
    if (!image.src) return;
    try {
      await image.decode();
    } catch {
      return;
    }
    if (signal.aborted) return;
    const treatment = HAND_PRINTS[i];
    const root = new THREE.Group();
    const film = new THREE.MeshPhysicalMaterial({
      color: 0xf4f8ff,
      transparent: true,
      opacity: 0.018,
      depthWrite: false,
      roughness: 0.24,
      clearcoat: 0.22,
      clearcoatRoughness: 0.24,
    });
    if (filmMap) applyWear(film, filmWear(filmMap, profile, tier), false);
    root.add(
      new THREE.Mesh(worn.backFace, shell),
      new THREE.Mesh(worn.seam, shell),
      new THREE.Mesh(stock, paper),
      new THREE.Mesh(worn.frontFilm, film),
    );
    const map = new THREE.Texture(image);
    map.colorSpace = THREE.SRGBColorSpace;
    map.anisotropy = 4;
    map.needsUpdate = true;
    const print = new THREE.MeshPhysicalMaterial({
      map,
      specularIntensity: 0.2,
      roughness: 0.76,
      envMapIntensity: 0.12,
      polygonOffset: true,
      polygonOffsetFactor: -2,
      polygonOffsetUnits: -2,
    });
    const condition = cardWearTierSpec(treatment.condition);
    if (paperMap && condition.wear > 0) {
      const wear = createCardWearProfile(condition.defaultSeed + i);
      applyWear(print, paperWear(paperMap, wear, condition), false);
    }
    const front = new THREE.Mesh(face, print);
    front.position.z = 0.0096 * CARD_THICKNESS_SCALE;
    root.add(front);
    group.add(root);
    const releaseFoil =
      treatment.finish === "nonfoil"
        ? null
        : attachTableFoil(print, map, treatment, warm, { acquire, lighting: "stage" });
    dispose.push(() => {
      releaseFoil?.();
      for (const item of [map, film, print]) item.dispose();
    });
    let etching: THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial> | undefined;
    if (i === buttons.length - 1 && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      const canvas = document.createElement("canvas");
      void etchCard(canvas, image, signal).then(() => {
        if (signal.aborted) return;
        const texture = new THREE.CanvasTexture(canvas);
        texture.colorSpace = THREE.SRGBColorSpace;
        const material = new THREE.MeshBasicMaterial({
          map: texture,
          transparent: true,
          depthWrite: false,
          blending: THREE.AdditiveBlending,
        });
        etching = new THREE.Mesh(face, material);
        etching.position.z = 0.011;
        etching.visible = false;
        root.add(etching);
        dispose.push(() => {
          texture.dispose();
          material.dispose();
        });
        warm();
      });
    }
    warm();
    return {
      root,
      button,
      get etching() {
        return etching;
      },
      lift: 0,
      zoom: 0,
      carry: null as Carry | null,
    };
  }
  type Entry = NonNullable<Awaited<ReturnType<typeof build>>>;
  const entries: Array<Entry | undefined> = [];
  buttons.forEach(
    (button, i) =>
      void build(button, i).then((entry) => {
        entries[i] = entry;
      }),
  );
  const rest = new THREE.Object3D();
  const hitMatrix = new THREE.Matrix4();
  const ray = new THREE.Raycaster();
  const ndc = new THREE.Vector2();
  const plane = new THREE.Plane(new THREE.Vector3(0, 0, 1));
  const inverse = new THREE.Matrix4();
  const offset = new THREE.Vector3();
  let previous = 0;
  return (pose: ModelPose, size: number, cx: number, cy: number, drag: CardDrag | null) => {
    // Intersect the pointer ray with either the original card or the raised hand plane.
    function projectGrip(x: number, y: number, space: THREE.Matrix4, z: number, out: THREE.Vector3) {
      ndc.set((2 * (x - cx)) / size, (2 * (cy - y)) / size);
      ray.setFromCamera(ndc, camera);
      plane.constant = -z;
      ray.ray.applyMatrix4(inverse.copy(space).invert()).intersectPlane(plane, out);
    }
    let carrying = false;
    const { open, time, reduced, bind, flight, depart, gather, tucked, portrait, px, py } = pose;
    const stack = entries.filter((entry): entry is Entry => !!entry);
    const dt = Math.min(0.08, Math.max(0, time - previous));
    previous = time;
    const motion = reduced ? 0 : 1;
    const square = THREE.MathUtils.smoothstep(bind, 0, 0.74);
    const spread = (1 - square) * (1 - flight * 0.9);
    const tilt = motion * (Math.sin(time * 0.69) * 3.1 - py * 14 - flight * 44 - depart * 70);
    const yaw = bind * 19 + motion * (-8 * (1 - bind) + px * 25 + Math.sin(time * 0.87) * 5.5);
    group.rotation.set(rad * (tilt - bind * 43), rad * yaw, rad * (bind * 30 - flight * 102 - depart * 98));
    const scale = ((portrait ? 0.875 : 0.84) * (1 - bind) + bind * 1.22) * (1 - 0.11 * tucked);
    const step = THREE.MathUtils.lerp(0.052, sleeveStep, square) * scale;
    // Square the hand first. Then grow the library from those six hidden cards.
    const depth = THREE.MathUtils.smoothstep(bind, 0.74, 1);
    const height = THREE.MathUtils.lerp(Math.max(0, stack.length - 1), remaining, depth);
    layers.visible = stack.length > 0 && square === 1;
    layers.count = Math.ceil(height);
    layers.scale.set(scale, scale, (scale * height) / Math.max(1, layers.count));
    group.position.set(0, 0, 0.5 * square * height * scale * sleeveStep).applyQuaternion(group.quaternion);
    group.updateMatrixWorld();
    const pinned = stack.some(({ button }) => button.getAttribute("aria-pressed") === "true");
    // Use the available space above the copy when inspecting a card on a phone.
    const zoomScale = portrait
      ? Math.min(1.85, (pose.h * 0.34 * handExtent) / (size * SLEEVE_HEIGHT))
      : 1.43;
    // Tilt the live print around the enlarged card's center using the shared
    // physical card inspector tilt while preserving exact full-viewport tanh range.
    const halfWidth = (size * zoomScale * SLEEVE_WIDTH) / (2 * handExtent);
    const dx = ((px + 0.5) * pose.w - cx) / halfWidth;
    const dy = ((py + 0.5) * pose.h - cy) / ((halfWidth * SLEEVE_HEIGHT) / SLEEVE_WIDTH);
    const inspectTilt = computePhysicalCardTilt(
      Math.atanh(Math.tanh(dx) * TANH_1),
      Math.atanh(Math.tanh(dy) * TANH_1),
      {
        mode: "inspect",
        timeSec: time,
        reducedMotion: reduced,
        maxPitchDeg: INSPECT_MAX_PITCH_DEG,
        maxYawDeg: INSPECT_MAX_YAW_DEG,
      },
    );
    const pitch = -inspectTilt.pitchRad;
    const turn = inspectTilt.yawRad;
    stack.forEach((entry, i) => {
      const { root, button, etching } = entry;
      const n = i - (stack.length - 1) / 2;
      const selected = open && button.getAttribute("aria-pressed") === "true";
      const held = drag?.button === button;
      if (held && entry.carry?.drag !== drag) {
        const grip = new THREE.Vector3();
        projectGrip(drag.startX, drag.startY, root.matrixWorld, 0, grip);
        const gripState = createCardDragGripState({
          visualId: `site-hand-${i}`,
          pointerId: 0,
          clientX: drag.startX,
          clientY: drag.startY,
          gripLocal: grip,
        });
        gripState.held = true;
        entry.carry = {
          drag,
          grip,
          position: new THREE.Vector3(),
          gripState,
          start: time,
          time,
        };
      } else if (
        !held &&
        entry.carry &&
        (reduced || !open || !dt || selected || time - entry.carry.time >= returnDuration)
      ) {
        entry.carry = null;
      }
      const focus =
        open &&
        !drag &&
        !entry.carry &&
        !pinned &&
        (button.matches(":focus-visible") || (hover.matches && button.matches(":hover")));
      const carry = entry.carry;
      const ease = reduced || !dt || !open ? 1 : 1 - Math.exp(-dt * (carry && !held ? 11 : 18));
      entry.lift += (Number(held || focus || selected) - entry.lift) * ease;
      entry.zoom += (Number(held || selected) - entry.zoom) * ease;
      const { lift, zoom } = entry;
      const lead = i === stack.length - 1 ? gather : 0;
      root.visible = !layers.visible || i === stack.length - 1;
      rest.position.set(
        n * SLEEVE_WIDTH * (portrait ? 0.232 : 0.29) * spread,
        (0.25 - n * n * 0.051) * SLEEVE_WIDTH * spread,
        (i + 1 - stack.length) * step,
      );
      rest.rotation.set(0, 0, -rad * n * 10.9 * spread);
      rest.scale.setScalar(scale);
      rest.updateMatrix();
      root.position.copy(rest.position);
      root.position.x *= (1 - zoom) * (1 - 0.12 * lift);
      root.position.y = (root.position.y + 0.32 * lift) * (1 - zoom);
      root.position.z += lift * 0.54 + zoom * 0.61;
      let pitchX = pitch;
      let turnY = turn;
      let roll = 0;
      if (carry && !reduced) {
        const dragTilt = updateCardDragGrip(
          carry.gripState,
          carry.drag.x,
          carry.drag.y,
          dt,
          halfWidth,
          { reducedMotion: reduced },
        );
        const blend = 1 - Math.exp(-18 * (time - carry.start));
        pitchX = THREE.MathUtils.lerp(
          pitch,
          dragTilt.pitchRad + rad * 2 * Math.sin(time * 1.21),
          blend,
        );
        turnY = THREE.MathUtils.lerp(
          turn,
          dragTilt.yawRad + rad * 2 * Math.sin(time * 0.92),
          blend,
        );
        roll = dragTilt.rollRad;
      }
      root.rotation.set(
        (pitchX - group.rotation.x) * zoom,
        (turnY - group.rotation.y) * zoom,
        rest.rotation.z * (1 - lift) + roll * zoom,
        "ZYX",
      );
      root.scale.setScalar(THREE.MathUtils.lerp(rest.scale.x + lift * 0.09, zoomScale, zoom));
      if (carry) {
        carrying = true;
        const t = held ? 0 : (time - carry.time) / returnDuration;
        // Carry parallel to the screen, above the tilted fan, at the inspector's apparent size.
        const perspective = (camera.position.z - carryDepth) / (camera.position.z - root.position.z);
        root.scale.multiplyScalar(THREE.MathUtils.lerp(perspective, 1, t * t));
        if (held) {
          // Preserve the point under the finger even as the sleeve straightens and tilts.
          offset
            .copy(carry.grip)
            .multiply(root.scale)
            .applyQuaternion(root.quaternion)
            .applyQuaternion(group.quaternion);
          projectGrip(drag.x, drag.y, scene.matrixWorld, carryDepth + offset.z, carry.position);
          group.worldToLocal(carry.position.sub(offset));
          carry.time = time;
          root.position.copy(carry.position);
        } else {
          // Ease into the live slot, keeping the card above its neighbors until it lands.
          root.position.copy(rest.position).lerp(carry.position, (1 - t) ** 3);
          root.position.z = THREE.MathUtils.lerp(carry.position.z, rest.position.z, t * t);
        }
      }
      if (open) {
        if (selected || carry) root.updateMatrix();
        hitMatrix.multiplyMatrices(group.matrixWorld, selected || carry ? root.matrix : rest.matrix);
        hitRegion(button, hitMatrix, camera, size, cx, cy);
      }
      if (button.hidden) button.hidden = false;
      if (etching) {
        etching.visible = lead > 0;
        etching.material.opacity = lead * 0.7;
      }
    });
    return carrying;
  };
}
