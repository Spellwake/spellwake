import * as T from "three";
import { M, V } from "./companion";

/**
 * A small modelling kit for companions built in code. Everything lands in one
 * vertex buffer with a joint and a material number, so a pet is a single draw.
 */
export type Skin = {
  color: T.Color;
  rough: number;
  metal?: number;
  glow?: number;
  kind?: number;
};
type Paint = Skin | ((p: T.Vector3, u: number, v: number) => Skin);
type Surface = (u: number, v: number, out: T.Vector3) => void;
type Options = {
  joint?: number;
  place?: T.Matrix4;
  flip?: boolean;
  /** Hard edges, one normal per face. */
  facet?: boolean;
};
/** A ball that darkens what it faces, in the rest pose. */
export type Occluder = readonly [x: number, y: number, z: number, radius: number];

const TAU = Math.PI * 2;
export const hue = (hex: number) => new T.Color(hex);
/** The path through these points, as plain numbers for radii and profiles. */
export function track(...stops: (readonly [at: number, value: number])[]) {
  return (t: number) => {
    let i = 1;
    while (i < stops.length - 1 && t > stops[i]![0]) i++;
    const [a, p] = stops[i - 1]!,
      [b, q] = stops[i]!;
    const u = Math.min(1, Math.max(0, (t - a) / (b - a)));
    return p + (q - p) * u * u * (3 - 2 * u);
  };
}

