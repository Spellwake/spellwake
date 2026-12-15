import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import type { PetSpec } from "./pets";
import { petGeometry, readPetPart } from "./pet-bakes";

export const V = (x = 0, y = 0, z = 0) => new T.Vector3(x, y, z),
  M = () => new T.Matrix4(),
  X = V(1),
  Y = V(0, 1),
  Z = V(0, 0, 1);
export const rot = (axis: T.Vector3, a: number) =>
    M().makeRotationAxis(axis, a),
  shift = (x: number, y: number, z: number) => M().makeTranslation(x, y, z);
export const pivot = (p: T.Vector3, m: T.Matrix4) =>
  shift(p.x, p.y, p.z)
    .multiply(m)
    .multiply(shift(-p.x, -p.y, -p.z));
export const smooth = (a: number, b: number, t: number) =>
    T.MathUtils.smoothstep(t, a, b),
  peak = (t: number, c: number, w: number) => Math.exp(-(((t - c) / w) ** 2)),
  gate = (t: number, a: number, b: number, c: number, d: number) =>
    smooth(a, b, t) - smooth(c, d, t);

export type Rig = {
  scene: T.Group;
  duration: number;
  draw: (time: number, age: number) => void;
  framing: (age: number) => [span: number, height: number];
  trigger?: () => void;
  dispose?: () => void;
};
interface Resources {
  create: (table: boolean) => Rig;
  dispose: () => void;
}
type Settings = {
  name: string;
  azimuth: number;
  elevation: number;
  scale: number;
  pick: readonly [number, number, number, number];
  load: (base: string) => Promise<Resources>;
};

/** One immutable set of bakes per seat group. Each pet owns its animation and materials. */
export function companion(spec: Settings): Pick<PetSpec, "load" | "subject"> {
  function instance(shared: Resources, table: boolean) {
    const rig = shared.create(table);
    let start = -100;
    const flare = (time: number) => {
      if (time - start < rig.duration) return;
      start = time;
      rig.trigger?.();
    };
    rig.draw(0, -100);
    return {
      rig,
      flare,
      isFlaring: (time: number) => start >= 0 && time - start < rig.duration,
      age: (time: number) => time - start,
      dispose() {
        rig.dispose?.();
        const materials = new Set<T.Material>();
        rig.scene.traverse((obj) => {
          if (obj instanceof T.Mesh || obj instanceof T.Points) {
            if (!obj.geometry.userData.sharedPetBake) obj.geometry.dispose();
            for (const m of Array.isArray(obj.material)
              ? obj.material
              : [obj.material])
              materials.add(m);
          }
        });
        for (const m of materials) m.dispose();
      },
    };
  }
  return {
    async subject(base, trigger, preview): Promise<Model3DSubject> {
      const shared = await spec.load(base);
      const state = instance(shared, false),
        { rig } = state;
      const reduced = matchMedia("(prefers-reduced-motion: reduce)");
      let camera: T.PerspectiveCamera,
        last = trigger.current;
      function frame(age: number) {
        const [span, height] = rig.framing(age);
        const d = (span * Math.max(1, 1 / camera.aspect)) / 0.517;
        const a = spec.azimuth,
          e = spec.elevation;
        rig.scene.position.y = -height;
        camera.position.set(
          d * Math.sin(a) * Math.cos(e),
          d * Math.sin(e),
          d * Math.cos(a) * Math.cos(e),
        );
        camera.lookAt(0, 0, 0);
      }
      return {
        object: rig.scene,
        exposure: 0.85,
        lights: petLights(),
        configureCamera(c, w, h) {
          camera = c;
          c.aspect = w / h;
          c.fov = 29;
          frame(-1);
          c.updateProjectionMatrix();
        },
        update(time) {
          if (!preview) return;
          if (trigger.current !== last) {
            last = trigger.current;
            state.flare(time);
          }
          const age = state.age(time);
          rig.draw(reduced.matches ? 0 : time, age);
          frame(reduced.matches ? -1 : age);
        },
        dispose() {
          state.dispose();
          shared.dispose();
        },
      };
    },
    async load(base) {
      const shared = await spec.load(base);
      return {
        dispose: shared.dispose,
        create() {
          const state = instance(shared, true),
            { rig } = state;
          const root = new T.Group();
          root.name = spec.name;
          rig.scene.rotation.y = -spec.azimuth;
          rig.scene.scale.setScalar(spec.scale);
          root.add(rig.scene);
          const pick = new T.Mesh(
            new T.SphereGeometry(1, 14, 10),
            new T.MeshBasicMaterial({ visible: false }),
          );
          const [height, x, y, z] = spec.pick;
          pick.position.y = height;
          pick.scale.set(x, y, z);
          root.add(pick);
          return {
            root,
            pick,
            flare: state.flare,
            isFlaring: state.isFlaring,
            tick(time, reduced, offset) {
              const age = state.age(time);
              rig.draw(reduced ? 0 : time + offset, age);
              return !reduced || age < rig.duration;
            },
            dispose() {
              root.removeFromParent();
              pick.geometry.dispose();
              pick.material.dispose();
              state.dispose();
            },
          };
        },
      };
    },
  };
}
export function petLights() {
  const sun = (c: number, str: number, x: number, y: number, z: number) => {
    const l = new T.DirectionalLight(c, str);
    l.position.set(x, y, z);
    return l;
  };
  return [
    new T.HemisphereLight(0xcee2ff, 0x7b566b, 0.77),
    sun(0xffebcf, 2.33, -4, 6, 4),
    sun(0x9ddfff, 4.21, 3, 3, -4),
    sun(0xffb468, 3.32, -5, 2, -4),
  ];
}

