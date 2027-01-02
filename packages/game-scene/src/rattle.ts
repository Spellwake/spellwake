import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import { contactTexture, petGeometry, readPetPart } from "./pet-bakes";
import { arc, bump, petActions } from "./pet-motion";
const { duration, beats } = petActions.rattle;
const V = (x = 0, y = 0, z = 0) => new T.Vector3(x, y, z),
  M = () => new T.Matrix4();
const clamp = (f: number, a = 0, b = 1) => Math.min(b, Math.max(a, f));
const smooth = (a: number, b: number, x: number) =>
  T.MathUtils.smoothstep(x, a, b);
const pivot = (p: T.Vector3, m: T.Matrix4) =>
  M()
    .makeTranslation(p.x, p.y, p.z)
    .multiply(m)
    .multiply(M().makeTranslation(-p.x, -p.y, -p.z));
const rot = (axis: T.Vector3, r: number) => M().makeRotationAxis(axis, r);
const noise = `
float hash3(vec3 p){p=fract(p*vec3(.1031,.103,.0973));p+=dot(p,p.yzx+33.33);return fract((p.x+p.y)*p.z);}
float noise3(vec3 p){
vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
return mix(mix(mix(hash3(i),hash3(i+vec3(1,0,0)),f.x),mix(hash3(i+vec3(0,1,0)),hash3(i+vec3(1,1,0)),f.x),f.y),
mix(mix(hash3(i+vec3(0,0,1)),hash3(i+vec3(1,0,1)),f.x),mix(hash3(i+vec3(0,1,1)),hash3(i+1.),f.x),f.y),f.z);}`;

/** The baked rig IDs let all 22 pieces share one mesh and one draw call. */
async function resources(base: string) {
  const [model, ground] = await Promise.all([
    readPetPart(base, "rattle", "model", 6628280),
    readPetPart(base, "rattle", "shadow", 512 * 512),
  ]);
  const geometry = petGeometry(model, 79872, 152996);
  const position = geometry.getAttribute("position"),
    props = geometry.getAttribute("props");
  const pieces = Array.from({ length: 23 }, () => ({
    samples: [] as number[],
    box: new T.Box3(),
    center: V(),
    size: V(),
  }));
  const point = V();
  for (let i = 0; i < position.count; i++) {
    const part = pieces[props.getZ(i)];
    if (!part) throw new Error("Invalid Rattle rig");
    part.samples.push(i);
    part.box.expandByPoint(point.fromBufferAttribute(position, i));
  }
  for (const part of pieces) {
    part.box.getCenter(part.center);
    part.box.getSize(part.size);
  }
  const contact = contactTexture(ground, 512);
  return {
    geometry,
    position,
    pieces,
    contact,
    dispose() {
      geometry.dispose();
      contact.dispose();
    },
  };
}

