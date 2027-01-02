import * as T from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { V, X, Y, Z, rot, shift, pivot, smooth, gate, shadow, companion } from "./companion";
import { body, finish, forms, hue, track, type Skin } from "./pet-forms";
import { arc, bump, petActions, ring, slam, tockTeeth } from "./pet-motion";
const { duration, beats } = petActions.tock;
const TAU = Math.PI * 2;

/** The two sculpts. Each stands on its own origin, in its own units. */
const HEAD_MODEL = "/cosmetics/pets/tock/head.glb?v=d1a10118c7c8";
const TORSO_MODEL = "/cosmetics/pets/tock/torso.glb?v=5842049b91b5";
type Sculpt = T.Mesh<T.BufferGeometry, T.MeshStandardMaterial>;
const seat = (y: number, size: number) => shift(0, y, 0).scale(V(size, size, size));
/** Height of the brass collar. His head turns on it, so its base is level and round. */
const NECK = 1.4;
/** How far the edge of that base is from the axis. */
const BASE = 0.58;
const headSeat = seat(NECK + 0.022, 0.5), torsoSeat = seat(0.22, 0.76);

/** Joint numbers, shared by the model and its pose. */
const BODY = 0, HEAD = 1, LID = 2, WING = 4, HOUR = 6, MINUTE = 7, FEET = 8, JAW = 9, BELL = 10, HAMMER = 11, JOINTS = 12;
const PLAIN = 0, FEATHER = 1, QUILL = 2, BRASS = 3, EYE = 4;
const EYE_YAW = 0.36, EYE_SIZE = 0.137;
const eye = (s: number) => V(0.2155, 0.8815, 0.775).multiply(V(2 * s, 1, 1)).applyMatrix4(headSeat);
const shoulder = (s: number) => V(0.5 * s, 1.3, -0.02);
/** The plate the sculptor left blank for the hands. */
const dial = V(0, 0.934, 0.735).applyMatrix4(torsoSeat);
const CROWN = 2.325;

