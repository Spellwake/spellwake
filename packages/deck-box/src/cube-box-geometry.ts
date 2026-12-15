import * as THREE from "three";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import {
  addLeatherShader,
  LEATHER_TILES_PER_UNIT,
  setLeatherSurface,
  type LeatherMaps,
} from "./leather-material";

type Standard = THREE.MeshStandardMaterial;
type Point = [number, number, number];

function block(
  parent: THREE.Group,
  material: Standard,
  size: Point,
  position: Point,
  radius: number,
  segments = 4,
): THREE.Mesh {
  const geometry = new RoundedBoxGeometry(...size, segments, radius);
  const mesh = new THREE.Mesh(geometry, material);
  mesh.position.set(...position);
  mesh.castShadow = true;
  mesh.receiveShadow = true;
  parent.add(mesh);
  return mesh;
}

/** Measure each panel along its flat face and the two half-rounds at its ends. */
function leatherBlock(
  parent: THREE.Group,
  material: Standard,
  size: Point,
  position: Point,
  radius: number,
  segments = 4,
) {
  const mesh = block(parent, material, size, position, radius, segments);
  const geometry = mesh.geometry;
  const uv = geometry.getAttribute("uv");
  const grain = new THREE.BufferAttribute(new Float32Array(uv.count * 2), 2);
  const panel = new THREE.BufferAttribute(new Float32Array(uv.count * 2), 2);
  const inset = Math.min(radius, Math.min(...size) / 2) * (2 - Math.PI / 2);
  for (const { start, count, materialIndex } of geometry.groups) {
    const axis = Math.floor((materialIndex ?? 0) / 2);
    const w = (axis === 0 ? size[2] : size[0]) - inset;
    const h = (axis === 1 ? size[2] : size[1]) - inset;
    for (let i = start; i < start + count; i++) {
      grain.setXY(
        i,
        (uv.getX(i) - 0.5) * w * LEATHER_TILES_PER_UNIT,
        (uv.getY(i) - 0.5) * h * LEATHER_TILES_PER_UNIT,
      );
      panel.setXY(i, w / 2, h / 2);
    }
  }
  geometry.setAttribute("uv1", grain);
  geometry.setAttribute("panelHalfSize", panel);
  return mesh;
}

/** Circular corners keep the thread spacing consistent through each turn. */
function outline(width: number, height: number, r: number): THREE.Shape {
  const x = width / 2 - r,
    y = height / 2 - r,
    q = Math.PI / 2;
  const path = new THREE.Shape();
  path.moveTo(-x, -height / 2);
  path.lineTo(x, -height / 2);
  path.absarc(x, -y, r, -q, 0, false);
  path.lineTo(width / 2, y);
  path.absarc(x, y, r, 0, q, false);
  path.lineTo(-x, height / 2);
  path.absarc(-x, y, r, q, 2 * q, false);
  path.lineTo(-width / 2, -y);
  path.absarc(-x, -y, r, 2 * q, 3 * q, false);
  return path;
}

function piping(
  parent: THREE.Group,
  shape: THREE.Shape,
  z: number,
  radius: number,
  material: Standard,
) {
  const points = shape
    .getPoints(10)
    .slice(0, -1)
    .map(({ x, y }) => new THREE.Vector3(x, y, z));
  const curve = new THREE.CatmullRomCurve3(points, true);
  const geometry = new THREE.TubeGeometry(curve, 224, radius, 10, true);
  const uv = geometry.getAttribute("uv");
  for (let i = 0; i < uv.count; i++)
    uv.setXY(i, uv.getX(i) * 4.6, uv.getY(i) * Math.PI * radius * 1.34);
  parent.add(new THREE.Mesh(geometry, material));
}

const SEAM_DEPTH = 0.004;
const BASE_WIDTH = 2.34;
const BASE_DEPTH = 1.165;
const BASE_RADIUS = 0.053;
export const CUBE_FLAP_WIDTH = 2.375;
export const CUBE_FLAP_HEIGHT = 1.18;
const FLAP_DEPTH = 0.15;
const BEND_RADIUS = 0.06;
const BEND_START = CUBE_FLAP_HEIGHT / 2 - BEND_RADIUS;
const ARC = (BEND_RADIUS * Math.PI) / 2;
const PRINT_HEIGHT = CUBE_FLAP_HEIGHT - BEND_RADIUS + ARC;
export const CUBE_PRINT_ASPECT = CUBE_FLAP_WIDTH / PRINT_HEIGHT;