export function forms() {
  const data: number[] = [],
    index: number[] = [];
  const STRIDE = 17;
  const count = () => data.length / STRIDE;

  function put(p: T.Vector3, n: T.Vector3, u: number, v: number, paint: Paint, joint: number) {
    const s = typeof paint === "function" ? paint(p, u, v) : paint;
    data.push(
      p.x, p.y, p.z, n.x, n.y, n.z, s.color.r, s.color.g, s.color.b,
      s.rough, s.metal ?? 0, joint, s.kind ?? 0, 1, u, v, s.glow ?? 0,
    );
  }

  /** Any surface from two parameters. Winding follows du × dv. */
  function sheet(at: Surface, nu: number, nv: number, paint: Paint, o: Options = {}) {
    const { joint = 0, place, flip = false, facet = false } = o;
    const point = (u: number, v: number, out: T.Vector3) => {
      at(u, v, out);
      if (place) out.applyMatrix4(place);
      return out;
    };
    const e = 1e-3;
    const a = V(), b = V(), c = V(), d = V(), p = V(), n = V();
    if (facet) {
      for (let j = 0; j < nv; j++)
        for (let i = 0; i < nu; i++) {
          const q = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]].map(
            ([x, y]) => [point(x! / nu, y! / nv, V()), x! / nu, y! / nv] as const,
          );
          n.crossVectors(c.subVectors(q[2]![0], q[0]![0]), d.subVectors(q[3]![0], q[1]![0]));
          if (n.lengthSq() < 1e-14) continue;
          n.normalize().multiplyScalar(flip ? -1 : 1);
          const base = count();
          for (const [at3, u, v] of q) put(at3, n, u, v, paint, joint);
          index.push(...(flip ? [0, 2, 1, 0, 3, 2] : [0, 1, 2, 0, 2, 3]).map((k) => base + k));
        }
      return;
    }
    const base = count();
    for (let j = 0; j <= nv; j++)
      for (let i = 0; i <= nu; i++) {
        const u = i / nu, v = j / nv;
        point(u, v, p);
        // Step off a pole, where one of the two directions vanishes.
        let w = v;
        for (let k = 0; k < 2; k++) {
          point(u + e, w, a); point(u - e, w, b);
          point(u, w + e, c); point(u, w - e, d);
          n.crossVectors(a.sub(b), c.sub(d));
          if (n.lengthSq() > 1e-16) break;
          w = v < 0.5 ? v + 6e-3 : v - 6e-3;
        }
        n.normalize().multiplyScalar(flip ? -1 : 1);
        put(p, n, u, v, paint, joint);
      }
    for (let j = 0; j < nv; j++)
      for (let i = 0; i < nu; i++) {
        const q = base + j * (nu + 1) + i, r = q + nu + 1;
        if (flip) index.push(q, r, q + 1, q + 1, r, r + 1);
        else index.push(q, q + 1, r, q + 1, r + 1, r);
      }
  }

  /** Turned on a lathe. The profile runs bottom to top as radius and height. */
  function lathe(profile: readonly (readonly [r: number, y: number])[], paint: Paint, o: Options & { sides?: number; rings?: number; oval?: number } = {}) {
    const { sides = 48, rings = profile.length * 4, oval = 1 } = o;
    const curve = o.facet
      ? undefined
      : new T.CatmullRomCurve3(profile.map(([r, y]) => V(r, y)), false, "centripetal");
    const q = V();
    sheet(
      (u, v, out) => {
        if (curve) curve.getPoint(Math.min(1, Math.max(0, v)), q);
        else {
          const x = Math.min(profile.length - 1.0001, Math.max(0, v * (profile.length - 1)));
          const [r0, y0] = profile[Math.floor(x)]!, [r1, y1] = profile[Math.floor(x) + 1]!;
          q.set(r0 + (r1 - r0) * (x % 1), y0 + (y1 - y0) * (x % 1), 0);
        }
        const r = Math.max(0, q.x);
        out.set(r * Math.sin(u * TAU), q.y, r * Math.cos(u * TAU) * oval);
      },
      sides, o.facet ? profile.length - 1 : rings, paint, o,
    );
  }

  /** An ellipsoid, optionally pushed about by shape. v climbs from the bottom pole. */
  function ball(at: T.Vector3, size: T.Vector3, paint: Paint, o: Options & { sides?: number; rings?: number; turn?: T.Euler; shape?: (p: T.Vector3) => void } = {}) {
    const { sides = 32, rings = 20, turn, shape } = o;
    const q = turn ? new T.Quaternion().setFromEuler(turn) : undefined;
    sheet(
      (u, v, out) => {
        const r = Math.sin(Math.PI * v);
        out.set(r * Math.sin(u * TAU), -Math.cos(Math.PI * v), r * Math.cos(u * TAU));
        shape?.(out);
        out.multiply(size);
        if (q) out.applyQuaternion(q);
        out.add(at);
      },
      sides, rings, paint, o,
    );
  }

  /** A round section swept along points, with frames carried along without twist. */
  function tube(points: T.Vector3[], radius: (t: number) => number, paint: Paint, o: Options & { sides?: number; steps?: number; closed?: boolean; flat?: number } = {}) {
    const { sides = 12, steps = 32, closed = false, flat = 1 } = o;
    const curve = new T.CatmullRomCurve3(points, closed, "centripetal");
    const frames = curve.computeFrenetFrames(steps, closed);
    const centers = Array.from({ length: steps + 1 }, (_, i) => curve.getPointAt(i / steps));
    const n = V(), b = V(), c = V();
    sheet(
      (u, v, out) => {
        const x = Math.min(1, Math.max(0, v)) * steps, i = Math.min(steps - 1, Math.floor(x)), f = x - i;
        c.copy(centers[i]!).lerp(centers[i + 1]!, f);
        n.copy(frames.normals[i]!).lerp(frames.normals[i + 1]!, f);
        b.copy(frames.binormals[i]!).lerp(frames.binormals[i + 1]!, f);
        const r = radius(x / steps);
        out.copy(c).addScaledVector(n, Math.cos(u * TAU) * r).addScaledVector(b, Math.sin(u * TAU) * r * flat);
      },
      sides, steps, paint, o,
    );
  }
  function ringOf(radius: number, thick: number, paint: Paint, o: Options & { sides?: number; steps?: number } = {}) {
    const { sides = 12, steps = 48 } = o;
    sheet(
      (u, v, out) => {
        const r = radius + thick * Math.cos(u * TAU);
        out.set(r * Math.sin(v * TAU), r * Math.cos(v * TAU), thick * Math.sin(u * TAU));
      },
      sides, steps, paint, o,
    );
  }

  /** Shade each vertex by the balls it faces and by the table below, then upload. */
  function build(occluders: readonly Occluder[] = [], table = 0.55) {
    const d = new Float32Array(data);
    for (let i = 0; i < d.length; i += STRIDE) {
      const x = d[i]!, y = d[i + 1]!, z = d[i + 2]!;
      const nx = d[i + 3]!, ny = d[i + 4]!, nz = d[i + 5]!;
      let light = 1 - table * (0.5 - 0.5 * ny) * Math.exp(-Math.max(0, y) * 2.1);
      for (const [a, b, c, r] of occluders) {
        const dx = a - x, dy = b - y, dz = c - z;
        const l2 = dx * dx + dy * dy + dz * dz;
        if (l2 < r * r * 0.81) continue;
        const facing = (dx * nx + dy * ny + dz * nz) / Math.sqrt(l2);
        if (facing > 0) light *= 1 - Math.min(0.85, (facing * r * r) / l2);
      }
      d[i + 13] = Math.max(0.05, light);
    }
    const geometry = new T.BufferGeometry();
    const buffer = new T.InterleavedBuffer(d, STRIDE);
    for (const [key, size, offset] of [
      ["position", 3, 0], ["normal", 3, 3], ["color", 3, 6], ["props", 4, 9], ["baked", 4, 13],
    ] as const)
      geometry.setAttribute(key, new T.InterleavedBufferAttribute(buffer, size, offset));
    geometry.setIndex(index);
    geometry.userData.sharedPetBake = true;
    return geometry;
  }
  return { sheet, lathe, ball, tube, ringOf, build };
}