/** The moving brass, the eyes and the feathers. */
function sculpt() {
  const f = forms();
  const china = (kind: number): Skin => ({ color: hue(0xe9ebee), rough: 0.12, kind });
  const brass: Skin = { color: hue(0xb07f3c), rough: 0.25, metal: 0.94, kind: BRASS };
  const steel: Skin = { color: hue(0x12397c), rough: 0.2, metal: 0.6 };
  /** One feather from root to tip, lying flat against what it covers and curling away at the end. */
  const blade = (root: T.Vector3, tip: T.Vector3, out: T.Vector3, wide: number, thick: number, joint: number, { point = 0.3, curl = 0.03, sides = 12, rings = 12 } = {}) => {
    const along = tip.clone().sub(root), half = along.length() / 2;
    const y = along.normalize(), x = V().crossVectors(y, out).normalize(), z = V().crossVectors(x, y);
    const place = new T.Matrix4().makeBasis(x, y, z).setPosition(root.clone().add(tip).multiplyScalar(0.5));
    f.ball(V(), V(wide, half, thick), china(QUILL), {
      joint, place, sides, rings,
      shape: (p) => {
        p.x *= 1 - point * p.y;
        p.z += (curl / thick) * p.y * Math.abs(p.y);
      },
    });
  };

  // The collar fills the step between his shoulders and the wider base of the head.
  f.lathe([[0.4, NECK - 0.07], [0.47, NECK - 0.06], [0.55, NECK - 0.032], [0.583, NECK - 0.01], [0.586, NECK + 0.01], [0.572, NECK + 0.024], [0.5, NECK + 0.026], [0, NECK + 0.027]],
    brass, { joint: BODY, sides: 72, rings: 24 });
  for (let i = 0; i < 48; i++) {
    const a = (i / 48) * TAU;
    f.ball(V(0.585 * Math.sin(a), NECK, 0.585 * Math.cos(a)), V(0.009, 0.013, 0.009), brass, { joint: BODY, sides: 6, rings: 5 });
  }

  // The arbor inside the head. It shows when he tips his head or pops up with the alarm.
  f.lathe([[0.494, NECK], [0.494, NECK + 0.02], [0.49, NECK + 0.1], [0.486, NECK + 0.18], [0.47, NECK + 0.195], [0, NECK + 0.2]], brass, { joint: BODY, sides: 56, rings: 16 });

  // A turned bezel over the painted one, and its rivets.
  const face = shift(dial.x, dial.y, dial.z);
  const turned = face.clone().multiply(rot(X, Math.PI / 2));
  f.lathe([[0.412, -0.17], [0.416, -0.06], [0.412, 0], [0.4, 0.016], [0.366, 0.022], [0.352, 0.04], [0.33, 0.044], [0.316, 0.03], [0.308, 0.004]],
    brass, { joint: BODY, place: turned, sides: 72, rings: 26 });
  for (let i = 0; i < 12; i++) {
    const a = ((i + 0.5) / 12) * TAU;
    f.ball(V(0.386 * Math.sin(a), 0.386 * Math.cos(a), 0.019), V(0.014, 0.014, 0.011), brass, { joint: BODY, place: face, sides: 10, rings: 6 });
  }
  const hand = (joint: number, reach: number, wide: number, z: number) => {
    f.ball(V(0, reach * 0.42, z), V(wide, reach * 0.58, 0.007), steel, { joint, place: face, sides: 12, shape: (p) => { p.x *= 1 - 0.74 * Math.max(0, p.y); } });
    f.ringOf(wide * 1.55, 0.0085, steel, { joint, place: face.clone().multiply(shift(0, reach * 0.6, z)), sides: 8, steps: 24 });
  };
  hand(HOUR, 0.185, 0.022, 0.02);
  hand(MINUTE, 0.262, 0.016, 0.035);
  f.ball(V(0, 0, 0.041), V(0.028, 0.028, 0.02), brass, { joint: MINUTE, place: face, sides: 16, rings: 8 });

  // Spun bells on splayed posts, a carrying handle over them and the striker between.
  f.tube([V(0, CROWN - 0.03), V(0, CROWN + 0.06), V(0, CROWN + 0.13)], () => 0.011, brass, { joint: HAMMER, steps: 4, sides: 8 });
  f.lathe([[0, -0.064], [0.027, -0.062], [0.031, -0.046], [0.026, -0.02], [0.026, 0.02], [0.031, 0.046], [0.027, 0.062], [0, 0.064]],
    brass, { joint: HAMMER, place: shift(0, CROWN + 0.135, 0).multiply(rot(Z, Math.PI / 2)), sides: 16, rings: 20 });
  const grip = [V(-0.35, CROWN + 0.226), V(-0.27, CROWN + 0.25), V(-0.2, CROWN + 0.335), V(-0.1, CROWN + 0.37)];
  f.tube([...grip, V(0, CROWN + 0.376), ...grip.map((p) => V(-p.x, p.y)).reverse()], () => 0.0155, brass, { joint: BELL, sides: 10, steps: 48 });
  for (const s of [-1, 1]) {
    const bell = shift(0.275 * s, CROWN + 0.035, 0).multiply(rot(Z, -s * 0.24));
    f.tube([V(0, -0.1), V(0, 0), V(0, 0.1)], () => 0.02, brass, { joint: HEAD, place: bell, sides: 10, steps: 4 });
    f.lathe([[0.128, 0.022], [0.15, -0.006], [0.166, -0.008], [0.17, 0.006], [0.163, 0.03], [0.15, 0.078], [0.112, 0.128], [0.058, 0.152], [0.027, 0.156],
      [0.026, 0.17], [0.033, 0.178], [0.022, 0.19], [0.02, 0.2], [0.028, 0.214], [0.02, 0.232], [0, 0.236]],
      { ...brass, rough: 0.2 }, { joint: BELL, place: bell, sides: 40, rings: 44 });

    // Amber under glass in a brass ring, and a lid that hides inside the brow.
    const e = eye(s), i = s > 0 ? 1 : 0;
    const socket = shift(e.x, e.y, e.z).multiply(rot(Y, EYE_YAW * s)).multiply(rot(X, -0.03));
    const rim = socket.clone().multiply(rot(X, Math.PI / 2));
    f.ball(V(), V(EYE_SIZE, EYE_SIZE, EYE_SIZE), { color: hue(0xf29a1c), rough: 0.05, kind: EYE }, { joint: HEAD, place: rim, sides: 32, rings: 28 });
    f.ringOf(0.135, 0.014, brass, { joint: HEAD, place: socket.clone().multiply(shift(0, 0, 0.05)), steps: 48 });
    const shell = EYE_SIZE + 0.006;
    f.sheet((u, v, p) => {
      const a = (v - 0.5) * Math.PI * 0.86, b = u * Math.PI * 0.94;
      p.set(shell * Math.sin(a), shell * Math.cos(a) * Math.sin(b), shell * Math.cos(a) * Math.cos(b));
    }, 20, 24, (_p, u) => (u < 0.05 ? brass : china(PLAIN)), { joint: LID + i, place: socket, flip: true });

    // Ear tufts sweep up and back out of the painted brow.
    const away = V(0.5 * s, 0.2, 0.84);
    blade(V(0.22 * s, 1.99, 0.4), V(0.655 * s, 2.47, 0.02), away, 0.074, 0.034, HEAD, { point: 0.3, curl: -0.045, sides: 16, rings: 22 });
    blade(V(0.32 * s, 1.95, 0.37), V(0.68 * s, 2.29, -0.01), away, 0.064, 0.03, HEAD, { point: 0.3, curl: -0.04, sides: 16, rings: 20 });
    blade(V(0.2 * s, 2.07, 0.37), V(0.49 * s, 2.39, 0.13), away, 0.054, 0.028, HEAD, { point: 0.3, curl: -0.03, sides: 14, rings: 18 });
    blade(V(0.1 * s, 1.935, 0.47), V(0.37 * s, 2.1, 0.41), away, 0.048, 0.03, HEAD, { point: 0.1, curl: -0.03, sides: 14, rings: 16 });

    // A folded wing: rounded coverts over long primaries, all laid on one smooth curve.
    const joint = WING + i;
    const bow = (y: number, z: number) => 0.695 - 0.24 * ((y - 0.9) / 0.5) ** 2 - 0.2 * ((z + 0.05) / 0.4) ** 2;
    const lie = (y: number, z: number, lift = 0) => {
      const e = 0.01;
      const out = V(1, (bow(y - e, z) - bow(y + e, z)) / (2 * e), (bow(y, z - e) - bow(y, z + e)) / (2 * e)).normalize();
      return { at: V(bow(y, z), y, z).addScaledVector(out, lift).multiply(V(s, 1, 1)), out: out.multiply(V(s, 1, 1)) };
    };
    const lay = (y0: number, z0: number, y1: number, z1: number, rise: number, wide: number, point: number) => {
      const root = lie(y0, z0), tip = lie(y1, z1, rise);
      blade(root.at, tip.at, root.out.add(tip.out), wide, 0.016, joint, { point, curl: -0.016 });
    };
    // The plate they grow from. Its smooth front edge shows, and its back when the wing is up.
    f.ball(V(), V(1, 1, 1), china(FEATHER), {
      joint, sides: 32, rings: 28,
      shape: (p) => {
        const y = 0.915 + 0.45 * p.y, z = -0.045 + 0.06 * p.y + 0.325 * p.z * (1 + 0.16 * p.y);
        p.set(s * bow(y, z) + 0.034 * p.x, y, z);
      },
    });
    for (let k = 0; k < 6; k++) {
      const u = k / 5;
      lay(0.94, 0.2 - 0.42 * u, 0.475 - 0.085 * Math.sin(0.4 + u * 2), 0.115 - 0.42 * u, 0.044 - 0.003 * k, 0.066, 0.02);
    }
    for (let row = 0; row < 4; row++) {
      const many = 5 - (row % 2), y = 0.92 + 0.098 * row, span = [0.275, 0.28, 0.265, 0.2][row]!;
      for (let k = 0; k < many; k++) {
        const z = -0.03 + 0.012 * row + span * (1 - (2 * k) / (many - 1)) * (row % 2 ? 0.8 : 1);
        lay(y + 0.1, z * 0.95, y - 0.105, z, 0.05, 0.08 - 0.004 * row, -0.14);
      }
    }

    // Brass shanks and talons planted on the mat, with a tuft of down at the thigh.
    f.ball(V(0.215 * s, 0.285, 0.06), V(0.125, 0.085, 0.12), china(PLAIN), { joint: BODY, sides: 18, rings: 12 });
    f.lathe([[0.05, 0.06], [0.064, 0.085], [0.052, 0.115], [0.05, 0.16], [0.066, 0.178], [0.068, 0.2], [0.054, 0.22], [0.054, 0.26]], brass,
      { joint: FEET, place: shift(0.215 * s, 0, 0.07), sides: 20, rings: 24 });
    for (const [a, len] of [[-0.52, 0.25], [0, 0.29], [0.52, 0.25], [Math.PI, 0.19]] as const) {
      const dx = Math.sin(a + 0.16 * s), dz = Math.cos(a + 0.16 * s), o = V(0.215 * s, 0, 0.09);
      const at = (k: number, y: number) => V(o.x + dx * len * k, y, o.z + dz * len * k);
      // Knuckles swell between the joints, and the claw hooks down onto the mat.
      const knuckle = track([0, 0.052], [0.16, 0.046], [0.27, 0.053], [0.4, 0.039], [0.5, 0.047], [0.64, 0.035], [0.7, 0.04], [0.78, 0.029], [1, 0.003]);
      f.tube([at(0, 0.085), at(0.44, 0.08), at(0.85, 0.07), at(1.06, 0.045), at(1.14, 0.006)], knuckle, brass, { joint: FEET, sides: 10, steps: 30 });
    }
  }
  // A hooked beak over the painted one, and the lower half that lets the alarm out.
  const beak = track([0, 0.05], [0.25, 0.066], [0.55, 0.056], [1, 0.003]);
  f.tube([V(0, 1.81, 0.5), V(0, 1.745, 0.585), V(0, 1.65, 0.65), V(0, 1.55, 0.652), V(0, 1.475, 0.61)], beak, brass, { joint: HEAD, sides: 18, steps: 28, flat: 0.86 });
  f.tube([V(0, 1.625, 0.5), V(0, 1.58, 0.58), V(0, 1.545, 0.615)], (t) => 0.05 * (1 - t) + 0.006, brass, { joint: JAW, sides: 12, steps: 10 });
  return f.build([[0, 1.85, 0, 0.42], [0, 0.85, 0, 0.46], [0.6, 0.9, -0.04, 0.16], [-0.6, 0.9, -0.04, 0.16], [0, 0.1, 0.05, 0.16]]);
}