/** Continue the ink from the front around the top radius of the same piece of leather. */
function printedFlap(parent: THREE.Group, hide: Standard, ink: Standard) {
  const panel = leatherBlock(
    parent,
    hide,
    [CUBE_FLAP_WIDTH, CUBE_FLAP_HEIGHT, FLAP_DEPTH],
    [0, 0, 0],
    BEND_RADIUS,
    8,
  );
  panel.name = "PrintedFlap";
  const { geometry } = panel;
  const pos = geometry.getAttribute("position");
  const uv = geometry.getAttribute("uv");
  const grain = geometry.getAttribute("uv1");
  const halfSize = geometry.getAttribute("panelHalfSize");
  // RoundedBoxGeometry uses the six BoxGeometry groups. The top and front
  // share a continuous developed UV. The lining and cut edges remain dyed.
  panel.material = [hide, ink];
  for (const group of geometry.groups) {
    const top = group.materialIndex === 2;
    const printed = top || group.materialIndex === 4;
    group.materialIndex = printed ? 1 : 0;
    if (!printed) continue;
    for (let i = group.start; i < group.start + group.count; i++) {
      const y = pos.getY(i);
      const z = pos.getZ(i) - (FLAP_DEPTH / 2 - BEND_RADIUS);
      const distance =
        y <= BEND_START && !top
          ? ARC + BEND_START - y
          : BEND_RADIUS *
            Math.atan2(Math.max(0, z), Math.max(0, y - BEND_START));
      uv.setXY(i, pos.getX(i) / CUBE_FLAP_WIDTH + 0.5, distance / PRINT_HEIGHT);
      // Only the ink stops at the fold. Continue the grain across the flat
      // return, keeping matching coordinates on both sides of the join.
      const along = distance + Math.min(0, z);
      grain.setXY(
        i,
        pos.getX(i) * LEATHER_TILES_PER_UNIT,
        (along - PRINT_HEIGHT / 2) * LEATHER_TILES_PER_UNIT,
      );
      halfSize.setXY(i, CUBE_FLAP_WIDTH / 2, PRINT_HEIGHT / 2);
    }
  }
}

/**
 * A continuous groove with individual saddle stitches at roughly 4 mm pitch.
 * Divide the full arc length evenly so the last stitch meets the first one
 * without doubling up at the corners. Thread arches out of the leather.
 */
function stitchSeam(
  parent: THREE.Group,
  thread: Standard,
  groove: Standard,
  path: THREE.Shape,
  surface: "flap" | "base",
) {
  const flap = surface === "flap";
  const count = Math.round(path.getLength() / 0.04);
  const arch = new THREE.QuadraticBezierCurve3(
    new THREE.Vector3(-0.017, -0.0018, 0),
    new THREE.Vector3(0, 0, 0.017),
    new THREE.Vector3(0.017, 0.0018, 0),
  );
  const stitch = new THREE.TubeGeometry(arch, 8, 0.0046, 8);
  // Darken the ends where the thread enters the punched leather.
  const uv = stitch.getAttribute("uv");
  const color = new THREE.BufferAttribute(new Float32Array(uv.count * 3), 3);
  for (let i = 0; i < uv.count; i++) {
    const rise = Math.sin(Math.PI * uv.getX(i));
    const shade = 0.12 + 0.88 * rise;
    color.setXYZ(i, shade, shade, shade);
  }
  stitch.setAttribute("color", color);
  const seam = new THREE.InstancedMesh(stitch, thread, count);
  seam.name = flap ? "FlapStitches" : "BaseStitches";
  const matrix = new THREE.Matrix4();
  const baseHeight = 0.065;
  const flapHeight = FLAP_DEPTH / 2 - SEAM_DEPTH;
  for (let i = 0; i < count; i++) {
    // CurvePath.getPoint already parametrizes the lines and arcs by length.
    const t = (i + 0.5) / count;
    const point = path.getPoint(t);
    const angle = path.getTangent(t).angle();
    if (flap) {
      matrix.makeRotationZ(angle).setPosition(point.x, point.y, flapHeight);
    } else {
      // Turn the thread outwards as it passes from the front to each side.
      matrix.makeRotationY(angle).setPosition(point.x, baseHeight, -point.y);
    }
    seam.setMatrixAt(i, matrix);
  }
  parent.add(seam);

  const channel = new THREE.Group();
  if (flap) channel.position.z = flapHeight;
  else {
    channel.position.y = baseHeight;
    channel.rotation.x = -Math.PI / 2;
  }
  piping(channel, path, 0, 0.0044, groove);
  parent.add(channel);
}