export const GLSL_NOISE = `
float hash3(vec3 p){p=fract(p*vec3(.1031,.103,.0973));p+=dot(p,p.yzx+33.33);return fract((p.x+p.y)*p.z);}
float noise3(vec3 p){
 vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(mix(hash3(i),hash3(i+vec3(1,0,0)),f.x),mix(hash3(i+vec3(0,1,0)),hash3(i+vec3(1,1,0)),f.x),f.y),
 mix(mix(hash3(i+vec3(0,0,1)),hash3(i+vec3(1,0,1)),f.x),mix(hash3(i+vec3(0,1,1)),hash3(i+1.),f.x),f.y),f.z);}
/** One at the line, falling off over its width, and never thinner than a pixel. */
float inkline(float d,float w){float a=max(w,fwidth(d));return (1.-smoothstep(a*.5,a*1.5,abs(d)))*min(1.,w/a+.25);}
`;

type Finish = {
  /** Number of pose matrices. */
  joints: number;
  uniforms?: Record<string, T.IUniform>;
  /** Declarations for the fragment stage, and for the vertex stage. */
  head?: string;
  vertexHead?: string;
  /** Moves the vertex after its joint. Writes to transformed and objectNormal. */
  vertex?: string;
  /** Sets diffuseColor, roughnessFactor, metalnessFactor and the relief height h. */
  surface?: string;
  /** Works on outgoingLight. rim is the grazing angle and ao the shading. */
  light?: string;
  settings?: T.MeshStandardMaterialParameters;
};

