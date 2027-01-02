import * as T from "three";
import { V, X, Y, rot, shift } from "./companion";
import { forms, hue } from "./pet-forms";
import { blotDrops, blotStrokes, petActions } from "./pet-motion";
const { lit, melt } = petActions.blot.beats;

/** The rune hangs beside him, facing the player. */
const page = shift(-1.0, 1.66, 0.4).multiply(rot(Y, 0.2)).multiply(rot(X, -0.1)).scale(V(0.9, 0.9, 0.9));

/** A moon, a staff through it, a crossbar, and a flourish out of the foot. */
const shapes = [
  [[0.14, 0.4], [-0.1, 0.43], [-0.34, 0.24], [-0.4, -0.02], [-0.3, -0.27], [-0.06, -0.42], [0.2, -0.36]],
  [[0.1, 0.62], [0.08, 0.3], [0.1, -0.1], [0.07, -0.44], [0, -0.66]],
  [[-0.2, 0], [0.06, 0.05], [0.4, 0.02]],
  [[0, -0.64], [0.26, -0.58], [0.44, -0.34], [0.38, -0.12], [0.25, -0.2], [0.32, -0.34], [0.52, -0.32]],
] as const;
/** Nib down, nib up, and the line between. */
export const strokes = shapes.map(
  (points, i) =>
    [
      ...blotStrokes[i]!,
      new T.CatmullRomCurve3(points.map(([x, y]) => V(x, y).applyMatrix4(page)), false, "centripetal"),
    ] as const,
);
/** The pen eases into a stroke and out of it. How far along it is, and when it gets there. */
export const reached = (time: number) => time * time * (3 - 2 * time);
const passes = (i: number, length: number) => {
  const [down, up] = strokes[i]!;
  return down + (up - down) * (0.5 - Math.sin(Math.asin(1 - 2 * length) / 3));
};

/** One tube per stroke. Each vertex knows the second the nib passes it. */
export function blotScript() {
  const f = forms();
  strokes.forEach(([, , curve], i) => {
    // Store each section's radius in the unused roughness slot for the melt.
    const width = (t: number) => 0.002 + 0.036 *
      Math.sin(Math.PI * (0.03 + 0.97 * t)) ** 0.62 * (0.74 + 0.26 * Math.sin(t * 7 + i * 2));
    f.tube(curve.getSpacedPoints(24),
      width,
      (_p, _u, v) => ({ color: hue(0xffffff), rough: width(v), glow: passes(i, v) }), { sides: 10, steps: 72 });
  });
  return f.build([], 0);
}

/** A halo along the strokes, then the drops they melt into. */
export function blotScriptMotes() {
  const from: number[] = [], ends: number[] = [];
  const q = V();
  const add = (kind: number, a: number, b: number, c: number) => {
    from.push(q.x, q.y, q.z);
    ends.push(kind, a, b, c);
  };
  strokes.forEach(([, , curve], i) => {
    for (let k = 0; k < 16; k++) {
      const s = (k + 0.5) / 16;
      curve.getPointAt(s, q);
      add(0, passes(i, s), 0, 0);
    }
  });
  for (let k = 0; k < 15; k++) {
    strokes[k % 4]![2].getPointAt((k * 0.618 + 0.13) % 1, q);
    add(1, 2.76 + 0.44 * ((k * 0.382 + 0.07) % 1), (k * 0.755) % 1, 0.35 + 0.3 * ((k * 0.57) % 1));
  }
  // Three full drops, the ones that are heard.
  blotDrops.forEach((land, k) => {
    const [stroke, along, x] = ([[0, 0.35, 0.35], [1, 0.3, 0.62], [3, 0.45, 0.5]] as const)[k]!;
    strokes[stroke]![2].getPointAt(along, q);
    add(1, land, x, 1);
  });
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.Float32BufferAttribute(from, 3));
  geometry.setAttribute("ends", new T.Float32BufferAttribute(ends, 4));
  geometry.userData.sharedPetBake = true;
  return geometry;
}

const flare = `exp(-pow(abs(age-${(lit + 0.04).toFixed(2)})/.17,2.))`;