function rig(shared: Awaited<ReturnType<typeof resources>>, tabletop: boolean) {
  const scene = new T.Group(),
    pose = { value: Array.from({ length: 23 }, M) };
  const { contact, position } = shared;
  const light = new T.PointLight(0x23fadc, 0.18, 1.35);
  if (!tabletop) scene.add(light);
  const eyeFire = { value: 1 },
    flameTime = { value: 0 },
    aether = { value: 1 },
    fall = { value: 0 },
    shadowCenter = { value: new T.Vector3() };
  const mat = new T.MeshStandardMaterial({
    metalness: 0.03,
    roughness: 0.59,
    vertexColors: true,
    envMapIntensity: 0.148,
    side: T.DoubleSide,
  });
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, { aether, fall, flameTime, eyeFire, pose });
    shader.vertexShader =
      "uniform mat4 pose[23];uniform float flameTime,eyeFire;attribute vec3 baked,props; varying vec3 p,B,F;\n" +
      shader.vertexShader
        .replace(
          "#include <beginnormal_vertex>",
          `#include <beginnormal_vertex>
 mat4 joint=pose[int(props.z+.1)];
 objectNormal=transpose(inverse(mat3(joint)))*objectNormal;`,
        )
        .replace(
          "#include <begin_vertex>",
          `#include <begin_vertex>
 p=position; B=baked; F=props;
 if(props.x>1.){
   float q=smoothstep(1.915,2.057,position.y);
   float seed=flameTime*7.+5.*position.x;
   transformed.x+=q*q*(.019*sin(seed-3.2*q)+.013*cos(seed*.56));
   transformed.y+=q*(.013*sin(seed*1.38)-.006);
   // Both flame pieces collapse toward the same ember low in each socket.
   vec3 wick=vec3(sign(position.x)*.248,1.918,.411);
   float width=sqrt(min(1.,eyeFire));
   transformed=wick+(transformed-wick)*vec3(width,eyeFire,width);
 }
 transformed=(joint*vec4(transformed,1.)).xyz;`,
        );
    shader.fragmentShader =
      "varying vec3 p,B,F;uniform float aether,fall,eyeFire;\n" +
      noise +
      "\n" +
      shader.fragmentShader
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
 float gold=1.-smoothstep(.30,.425,F.y);
 float cloth=smoothstep(.76,.86,F.y);
 float grain=noise3(p*142.);
 float fleck=noise3(p*29.);
 float age=.58+.35*noise3(8.*p)+.28*fleck+.14*grain;
 float line=sin(254.*p.y+4.*sin(13.*p.x+2.*sin(10.*p.z)));
 float weave=.17*line+.16*sin(316.*p.x+12.*p.z+7.*p.y);
 diffuseColor.rgb*=age*(1.-.34*smoothstep(.65,.87,grain))*(1.+cloth*weave);
 roughnessFactor=clamp(F.y+.24*(grain-.5),.2,.94);`,
        )
        .replace(
          "#include <metalnessmap_fragment>",
          `#include <metalnessmap_fragment>
 metalnessFactor+=.68*gold;`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
 float h=.00042*grain+.00086*fleck+.00084*weave*cloth+.00032*noise3(p*251.);
 vec3 d1=dFdx(vViewPosition),d2=dFdy(vViewPosition);
 vec3 u=cross(d2,normal),v=cross(normal,d1);
 float det=dot(d1,u);
 normal=normalize(normal+sign(det)*(dFdx(h)*u+dFdy(h)*v)/max(1e-7,abs(det)));`,
        )
        .replace(
          "#include <opaque_fragment>",
          `
 outgoingLight*=mix(.105+.41*fall*step(2.5,F.z),1.,smoothstep(.10,1.,B.x))*(.77+.37*B.z+.04*fleck);
 // The brooch and earring have their own glow. Only the eyes cast light in the sockets.
 float socket=1.-smoothstep(.13,.29,length(vec3(abs(p.x)-.248,p.y-1.959,p.z-.411)));
 float spill=mix(1.,eyeFire,socket);
 if(F.x>1.)outgoingLight*=eyeFire;
 outgoingLight+=vec3(.025,.945,.795)*(F.x*(1.21+aether)*(F.x>1.?eyeFire:1.)+B.y*.9*aether*spill);
 #include <opaque_fragment>`,
        );
  };

  const skeleton = new T.Mesh(shared.geometry, mat);
  skeleton.frustumCulled = false;
  scene.add(skeleton);
  const plane = new T.Mesh(
    new T.PlaneGeometry(5, 5),
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: { contact: { value: contact }, fall, shadowCenter },
      vertexShader: `varying vec2 p;void main(){p=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `uniform sampler2D contact;uniform float fall;uniform vec3 shadowCenter;varying vec2 p;void main(){
    float r=length(p-vec2(0.,.28));
    float density=texture2D(contact,p/5.+.5).r*(1.-.72*fall);
    float e=length(p-shadowCenter.xz*vec2(1.,-1.));
    density+=.91*exp(-e*e*5.)*fall+.42*fall*exp(-r*r*.84);
    gl_FragColor=vec4(.01,.013,.019,clamp(1.45*density,0.,.88)*(1.-smoothstep(2.1,2.49,r)));
    #include <colorspace_fragment>
   }`,
    }),
  );
  plane.rotation.x = -Math.PI / 2;
  scene.add(plane);
  const height = { value: 220 },
    viewport = new T.Vector2(),
    scale = V();
  const moteGeo = new T.BufferGeometry(),
    motes = new T.BufferAttribute(new Float32Array(114 * 3), 3);
  moteGeo.setAttribute("position", motes);
  const alpha = new T.BufferAttribute(new Float32Array(114), 1);
  moteGeo.setAttribute("intensity", alpha);
  const dust = new T.Points(
    moteGeo,
    new T.ShaderMaterial({
      uniforms: { height: height },
      premultipliedAlpha: true,
      transparent: true,
      blending: T.AdditiveBlending,
      depthWrite: false,
      vertexShader: `attribute float intensity;varying float glow;uniform float height;void main(){
 vec4 p=modelViewMatrix*vec4(position,1.);gl_Position=projectionMatrix*p;
 gl_PointSize=height*.042*projectionMatrix[1][1]/-p.z;glow=intensity;}`,
      fragmentShader: `varying float glow;void main(){float r=length(gl_PointCoord-.5);float alpha=(exp(-r*r*180.)+.15*exp(-r*r*13.))*glow;gl_FragColor=vec4(vec3(.28,1.,.87)*alpha,alpha);}`,
    }),
  );
  dust.frustumCulled = false;
  scene.add(dust);
  const head = V(0, 1.917, 0.077),
    neck = V(0, 1.585, 0),
    up = V(0, 1, 0),
    X = V(1, 0, 0),
    Z = V(0, 0, 1);
  const bell = (t: number, c: number, w: number) =>
      Math.exp(-((t - c) ** 2) / (w * w)),
    rng = (i: number) => (((Math.sin(i * 347.21) * 4129.7) % 1) + 1) % 1;
  const shift = (q: T.Vector3) => M().makeTranslation(...q.toArray());
  function lowest(m: T.Matrix4, samples: number[], stride = 1) {
    const e = m.elements;
    let low = Infinity;
    for (let i = 0; i < samples.length; i += stride) {
      const j = samples[i]!;
      low = Math.min(
        low,
        position.getX(j) * e[1]! +
          position.getY(j) * e[5]! +
          position.getZ(j) * e[9]! +
          e[13]!,
      );
    }
    return low;
  }

  dust.onBeforeRender = (renderer) => {
    height.value =
      renderer.getDrawingBufferSize(viewport).y * scene.getWorldScale(scale).x;
  };
  function draw(time: number, t: number) {
    // Pinch out on the first drop. Catch twice as the skull returns, then flare and settle.
    const fading = 1 - smooth(0.16, 0.39, t) + 0.14 * bell(t, 0.292, 0.029);
    const spark = 0.23 * (smooth(2.22, 2.3, t) - smooth(2.3, 2.39, t));
    const reignite =
      smooth(2.345, 2.655, t) +
      0.25 * bell(t, 2.661, 0.083) -
      0.075 * bell(t, 2.814, 0.065);
    eyeFire.value =
      t >= 0.39 && t <= 2.22 ? 0 : Math.max(0, fading + spark + reignite);
    flameTime.value = time;
    const phase = time % 8.8;
    const glance = smooth(1.1, 1.63, phase) - smooth(2.55, 3.12, phase);
    const high = smooth(4.38, 4.94, phase) - smooth(6.08, 6.48, phase);
    const tilt =
      0.13 + 0.052 * Math.sin(2.84 * time) - 0.264 * glance + 0.217 * high;
    const nod =
      0.042 +
      0.054 * Math.sin(2.47 * time) -
      0.16 * high +
      0.094 * bell(phase, 2.3, 0.16) +
      0.24 * bump(t, 0, beats.wince, 0.26);
    const laugh =
      bell(phase, 5.06, 0.12) * 0.24 +
      bell(phase, 5.33, 0.105) * 0.144 +
      bell(phase, 5.59, 0.105) * 0.083;
    const lift =
      // Breathe upward from rest so the cloak never sinks into the mat.
      0.013 * (1 + Math.sin(2.64 * time)) +
      0.1 * bump(t, 0.13, beats.letGo, 0.42) -
      0.06 * bump(t, 0, beats.wince, 0.23) -
      0.055 * bump(t, 2.8, 2.92, 3.16);
    const hunched = shift(V(0.016 * Math.sin(time * 2), lift, 0));
    const look = pivot(
      neck,
      rot(Z, tilt)
        .multiply(
          rot(
            up,
            0.127 + 0.44 * glance - 0.52 * high + 0.056 * Math.sin(1.2 * time),
          ),
        )
        .multiply(rot(X, nod)),
    );
    const down = smooth(0.27, 0.92, t) - smooth(2.13, 2.68, t);
    const burst = bell(t, 0.85, 0.274) + bell(t, 2.44, 0.26);
    aether.value = 1 + 0.24 * Math.sin(time * 4.88) + burst * 2.2;

    const ramp = smooth(0.2, 1.6, t) - smooth(1.95, 2.79, t);
    const turn =
      -1.83 * ramp +
      0.118 * bell(t, 1.067, 0.124) -
      0.23 * bell(t, 1.84, 0.144) +
      0.172 * bell(t, 2.91, 0.081) -
      0.057 * bell(t, 3.046, 0.071);
    const G = head.clone().addScaledVector(up, 0.115);
    const free = clamp((t - beats.letGo) / (beats.skullDrop - beats.letGo));
    const drift = 1 - (1 - clamp((t - 0.21) / 1.338)) ** 1.64;
    const back = smooth(2.09, 2.54, t);
    let x = 1.287 * drift * (1 - back) + 0.031 * bell(t, 1.92, 0.091);
    const land = Math.max(0, 1.512 * (1 - free * free));
    const midY =
      0.583 +
      land +
      0.065 * bell(t, 0.288, 0.104) +
      0.235 * arc(t, beats.skullDrop, beats.skullHop) +
      0.07 * arc(t, beats.skullHop, beats.skullRest);
    const pos = V(
      x,
      midY + (2.032 - midY) * back + 0.261 * bell(t, 2.695, 0.113),
      0.077 + 0.593 * drift * (1 - back),
    );
    const loose = shift(pos)
      .multiply(rot(Z, turn))
      .multiply(
        rot(
          up,
          -0.23 * down + 0.08 * Math.sin(28 * time) * bell(t, 1.93, 0.18),
        ),
      )
      .multiply(shift(G.clone().negate()));
    const held = hunched.clone().multiply(look);
    const blend = smooth(0.23, 0.565, t) - smooth(2.5, 2.966, t);
    const q = new T.Quaternion()
      .setFromRotationMatrix(held)
      .slerp(new T.Quaternion().setFromRotationMatrix(loose), blend);
    const center = G.clone().applyMatrix4(held).lerp(pos, blend);
    const skull = shift(center)
      .multiply(M().makeRotationFromQuaternion(q))
      .multiply(shift(G.clone().negate()));
    fall.value = down;
    light.position
      .copy(head)
      .add(V(0, 0, 0.537))
      .applyMatrix4(skull);
    light.intensity = 0.092 * aether.value * eyeFire.value;
    const jaw = skull
      .clone()
      .multiply(
        pivot(
          head.clone().add(V(0, -0.201, 0.14)),
          rot(
            X,
            0.058 +
              laugh +
              0.44 * bump(t, 0.13, 0.446, 0.82) +
              // Teeth chatter as the head drops back onto the neck.
              0.13 * Math.abs(Math.sin(34 * t)) * bump(t, 2.84, 2.94, 3.3) +
              0.214 * bell(t, 1.87, 0.097) +
              0.278 * bell(t, 2.62, 0.23),
          ),
        ),
      );
    // An uneven skull rides over its own brow and jaw as it rolls.
    if (t > 0.5 && t < 2.5) {
      const low = Math.min(
        lowest(skull, shared.pieces[1]!.samples, 3),
        lowest(jaw, shared.pieces[2]!.samples, 3),
      );
      const rolling = smooth(1.2, 1.36, t) * (1 - smooth(1.98, 2.14, t));
      const rise = Math.max(0.006 - low, (0.006 - low) * rolling);
      skull.elements[13]! += rise;
      jaw.elements[13]! += rise;
      center.y += rise;
    }
    shadowCenter.value.copy(center);
    for (let id = 1; id <= 22; id++) {
      const { center: p, samples, size } = shared.pieces[id]!;
      let a = M();
      if (id === 1) a = skull;
      else if (id === 2) a = jaw;
      else {
        let delay = 0.111 * rng(id + 33);
        let f = clamp((t - 0.168 - delay) / (0.373 + 0.118 * rng(id)));
        let u = smooth(2.028 + delay, 2.392 + 0.267 * rng(id + 88), t);
        let k = f * (1 - u);
        let drop = f * f * (1 - u);
        let offset = V(),
          spin = 0;
        if (id <= 10) a.copy(hunched);
        if (id === 9) {
          const d = 1 - 0.798 * drop;
          a.premultiply(M().makeScale(1 + 0.047 * k, d, 1 + 0.12 * k));
        } else {
          const angles: Record<number, number> = {
            3: 1.52,
            11: 0.42,
            12: -0.73,
            13: 0.22,
            14: -1.03,
            15: 1.396,
            16: 0.014,
            17: -1.21,
            18: -1.182,
            19: 0.3,
            20: 1.29,
            21: -0.19,
            22: -0.86,
          };
          const flat = id in angles;
          let end = 0.072 + size.y * 0.43;
          if (flat) end = 0.125;
          if (id <= 10) end = 0.235 + (id - 3) * 0.04;
          if (id === 10) end = 0.116;
          if (id === 19 || id === 22) end = 0.079;
          const freePart = 0.235 + 0.405 * rng(id);
          offset.set(
            ((rng(id + 19) - 0.7) * freePart + (id === 22 ? -0.41 : 0)) * k,
            (end - p.y) * drop +
              0.103 * Math.sin(k * Math.PI) +
              0.055 * bell(t, 0.714 + delay, 0.079) +
              0.129 * bell(t, 2.359 + delay, 0.105),
            (0.365 * rng(id) - 0.064) * k,
          );
          spin = (rng(id + 112) - 0.6) * 2.29 * k;
          if (id === 22)
            a = pivot(
              V(-0.052, 0.919, 0.776),
              rot(Z, 0.154 * Math.sin(time * 3.01) + 0.264 * glance),
            );
          if (id === 10)
            a.premultiply(
              pivot(V(0, 1.21, 0.448), rot(Z, 0.063 * Math.sin(time * 2.81))),
            );
          a.premultiply(
            pivot(
              p,
              rot(up, spin).multiply(
                rot(Z, flat ? angles[id]! * k : 0.16 * Math.sin(spin)),
              ),
            ),
          );
          a.premultiply(shift(offset));
        }
      }
      // Clamp each tumbling piece to the floor at its lowest transformed vertex.
      if (id >= 3 && t >= 0 && t < duration) {
        const low = lowest(a, samples);
        const ground =
          id >= 11 ? smooth(0.591, 0.872, t) * (1 - smooth(2.04, 2.28, t)) : 0;
        a.elements[13]! +=
          Math.max(0.004 - low, (0.007 - low) * ground) *
          smooth(0, 0.1, t) *
          (1 - smooth(3.1, duration, t));
      }
      pose.value[id]!.copy(a);
    }
    for (let i = 0; i < 114; i++) {
      const c = rng(137 + i),
        h = (time * (0.34 + 0.177 * rng(i)) + c) % 1;
      const theta = rng(i + 86) * 6.28;
      const r = 0.25 + (0.55 + 0.33 * h) * rng(i + 141);
      let P = V(
        r * Math.cos(theta + h),
        0.43 + 1.13 * h,
        r * Math.sin(theta + h) - 0.13,
      );
      let amp = 0.29 * Math.sin(Math.PI * h);
      if (i > 17) {
        const f = clamp((t - 0.54 - 0.23 * c) / 1.027),
          s = smooth(1.78 + 0.22 * c, 2.78 + 0.14 * c, t);
        const height = 4 * f * (1 - f) * (0.3 + 0.84 * rng(i + 178));
        P.set(
          Math.cos(theta + 4 * s) * r * (0.28 + 1.08 * f - 0.99 * s),
          0.18 + height + s * (1.86 + 0.34 * c),
          Math.sin(theta + 4 * s) * r * (0.28 + 1.08 * f - 0.99 * s),
        );
        amp = 1.32 * (Math.sin(Math.PI * f) + Math.sin(Math.PI * s));
      }
      motes.setXYZ(i, ...P.toArray());
      alpha.setX(i, amp);
    }
    motes.needsUpdate = alpha.needsUpdate = true;

    return down;
  }
  draw(0, -1);
  return {
    scene,
    draw,
    dispose() {
      scene.removeFromParent();
      mat.dispose();
      plane.geometry.dispose();
      plane.material.dispose();
      dust.material.dispose();
      moteGeo.dispose();
    },
  };
}

export async function rattleSubject(
  base: string,
  trigger: { current: number },
  preview: boolean,
): Promise<Model3DSubject> {
  const shared = await resources(base);
  const pet = rig(shared, false);
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const sun = (
    color: number,
    intensity: number,
    x: number,
    y: number,
    z: number,
  ) => {
    const l = new T.DirectionalLight(color, intensity);
    l.position.set(x, y, z);
    return l;
  };
  let start = -10,
    last = trigger.current;
  let camera: T.PerspectiveCamera;
  function frame(down: number) {
    const az = 0.29,
      el = 0.223;
    const span =
      (3.67 + 0.25 * down) *
      Math.max(1, (0.948 + 0.297 * down) / camera.aspect);
    const distance = span / 0.517;
    pet.scene.position.set(-0.016, -1.192 + 0.408 * down, -0.17);
    camera.position
      .set(
        Math.sin(az) * Math.cos(el),
        Math.sin(el),
        Math.cos(az) * Math.cos(el),
      )
      .multiplyScalar(distance);
    camera.lookAt(0, 0, 0);
  }
  return {
    object: pet.scene,
    exposure: 0.64,
    lights: [
      new T.HemisphereLight(0xc4d5ff, 0x513043, 0.52),
      sun(0xffefdc, 2.18, -4, 6, 4),
      sun(0x71faff, 4.72, 3, 3, -4),
      sun(0xff9239, 2.71, -5, 2, -4),
    ],
    configureCamera(cam, width, height) {
      camera = cam;
      camera.aspect = width / height;
      camera.fov = 29;
      frame(0);
      camera.updateProjectionMatrix();
    },
    update(t) {
      if (!preview) return;
      if (last !== trigger.current) {
        last = trigger.current;
        if (t - start >= duration) start = t;
      }
      const age = t - start;
      const down = pet.draw(reduced.matches ? 0 : t, age);
      frame(reduced.matches ? 0 : down);
    },
    dispose() {
      pet.dispose();
      shared.dispose();
    },
  };
}

export async function loadRattle(base: string) {
  const shared = await resources(base);
  return {
    dispose: shared.dispose,
    create() {
      const pet = rig(shared, true),
        root = new T.Group();
      root.name = "Rattle";
      // Leave room to the right for the rolling skull.
      pet.scene.rotation.y = -0.29;
      pet.scene.position.x = -0.36;
      root.add(pet.scene);
      const pick = new T.Mesh(
        new T.SphereGeometry(1, 16, 12),
        new T.MeshBasicMaterial({ visible: false }),
      );
      pick.position.set(-0.36, 1.22, 0);
      pick.scale.set(1.28, 1.38, 1.07);
      root.add(pick);
      let start = -10;
      return {
        root,
        pick,
        flare(t: number) {
          if (t - start >= duration) start = t;
        },
        isFlaring(t: number) {
          return start >= 0 && t - start < duration;
        },
        tick(time: number, reduced: boolean, offset: number) {
          const age = time - start;
          pet.draw(reduced ? 0 : time + offset, age);
          return !reduced || age < duration;
        },
        dispose() {
          root.removeFromParent();
          pick.geometry.dispose();
          pick.material.dispose();
          pet.dispose();
        },
      };
    },
  };
}