/** Keep one interleaved vertex buffer. Split indices by articulated part once, even for repeated seats. */
export async function loadParts(
  base: string,
  name: "bracken" | "opal" | "vesper",
  n: number,
  triangles: number,
  count: number,
) {
  const data = await readPetPart(
    base,
    name,
    "model",
    8 + n * 60 + triangles * 12,
  );
  const geometry = petGeometry(data, n, triangles);
  const buf = new Float32Array(data, 8, n * 15);
  const lists = Array.from({ length: count }, () => [] as number[]);
  for (const j of geometry.getIndex()!.array) {
    const list = lists[buf[j * 15 + 11]! - 1];
    if (!list) throw new Error("Invalid pet rig");
    list.push(j);
  }
  const parts = lists.map((list) => {
    if (!list.length) throw new Error("Missing pet part");
    const geo = new T.BufferGeometry();
    for (const [k, a] of Object.entries(geometry.attributes))
      geo.setAttribute(k, a);
    geo.setIndex(list);
    geo.userData.sharedPetBake = true;
    return geo;
  });
  return {
    buf,
    parts,
    dispose() {
      for (const part of parts) part.dispose();
      geometry.dispose();
    },
  };
}
export function model(
  scene: T.Object3D,
  data: Awaited<ReturnType<typeof loadParts>>,
  finish: T.Material | ((id: number) => T.Material),
) {
  const parts = data.parts.map((geo, i) => {
    const mesh = new T.Mesh(
      geo,
      typeof finish === "function" ? finish(i + 1) : finish,
    );
    mesh.matrixAutoUpdate = false;
    mesh.frustumCulled = false;
    scene.add(mesh);
    return mesh;
  });
  function set(id: number, m: T.Matrix4) {
    const part = parts[id - 1]!;
    part.matrix.copy(m);
    part.matrixWorldNeedsUpdate = true;
  }
  return { parts, set, buf: data.buf };
}
export function shadow(scene: T.Group, color = 0x01040a) {
  const mesh = new T.Mesh(
    new T.PlaneGeometry(2, 2),
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: {
        strength: { value: 0.9 },
        ink: { value: new T.Color(color) },
      },
      vertexShader: `varying vec2 d;void main(){d=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `varying vec2 d;uniform vec3 ink;uniform float strength;void main(){gl_FragColor=vec4(ink,strength*pow(max(0.,1.-dot(d,d)),3.));}`,
    }),
  );
  mesh.rotation.x = -Math.PI / 2;
  scene.add(mesh);
  return (x: number, z: number, w: number, l: number, a: number) => {
    mesh.position.set(x, 0.003, z);
    mesh.scale.set(w, l, 1);
    mesh.material.uniforms.strength!.value = a;
  };
}
export function surface(frag = "", vertex = "", uniforms = {}) {
  const mat = new T.MeshStandardMaterial({
    vertexColors: true,
    metalness: 0,
    roughness: 0.57,
    side: T.DoubleSide,
    envMapIntensity: 0.42,
  });
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader =
      "varying vec3 P,F,B; attribute vec3 props,baked;\n" +
      shader.vertexShader.replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
 P=position;F=props;B=baked;` + vertex,
      );
    shader.fragmentShader =
      "varying vec3 P,F,B;\n" +
      shader.fragmentShader
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
 roughnessFactor=F.y;`,
        )
        .replace(
          "#include <opaque_fragment>",
          `
 outgoingLight*=mix(.45,1.11,sqrt(B.x));
 outgoingLight+=F.x*diffuseColor.rgb*2.;
 ` +
            frag +
            "\n#include <opaque_fragment>",
        );
  };
  mat.customProgramCacheKey = () => frag + vertex;
  return mat;
}