export function writing(
  scene: T.Group,
  script: T.BufferGeometry,
  motes: T.BufferGeometry,
  u: Record<"age" | "time" | "pixels", T.IUniform<number>>,
) {
  const words = new T.Group();
  const ink = new T.Mesh(
    script,
    new T.ShaderMaterial({
      uniforms: { age: u.age, time: u.time },
      transparent: true,
      vertexShader: `attribute vec4 baked,props;uniform float age;varying float wet,rim,seen;varying vec3 p;
 void main(){
  p=position;wet=age-baked.w;seen=wet;
  // Once it has been read it softens, thins and runs.
  float run=smoothstep(${(melt - 0.04).toFixed(2)},${(melt + 0.48).toFixed(2)},age-.16*(position.y-1.6)+.07*sin(position.x*31.));
  // Shrink about the stroke centre so fine tips cannot turn inside out.
  vec3 at=position-normal*props.x*run;
  at.y-=run*run*.22+.012*sin(position.x*17.+age*9.)*run;
  at+=normal*(.016*exp(-max(0.,wet)*9.)+.010*${flare});
  if(run>.985)seen=-1.;
  vec3 n=normalize(normalMatrix*normal);vec4 mv=modelViewMatrix*vec4(at,1.);
  rim=1.-abs(dot(n,normalize(mv.xyz)));gl_Position=projectionMatrix*mv;
 }`,
      fragmentShader: `uniform float age,time;varying float wet,rim,seen;varying vec3 p;
 void main(){
  if(age<0.||seen<0.)discard;
  float shimmer=.5+.5*sin(p.x*23.+p.y*17.-time*7.);
  // Light, not paint: written past the tone curve so the rose stays rose.
  vec3 c=mix(vec3(.73,.015,.15),vec3(1.,.46,.55),pow(1.-rim,2.)*(.62+.3*shimmer));
  c+=vec3(.30,.26,.19)*pow(1.-rim,9.);
  c=mix(c,vec3(1.,.80,.76),clamp(.85*exp(-wet*6.)+.75*${flare},0.,1.));
  gl_FragColor=vec4(c,1.);
  #include <colorspace_fragment>
 }`,
    }),
  );
  const drops = new T.Points(
    motes,
    new T.ShaderMaterial({
      uniforms: { age: u.age, pixels: u.pixels },
      transparent: true,
      depthWrite: false,
      vertexShader: `attribute vec4 ends;uniform float age,pixels;varying float power,drop;
 void main(){
  vec3 p=position;float size;drop=ends.x;
  if(drop<.5){
   float wet=age-ends.y;
   power=step(0.,wet)*(.15+.34*exp(-max(0.,wet)*6.)+.55*${flare})*(1.-smoothstep(2.5,2.9,age));
   size=.36+.16*${flare};
  }else{
   // Gathers under the line, lets go, and falls in an arc on to his head.
   float start=ends.y-.34,t=clamp((age-start)/(ends.y-start),0.,1.);
   float hang=smoothstep(start-.2,start,age);
   vec3 crown=vec3(.16*(ends.z-.5),1.69,-.06+.16*(ends.z-.5));
   p=mix(position,crown,t);p.y+=.62*t*(1.-t)-.05*hang*(1.-t);
   power=hang*step(age,ends.y)*step(0.,age);size=.112*ends.w*(.6+.4*hang);
  }
  vec4 mv=modelViewMatrix*vec4(p,1.);gl_Position=projectionMatrix*mv;
  gl_PointSize=size*length(modelMatrix[0].xyz)*pixels*projectionMatrix[1][1]*.5/-mv.z;
  if(power<.002)gl_Position=vec4(2.,2.,2.,1.);
 }`,
      fragmentShader: `varying float power,drop;
 void main(){
  vec2 q=gl_PointCoord*2.-1.;
  if(drop>.5)q.x*=1.22-.38*q.y;
  float d=dot(q,q);
  if(d>1.)discard;
  if(drop<.5)gl_FragColor=vec4(1.,.10,.27,power*.27*pow(1.-d,2.));
  else{
   vec3 n=vec3(q.x,-q.y,sqrt(1.-d));
   float glint=pow(max(0.,dot(n,normalize(vec3(-.4,.7,.6)))),22.);
   gl_FragColor=vec4(mix(vec3(.62,.02,.15),vec3(1.,.34,.44),pow(n.z,3.))+glint,1.-smoothstep(.82,1.,d));
  }
  #include <colorspace_fragment>
 }`,
    }),
  );
  ink.renderOrder = 3;
  drops.renderOrder = 4;
  ink.frustumCulled = drops.frustumCulled = false;
  const viewport = new T.Vector4();
  drops.onBeforeRender = (r) => {
    u.pixels.value = r.getCurrentViewport(viewport).w;
  };
  words.add(ink, drops);
  scene.add(words);
  return words;
}