/** The sculpts' own paint under a wet glaze, with the mended seams turned back into gold. */
function glaze(source: T.MeshStandardMaterial, part: "head" | "torso", struck: T.IUniform) {
  const mat = source.clone();
  mat.envMapIntensity = 1.15;
  mat.normalScale.setScalar(0.7);
  mat.onBeforeCompile = (s) => {
    s.uniforms.struck = struck;
    s.vertexShader = "varying float vShade;varying vec3 vP;\n" + s.vertexShader.replace("#include <begin_vertex>", `#include <begin_vertex>
 vP=position;
 {float down=.5-.5*normal.y;
 // What the mat, the collar and the folded wings keep from the light.
 vShade=${part === "torso"
   ? "(1.-.62*down*exp(-position.y*1.9))*mix(.42,1.,smoothstep(.02,.34,1.62-position.y))*(1.-.4*smoothstep(.52,.76,abs(position.x))*smoothstep(1.5,1.2,position.y))"
   : "(1.-.35*down)*mix(.55,1.,smoothstep(0.,.3,position.y))"};}`);
    s.fragmentShader = "varying float vShade;varying vec3 vP;uniform float struck;float gold,ink;\n" + s.fragmentShader
      .replace("#include <metalnessmap_fragment>", `#include <metalnessmap_fragment>
 {vec3 c=diffuseColor.rgb;float lum=dot(c,vec3(.3,.59,.11));
 gold=smoothstep(.30,.58,(c.r-c.b)/(c.r+.01))*smoothstep(.03,.09,c.r);
 ${part === "torso" ? "// The paper of the dial is only warm, and its figures are not gold.\n gold*=smoothstep(.41,.43,length(vP.xy-vec2(0.,.934))+step(vP.z,0.));" : ""}
 ink=smoothstep(.06,.40,(c.b-c.r)/(c.b+.01));
 // Fired cobalt is deeper than the drawing of it.
 c=mix(c,pow(c,vec3(1.22,1.2,1.05))*vec3(.62,.76,1.12),ink);
 diffuseColor.rgb=mix(c,vec3(.92,.56,.17)*(.45+1.3*lum),gold);
 metalnessFactor=.92*gold;
 roughnessFactor=mix(.10+.04*ink,.25,gold);}`)
      .replace("#include <opaque_fragment>", `
 {float rim=1.-abs(dot(normal,normalize(vViewPosition)));
 outgoingLight*=mix(.16,1.06,vShade);
 // Light travels a little way into china before it comes back.
 outgoingLight+=(1.-gold)*(diffuseColor.rgb*vec3(.10,.09,.095)*(.35+.65*vShade)+vec3(.05,.075,.13)*pow(rim,3.)*vShade);
 outgoingLight+=gold*diffuseColor.rgb*(.22+.5*struck)*vShade;}
 #include <opaque_fragment>`);
  };
  mat.customProgramCacheKey = () => `tock-glaze:${part}`;
  return mat;
}