function sleeves(root: THREE.Group, brass: Standard) {
  const matte = new THREE.MeshStandardMaterial({
    color: 0x0d0b0f,
    roughness: 0.74,
    envMapIntensity: 0.24,
  });
  const count = 220;
  const cards = new THREE.InstancedMesh(
    new RoundedBoxGeometry(0.0091, 0.37, 0.99, 1, 0.003),
    matte,
    count,
  );
  const offset = new THREE.Matrix4();
  for (let i = 0; i < count; i++) {
    const stack = Math.floor(i / 55);
    const x = (stack - 1.5) * 0.535 + ((i % 55) - 27) * 0.0094;
    cards.setMatrixAt(
      i,
      offset.makeTranslation(x, 0.283 + 0.002 * Math.sin(i * 41), 0.003),
    );
  }
  cards.receiveShadow = true;
  root.add(cards);
  for (const x of [-0.535, 0, 0.535]) {
    block(root, brass, [0.015, 0.42, 1.004], [x, 0.279, 0.003], 0.007);
  }
}

/** Adapt the deck's wax finish to a panel with a real seam and no mana tooling. */
function finishPanel(
  material: Standard,
  maps: LeatherMaps,
  printed: boolean,
  closed?: THREE.IUniform<number>,
) {
  setLeatherSurface(material, maps);
  material.onBeforeCompile = (shader) => {
    addLeatherShader(shader, maps);
    shader.uniforms.printed = { value: printed ? 1 : 0 };
    shader.uniforms.apron = { value: closed ? 1 : 0 };
    shader.uniforms.closed = closed ?? { value: 0 };
    shader.vertexShader =
      `attribute vec2 panelHalfSize;
       varying vec4 vPanel;
       varying float apronY;
       ` +
      shader.vertexShader.replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
         vPanel = vec4(uv1 / ${LEATHER_TILES_PER_UNIT.toFixed(1)}, panelHalfSize);
         apronY = position.y + 0.18;`,
      );
    shader.fragmentShader =
      `varying vec4 vPanel;
       varying float apronY;
       uniform float printed;
       uniform float apron;
       uniform float closed;
       ` +
      shader.fragmentShader
        .replace(
          "#include <map_fragment>",
          `#include <map_fragment>
        vec2 border = max(vPanel.zw - abs(vPanel.xy), vec2(0.0));
        float corner = 1.0 - smoothstep(0.025, 0.22, length(border));
        float edge = 1.0 - smoothstep(0.012, 0.07, min(border.x, border.y));
        float fold = vPanel.y + vPanel.w;
        float printMask = printed * smoothstep(-0.034, 0.186, fold);
        float detail = 1.0 - printed * smoothstep(-0.134, 0.086, fold);
        float wear = waxLeather(diffuseColor.rgb, edge, corner, printMask, detail, 0.0, 1.0);

        if (apron > 0.5) {
          float underFlap = smoothstep(0.165, 0.278, apronY) * closed;
          float foot = smoothstep(0.0, 0.13, apronY);
          float sides = smoothstep(0.0, 0.16, border.x);
          diffuseColor.rgb *= (0.42 + 0.58 * foot) * (0.56 + 0.44 * sides) * (1.0 - 0.4 * underFlap);
        }`,
        )
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
         roughnessFactor = waxRoughness(roughnessFactor, wear, 1.0);`,
        );
  };
  material.customProgramCacheKey = () => "cube-waxed-leather-v2";
}