/** One lit material for a whole pet. kind is the material number, S the surface coordinates. */
export function finish(o: Finish) {
  const pose = { value: Array.from({ length: o.joints }, M) };
  const mat = new T.MeshStandardMaterial({ vertexColors: true, metalness: 0, roughness: 1, envMapIntensity: 0.62, ...o.settings });
  const passed = "varying vec3 P;varying vec4 K,B;\n";
  mat.onBeforeCompile = (s) => {
    Object.assign(s.uniforms, { pose }, o.uniforms);
    s.vertexShader = `uniform mat4 pose[${o.joints}];attribute vec4 props,baked;${passed}${o.vertexHead ?? ""}
` +
      s.vertexShader
        .replace("#include <beginnormal_vertex>", `#include <beginnormal_vertex>
 mat4 joint=pose[int(props.z+.5)];
 objectNormal=transpose(inverse(mat3(joint)))*objectNormal;
 vec3 transformed=(joint*vec4(position,1.)).xyz;
 P=position;K=props;B=baked;
 ${o.vertex ?? ""}`)
        .replace("#include <begin_vertex>", "");
    s.fragmentShader = passed + GLSL_NOISE + (o.head ?? "") + "\n" +
      s.fragmentShader
        .replace("#include <metalnessmap_fragment>", `#include <metalnessmap_fragment>
 roughnessFactor=K.x;metalnessFactor=K.y;
 int kind=int(K.w+.5);vec2 S=B.yz;float h=0.,ao=B.x,glow=B.w;
 ${o.surface ?? ""}`)
        .replace("#include <normal_fragment_maps>", `#include <normal_fragment_maps>
 {vec3 d1=dFdx(vViewPosition),d2=dFdy(vViewPosition);
 vec3 u=cross(d2,normal),v=cross(normal,d1);float det=dot(d1,u);
 // Hold the slope, so a hard step in h reads as an edge and not as glitter.
 vec3 slope=sign(det)*(dFdx(h)*u+dFdy(h)*v)/max(1e-7,abs(det));
 float steep=length(slope);
 normal=normalize(normal+slope*min(1.,.5/max(1e-5,steep)));
 // Relief too fine for a pixel spreads its highlight instead of sparkling.
 roughnessFactor=mix(roughnessFactor,max(roughnessFactor,.46),smoothstep(.25,1.1,steep));}`)
        .replace("#include <opaque_fragment>", `
 float rim=1.-abs(dot(normal,normalize(vViewPosition)));
 outgoingLight*=mix(.16,1.06,ao);
 ${o.light ?? ""}
 outgoingLight+=diffuseColor.rgb*glow;
 #include <opaque_fragment>`);
  };
  const key = `pet-forms:${o.joints}${o.head}${o.vertexHead}${o.vertex}${o.surface}${o.light}`;
  mat.customProgramCacheKey = () => key;
  return { mat, pose: pose.value };
}

/** One mesh, posed by its material. */
export function body(scene: T.Object3D, geometry: T.BufferGeometry, mat: T.Material) {
  const mesh = new T.Mesh(geometry, mat);
  mesh.frustumCulled = false;
  scene.add(mesh);
  return mesh;
}

/**
 * A soft shadow cast by a limp body, read from the texture that poses it. at is
 * the texel for sample i, holding a centre and a radius in the rig's own space.
 */
export function footing(scene: T.Group, spine: T.Texture, samples: number, at: string, more = "") {
  const mesh = new T.Mesh(
    new T.PlaneGeometry(4.4, 4.4),
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: { spine: { value: spine } },
      vertexShader: `varying vec2 q;void main(){q=vec2(position.x,-position.y);gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `varying vec2 q;uniform sampler2D spine;void main(){
 float open=1.;
 for(int i=0;i<${samples};i++){
  vec4 c=texelFetch(spine,${at},0);
  vec2 d=q-c.xz;float up=max(0.,c.y-c.w);
  float soft=c.w*c.w*2.1+.018+up*up*.3;
  open*=1.-.62*exp(-dot(d,d)/soft)*min(1.,c.w*13.)/(1.+9.*up*up+2.*up);
 }
 ${more}
 gl_FragColor=vec4(.006,.005,.012,.93*(1.-open)*(1.-smoothstep(1.1,2.1,length(q))));}`,
    }),
  );
  mesh.rotation.x = -Math.PI / 2;
  mesh.position.y = 0.003;
  scene.add(mesh);
}