const paint = `
 /** Distance from the edge of a rounded feather that points down, negative inside it. */
 float plume(vec2 q){
  float row=floor(q.y);vec2 c=vec2(fract(q.x+.5*mod(row,2.))-.5,fract(q.y));
  float d=length(vec2(c.x,1.-c.y))-.72;
  // Past the edge the feather beneath shows, so rows join without a seam.
  return d<0.?d:length(vec2(abs(c.x)-.5,c.y))-.72;
 }
 /** An edge of that feather. The width comes from the smooth coordinates, so row seams never show. */
 float hem(float d,vec2 q,float w){vec2 g=fwidth(q);float a=min(.3,max(w,.7*max(g.x,g.y)));return smoothstep(-a*2.,-a*1.,d)*(1.-smoothstep(-a*.7,0.,d)*.8)*min(1.,w/a+.2);}
 float fill(float d){return smoothstep(-.6,-.1,d);}
 float lift(float d){return smoothstep(-.6,-.12,d)*(1.-smoothstep(-.12,0.,d));}
 uniform float open,struck;
`;
const surface = `
 vec3 cobalt=vec3(.008,.026,.20);
 float speck=noise3(P*41.),cloud=noise3(P*6.3);
 if(kind==${PLAIN}||kind==${FEATHER}||kind==${QUILL}){
  float ink=0.;
  diffuseColor.rgb*=.96+.05*cloud;
  if(kind==${FEATHER}){
   vec2 q=vec2(S.x*15.,S.y*8.);float d=plume(q);
   ink=hem(d,q,.065)*.9+.5*fill(d)*(.35+.9*cloud);
   h=.004*lift(d);
  }
  if(kind==${QUILL}){
   // Brushed from the shaft outward, leaving a white edge.
   float side=abs(sin(S.x*6.2832)),barb=.5+.5*sin(S.y*74.-side*13.);
   float wet=smoothstep(.05,.60,S.y);
   ink=(1.-smoothstep(.58,.90,side+.14*barb))*mix(.45,1.,wet)*(.80+.20*barb);
   ink=mix(ink,.30,(1.-smoothstep(.02,.07,side))*.7);
   ink*=1.-smoothstep(.95,.995,S.y);
   h=.0006*barb*ink;
  }
  diffuseColor.rgb=mix(diffuseColor.rgb,cobalt*(.8+.9*speck),clamp(ink,0.,.96));
  roughnessFactor+=.04*cloud;
 }
 if(kind==${BRASS}){
  float wear=noise3(P*17.)*.6+noise3(P*61.)*.4;
  diffuseColor.rgb*=.72+.5*wear;
  diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.10,.045,.016),.6*smoothstep(.75,.3,ao));
  roughnessFactor+=.2*(wear-.45);
 }
 if(kind==${EYE}){
  // Measured from the centre of the gaze.
  float r=(1.-S.y)*3.18,a=S.x*6.2832;
  float pupil=mix(.50,.68,open);
  float iris=1.-smoothstep(.86,.93,r);
  float ray=noise3(vec3(cos(a)*7.,sin(a)*7.,r*1.7))*.6+.4*noise3(vec3(cos(a)*19.,sin(a)*19.,r*3.));
  vec3 amber=mix(vec3(1.,.44,.028),vec3(.34,.052,.003),smoothstep(.35,.92,r))*(.5+.95*ray);
  amber*=1.-.75*inkline(r-.68,.03);
  diffuseColor.rgb=mix(vec3(.004,.006,.014),amber,iris*smoothstep(pupil-.03,pupil+.03,r));
  glow=(.55+1.1*struck)*iris*smoothstep(pupil,pupil+.1,r);
  ao=mix(ao,1.,.7);
  vec2 gaze=r*vec2(sin(a),-cos(a));
  float glint=1.-smoothstep(.068,.105,length(gaze-vec2(-.16,.24)));
  diffuseColor.rgb+=vec3(1.,.95,.8)*glint;glow+=glint;
 }
`;
const light = `
 if(kind==${PLAIN}||kind==${FEATHER}||kind==${QUILL})
  // Light travels a little way into china before it comes back.
  outgoingLight+=diffuseColor.rgb*vec3(.10,.09,.095)*(.35+.65*ao)+vec3(.05,.075,.13)*pow(rim,3.)*ao;
 if(kind==${BRASS})outgoingLight+=vec3(.20,.11,.035)*(.28+pow(rim,2.))*ao*(1.+struck);
`;