/** A stationary lined tray, a hinged top and an independently folding front. */
export function buildLuxuryCubeBoxRig(initialTrimColor: THREE.Color) {
  const root = new THREE.Group();
  root.name = "SpellwakeCubeVault";
  const hide = new THREE.MeshStandardMaterial({ name: "Cube_Hide" });
  const base = new THREE.MeshStandardMaterial({ name: "Cube_Base" });
  const apron = new THREE.MeshStandardMaterial({ name: "Cube_Apron" });
  const closed = { value: 1 };
  const thread = new THREE.MeshStandardMaterial({
    name: "Cube_Thread",
    color: new THREE.Color(0.016, 0.019, 0.026),
    vertexColors: true,
    roughness: 0.4,
  });
  const groove = new THREE.MeshStandardMaterial({
    color: 0x0b0708,
    roughness: 0.92,
  });
  const brass = new THREE.MeshStandardMaterial({
    name: "Cube_Brass",
    color: initialTrimColor,
    roughness: 0.35,
    metalness: 0.93,
    envMapIntensity: 0.64,
  });
  const suede = new THREE.MeshStandardMaterial({
    name: "Cube_Suede",
    roughness: 1,
  });
  const frontArtMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_Print",
  });

  // Only the perimeter of the tray surrounds the cards. A solid lid or base
  // through this space would hide the sleeves when the flap opens.
  leatherBlock(
    root,
    apron,
    [BASE_WIDTH, 0.36, BASE_DEPTH],
    [0, 0.18, 0],
    BASE_RADIUS,
  );
  leatherBlock(root, base, [2.3, 1.22, 0.11], [0, 0.714, -0.525], 0.052);
  for (const side of [-1, 1]) {
    leatherBlock(
      root,
      base,
      [0.103, 1.23, 1.13],
      [side * 1.116, 0.714, 0],
      0.05,
    );
  }
  block(root, suede, [2.19, 0.052, 0.062], [0, 0.352, 0.535], 0.016);
  const foot = outline(
    BASE_WIDTH - 2 * SEAM_DEPTH,
    BASE_DEPTH - 2 * SEAM_DEPTH,
    BASE_RADIUS - SEAM_DEPTH,
  );
  stitchSeam(root, thread, groove, foot, "base");
  sleeves(root, brass);

  const lid = new THREE.Group();
  lid.position.set(0, 1.375, -0.525);
  root.add(lid);
  leatherBlock(lid, hide, [2.38, 0.155, 1.265], [0, 0, 0.565], 0.076);
  const fold = new THREE.Group();
  fold.position.set(0, 0, 1.143);
  lid.add(fold);
  const flap = new THREE.Group();
  // Keep the top roll tangent to the lid while exposing the leather apron.
  flap.position.y = 0.079 - CUBE_FLAP_HEIGHT / 2;
  fold.add(flap);
  printedFlap(flap, hide, frontArtMaterial);
  const seam = outline(CUBE_FLAP_WIDTH - 0.13, CUBE_FLAP_HEIGHT - 0.13, 0.09);
  stitchSeam(flap, thread, groove, seam, "flap");

  return {
    root,
    frontArtMaterial,
    leatherMaterials: [hide, apron, base],
    setLeather(maps: LeatherMaps) {
      finishPanel(hide, maps, false);
      finishPanel(base, maps, false);
      finishPanel(apron, maps, false, closed);
      finishPanel(frontArtMaterial, maps, true);
    },
    setPose(fraction: number) {
      closed.value = 1 - fraction;
      lid.rotation.x = -0.172 * fraction;
      fold.rotation.x = -0.365 * fraction;
    },
    setFinish(dye: THREE.Color, trim: THREE.Color) {
      hide.color.copy(dye).multiplyScalar(0.74);
      base.color.copy(dye).multiplyScalar(0.64);
      apron.color.copy(dye).multiplyScalar(0.76);
      suede.color.copy(dye).multiplyScalar(0.42);
      brass.color.copy(trim).multiply(new THREE.Color(0xf1d8c3));
    },
  };
}
