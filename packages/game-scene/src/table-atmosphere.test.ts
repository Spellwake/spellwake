import { ALL_COSMETIC_DICE_3D_SPECS, buildDice3DAssembly } from "./cosmetic-dice-3d";
import { expect, test } from "bun:test";
import * as THREE from "three";
import { specialtyMaterial } from "./specialty-sleeve";
import { TableAtmosphere } from "./table-atmosphere";

function compile(material: THREE.Material) {
  const source = material instanceof THREE.ShaderMaterial ? material : THREE.ShaderLib.standard;
  const shader = {
    uniforms: {},
    vertexShader: source.vertexShader,
    fragmentShader: source.fragmentShader,
  } as Parameters<THREE.Material["onBeforeCompile"]>[0];
  material.onBeforeCompile(shader, {} as THREE.WebGLRenderer);
  return shader;
}

test("room changes and reversal update the same uniforms for all seats", () => {
  const light = new TableAtmosphere();
  const mat = new THREE.MeshPhysicalMaterial();
  light.attach(mat);
  const { uniforms } = compile(mat);
  const fill = uniforms.uSpillFill!.value as THREE.Vector4;
  const sources = uniforms.uSpillSources!.value as THREE.Vector4;
  expect(fill.w).toBe(0);
  const seats = [{ cx: -24, mw: 24 }, { cx: 0, mw: 24 }, { cx: 24, mw: 24 }];
  light.sync("deepforge", seats);
  expect(fill.x).toBeGreaterThan(fill.z);
  expect(sources.toArray()).toEqual([-36.3, -4, 36.3, 4]);
  light.sync("mothlight-hollow", seats.slice(1), true);
  expect(fill.z).toBeGreaterThan(fill.x);
  expect(sources.toArray()).toEqual([36.3, 4, -12.3, -2]);
  light.sync("unknown", seats);
  expect(fill.w).toBe(0);
  light.sync("deepforge", []);
  expect(fill.w).toBeGreaterThan(0);
  light.sync(undefined, []);
  expect(fill.w).toBe(0);
});

test("shared finishes keep their own shaders and portraits and flames stay untouched", () => {
  const mat = new THREE.MeshStandardMaterial();
  mat.customProgramCacheKey = () => "weave";
  mat.onBeforeCompile = shader => { shader.uniforms.weave = { value: 1 }; };
  const portrait = new THREE.MeshBasicMaterial();
  const glow = new THREE.MeshStandardMaterial({ blending: THREE.AdditiveBlending });
  const root = new THREE.Group();
  root.add(new THREE.Mesh(new THREE.BoxGeometry(), [mat, portrait, glow, mat]));
  const light = new TableAtmosphere();
  light.attachGroup(root);
  light.attachGroup(root);
  expect(mat.customProgramCacheKey()).toBe("weave:spill");
  expect(compile(mat).uniforms.weave!.value).toBe(1);
  expect(compile(portrait).uniforms.uSpillFill).toBeUndefined();
  expect(compile(glow).uniforms.uSpillFill).toBeUndefined();
});

test("gilded specialty sleeves retain the foil shader and scope light to the board batch", () => {
  const mat = specialtyMaterial(4, new THREE.Texture(), new THREE.Texture());
  new TableAtmosphere().attach(mat, true);
  const { vertexShader, fragmentShader } = compile(mat);
  expect(vertexShader).toContain("float tableWeight = 0.0;");
  expect(vertexShader).toContain("length(modelMatrix[3].xyz)");
  expect(fragmentShader.match(/float rim\s*=/g)).toHaveLength(1);
  expect(fragmentShader).toContain("uSpillLeft");
  expect(fragmentShader.indexOf("gl_FragColor.rgb +=")).toBeLessThan(
    fragmentShader.indexOf("#include <colorspace_fragment>"),
  );
});

test("both faces of every coin retain the metal finish under room lighting", async () => {
  const light = new TableAtmosphere();
  for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
    const set = buildDice3DAssembly(spec);
    light.attachGroup(set.coin!);
    await set.ready;
    const pivot = set.coin!.userData.flipPivot as THREE.Group;
    const faces = pivot.children[0] as THREE.Mesh<THREE.BufferGeometry, THREE.Material[]>;
    expect(faces.geometry.groups.map((group) => group.materialIndex)).toEqual([1, 2]);
    for (const material of faces.material.slice(1)) {
      const shader = compile(material);
      expect(shader.fragmentShader).toContain("float edgeMask");
      expect(shader.uniforms.uSpillFill).toBeDefined();
    }
    set.dispose();
  }
});