/** The one mesh each sculpt ships, with its geometry marked as shared between seats. */
async function carving(url: string) {
  const { scene } = await new GLTFLoader().loadAsync(url);
  let found: Sculpt | undefined;
  scene.traverse((part) => {
    if (part instanceof T.Mesh) found ??= part as Sculpt;
  });
  if (!found) throw new Error("Tock is missing a sculpt");
  const { geometry, material } = found;
  geometry.userData.sharedPetBake = true;
  const maps = [material.map, material.normalMap].filter((map) => map !== null);
  for (const map of maps) map.anisotropy = 8;
  return {
    geometry,
    material,
    dispose() {
      geometry.dispose();
      material.dispose();
      for (const map of maps) {
        map.dispose();
        // The loader decodes into bitmaps, which hold their memory until closed.
        if (typeof ImageBitmap !== "undefined" && map.image instanceof ImageBitmap) map.image.close();
      }
    },
  };
}

export const tock = companion({
  name: "Tock",
  azimuth: 0.36,
  elevation: 0.2,
  scale: 0.84,
  pick: [1.1, 0.78, 1.25, 0.72],
  async load(base) {
    const root = base.replace(/\/$/, "");
    const [skull, trunk] = await Promise.all([carving(root + HEAD_MODEL), carving(root + TORSO_MODEL)]);
    const geometry = sculpt();
    return {
      dispose() {
        skull.dispose();
        trunk.dispose();
        geometry.dispose();
      },
      create() {
        const scene = new T.Group();
        const open = { value: 0 }, struck = { value: 0 };
        const { mat, pose } = finish({ joints: JOINTS, uniforms: { open, struck }, head: paint, surface, light, settings: { envMapIntensity: 1.1 } });
        body(scene, geometry, mat);
        // This seat's own head and torso: its own materials over the shared sculpts.
        const wear = (from: typeof skull, part: "head" | "torso") => {
          const mesh = body(scene, from.geometry, glaze(from.material, part, struck));
          mesh.name = `tock-${part}`;
          mesh.matrixAutoUpdate = false;
          return mesh;
        };
        const headMesh = wear(skull, "head"), torsoMesh = wear(trunk, "torso");
        const ground = shadow(scene, 0x0a0b12);
        const onDial = (a: number) => {
          const at = shift(dial.x, dial.y, dial.z);
          return at.clone().multiply(rot(Z, -a)).multiply(at.invert());
        };
        return {
          scene,
          duration,
          framing: (age) => {
            const up = gate(age, 1.3, 1.5, 2, 2.6);
            return [3.55 + 0.35 * up, 1.33 + 0.08 * up];
          },
          draw(time, age) {
            const calm = 1 - gate(age, 0, 0.12, 2.85, duration);
            // Idle: small owlish glances, each one quick and then held.
            const beat = time % 9.4;
            const glance = (gate(beat, 1.55, 1.86, 3.05, 3.38) * 0.5 - gate(beat, 3.05, 3.38, 4.65, 4.98) * 0.44) * calm;
            const cock = (gate(beat, 5.85, 6.18, 7.45, 7.8) * 0.1) * calm;
            const nod = Math.max(0, Math.sin(time * TAU)) ** 6 * 0.014 * calm;
            const breath = Math.sin(time * 1.9);

            // Each tooth snaps over and stops dead on its click.
            let turned = 0, tick = 0;
            for (const at of tockTeeth) {
              turned += slam(age, at - 0.05, at) / tockTeeth.length;
              tick += ring(age, at, 88, 34);
            }
            const coil = smooth(0.3, beats.coiled, age) - slam(age, beats.coiled + 0.06, beats.ring);
            const shake = Math.sin(age * 71) * 0.5 * gate(age, 1.16, 1.3, 1.37, beats.ring);
            // Damp the remaining vibration to exactly zero as idle takes over.
            const damping = 1 - smooth(3.06, duration, age);
            const first = damping * ring(age, beats.ring, 52, 5.2);
            const second = damping * ring(age, beats.ringAgain, 52, 5.2);
            const hop = 0.2 * arc(age, beats.ring, beats.ringAgain) + 0.11 * arc(age, beats.ringAgain, beats.land);
            const squash =
              -0.045 * bump(age, 0, beats.blink, 0.18) - 0.085 * coil +
              0.06 * bump(age, beats.ring - 0.02, 1.53, 1.7) -
              0.06 * bump(age, 1.7, 1.78, 1.88) - 0.07 * bump(age, 1.94, 2.03, 2.24) +
              0.007 * breath * calm;
            const flap =
              1.05 * (smooth(beats.ring - 0.05, 1.53, age) - 0.45 * bump(age, 1.58, 1.72, 1.84) - slam(age, 2.16, beats.fold)) +
              0.07 * damping * Math.abs(ring(age, beats.fold, 30, 11)) + 0.03 * Math.max(0, Math.sin(time * 1.9 + 0.6)) * calm;

            const sway = -0.1 * Math.sin(Math.min(1, turned) * Math.PI) + 0.006 * tick;
            const torso = shift(0, hop, 0)
              .multiply(rot(Y, sway))
              .multiply(rot(Z, 0.014 * shake))
              .multiply(pivot(V(0, 0.17, 0), new T.Matrix4().makeScale(1 - squash * 0.5, 1 + squash, 1 - squash * 0.5)));
            const neck = V(0, NECK, 0);
            // The base of his head is flat, so tipping it lifts it. The low edge stays on the collar.
            const lean = cock + 0.03 * shake + 0.05 * first - 0.05 * second;
            const bow = nod + 0.012 * breath * calm + 0.05 * coil - 0.06 * bump(age, beats.ring, 1.52, 1.9);
            const head = torso.clone().multiply(
              pivot(neck,
                shift(0, BASE * Math.hypot(lean, bow) + 0.04 * bump(age, beats.ring, 1.5, 1.72) + 0.004 * Math.abs(tick), 0)
                  .multiply(rot(Z, lean))
                  .multiply(rot(X, bow))
                  .multiply(rot(Y, glance + TAU * turned))),
            );
            pose[BODY]!.copy(torso);
            pose[FEET]!.copy(shift(0, hop, 0));
            pose[HEAD]!.copy(head);
            pose[JAW]!.copy(head).multiply(pivot(V(0, 1.62, 0.5), rot(X, 0.42 * (bump(age, beats.ring - 0.02, 1.5, 1.7) + 0.7 * bump(age, 1.72, 1.79, 1.95)))));
            pose[HAMMER]!.copy(head).multiply(pivot(V(0, CROWN, 0),
              rot(Z, 0.32 * (bump(age, 1.36, beats.ring, 1.55) - bump(age, 1.63, beats.ringAgain, 1.86)) + 0.1 * (first - second))));
            pose[BELL]!.copy(head)
              .multiply(shift(0, 0.03 * Math.abs(first) + 0.022 * Math.abs(second) - 0.012 * bump(age, 0, 0.03, 0.1), 0))
              .multiply(pivot(V(0, CROWN, 0), rot(Z, 0.15 * first - 0.12 * second)));

            // He blinks slowly, and winks once the hands have locked.
            const idleBlink = bump(beat, 2.5, 2.58, 2.72) + bump(beat, 5.6, 5.68, 5.8) + bump(beat, 8.6, 8.72, 8.95);
            const squint = 0.34 * gate(age, 0.14, 0.3, 1.02, 1.14) + 0.62 * gate(age, 1.16, 1.3, beats.ring - 0.03, beats.ring + 0.02);
            const wide = gate(age, beats.ring, 1.5, 2.1, 2.5);
            for (const s of [-1, 1]) {
              const shut = Math.min(1, idleBlink * calm + bump(age, 0, beats.blink, 0.18) + squint + 0.36 * (1 - wide) + (s > 0 ? bump(age, 2.84, 2.95, 3.16) : 0));
              const e = eye(s), i = s > 0 ? 1 : 0;
              const axis = V(Math.cos(EYE_YAW * s), 0, -Math.sin(EYE_YAW * s));
              pose[LID + i]!.copy(head).multiply(pivot(e, rot(axis, -1.52 + 1.5 * shut)));
              pose[WING + i]!.copy(torso).multiply(
                pivot(shoulder(s), rot(Z, s * flap).multiply(rot(Y, -0.3 * s * flap)).multiply(rot(X, -0.1 * flap))));
            }
            // Winding drags the hands on. The bell lets them fly, and they lock back at ten past ten.
            const spun = TAU * 5 * (1 - (1 - Math.min(1, Math.max(0, (age - beats.ring) / (beats.lock - beats.ring)))) ** 2.4);
            const wound = -0.9 * turned * (1 - smooth(beats.ring, 1.7, age));
            const settle = 0.07 * damping * ring(age, beats.lock, 46, 13);
            const ticking = 0.028 * bump(time % 1, 0, 0.12, 0.34) * calm;
            pose[MINUTE]!.copy(torso).multiply(onDial(1.05 + spun + wound * 3 + settle + ticking));
            pose[HOUR]!.copy(torso).multiply(onDial(-1.05 + (spun / 5) + wound + 0.4 * settle));
            headMesh.matrix.multiplyMatrices(head, headSeat);
            torsoMesh.matrix.multiplyMatrices(torso, torsoSeat);
            headMesh.matrixWorldNeedsUpdate = torsoMesh.matrixWorldNeedsUpdate = true;
            open.value = 0.16 + 0.1 * Math.sin(time * 0.7) * calm + 0.9 * wide - 0.16 * gate(age, 0.14, 0.3, 1.3, 1.4);
            struck.value = bump(age, beats.ring - 0.02, 1.47, 1.72) + 0.8 * bump(age, beats.ringAgain - 0.02, 1.77, 2.3);
            ground(0, 0.04, 1.06 - 0.5 * hop, 1 - 0.5 * hop, 0.92 - 1.7 * hop);
          },
        };
      },
    };
  },
});
