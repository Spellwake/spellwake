import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";

const sizes = {
  model: 6086468,
  shadow: 147456,
  breath: 19200000,
  tail: 7962624,
};
type Part = keyof typeof sizes;
const pending = new Map<string, Promise<ArrayBuffer>>();

// The approved runtime files are gzip streams inside binary assets, independent
// of HTTP content encoding. Coalesce concurrent tile, preview and seat requests.
function readPart(base: string, part: Part) {
  const url =
    base.replace(/\/$/, "") + "/cosmetics/pets/cinder/" + part + ".bin";
  const existing = pending.get(url);
  if (existing) return existing;
  const request = fetch(url)
    .then(async (response) => {
      if (!response.ok || !response.body)
        throw new Error("Missing Cinder " + part);
      const data = await new Response(
        response.body.pipeThrough(new DecompressionStream("gzip")),
      ).arrayBuffer();
      if (data.byteLength !== sizes[part])
        throw new Error("Invalid Cinder " + part);
      return data;
    })
    .finally(() => pending.delete(url));
  pending.set(url, request);
  return request;
}

function modelGeometry(data: ArrayBuffer) {
  const [n, f] = new Uint32Array(data, 0, 2);
  if (n !== 73595 || f !== 139230 * 3)
    throw new Error("Invalid Cinder geometry");
  const geo = new T.BufferGeometry(),
    buffer = new T.InterleavedBuffer(new Float32Array(data, 8, n * 15), 15);
  for (const [key, offset] of [
    ["position", 0],
    ["normal", 3],
    ["color", 6],
    ["props", 9],
    ["baked", 12],
  ] as const) {
    geo.setAttribute(key, new T.InterleavedBufferAttribute(buffer, 3, offset));
  }
  geo.setIndex(new T.BufferAttribute(new Uint32Array(data, 8 + n * 60, f), 1));
  return geo;
}

function frames(data: ArrayBuffer, w: number, h: number, d: number) {
  const stride = w * h * d;
  return Array.from({ length: data.byteLength / stride }, (_, i) => {
    const t = new T.Data3DTexture(
      new Uint8Array(data, stride * i, stride),
      w,
      h,
      d,
    );
    t.format = T.RedFormat;
    t.minFilter = t.magFilter = T.LinearFilter;
    t.needsUpdate = true;
    return t;
  });
}

async function resources(base: string, interactive: boolean) {
  const [model, shadow, tail, breath] = await Promise.all([
    readPart(base, "model"),
    readPart(base, "shadow"),
    readPart(base, "tail"),
    interactive ? readPart(base, "breath") : null,
  ]);
  const geometry = modelGeometry(model);
  const contact = new T.DataTexture(
    new Uint8Array(shadow),
    384,
    384,
    T.RedFormat,
  );
  contact.minFilter = contact.magFilter = T.LinearFilter;
  contact.needsUpdate = true;
  const gas = breath ? frames(breath, 120, 50, 50) : [];
  const torch = frames(tail, 48, 72, 48);
  return {
    geometry,
    contact,
    gas,
    torch,
    dispose() {
      geometry.dispose();
      contact.dispose();
      for (const t of [...gas, ...torch]) t.dispose();
    },
  };
}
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
const front = V(Math.sin(-0.64), 0, Math.cos(-0.64)),
  axis = V(Math.cos(-0.64), 0, -Math.sin(-0.64)),
  body = (x: number, y: number, z: number) =>
    V(0, y, 0).addScaledVector(axis, x).addScaledVector(front, z),
  head = body(0, 1.871, 0.301);
const plus = (p: T.Vector3, dir: T.Vector3, t: number) =>
  p.clone().addScaledVector(dir, t);
const fromHead = (x: number, y: number, z: number) =>
  plus(plus(head, axis, x), front, z).add(V(0, y, 0));

function rig(shared: Awaited<ReturnType<typeof resources>>, tabletop: boolean) {
  const scene = new T.Group(),
    scale = V();
  const { contact } = shared;
  const ember = new T.PointLight(0xff4b0a, 1.4, 5, 2);
  const glowLight = new T.PointLight(0xff680e, 1.14, 2.3);
  if (!tabletop) scene.add(ember, glowLight);
  const mat = new T.MeshStandardMaterial({
    metalness: 0.088,
    roughness: 0.49,
    color: 0xffffff,
    vertexColors: true,
    envMapIntensity: 0.38,
    side: T.DoubleSide,
  });
  const heat = { value: 1 },
    flare = { value: 0 },
    now = { value: 0 },
    bones = { value: Array.from({ length: 16 }, M) };
  const pawHeight = { value: 0 },
    closing = { value: 0 },
    vfx = { time: now, heat, flare, closing, pawHeight };
  // The table uses its own lighting rig. Keep both fire lights local to the studio.
  if (tabletop) mat.color.setScalar(1.7);
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, vfx, { bones });
    shader.vertexShader =
      "attribute vec3 props; attribute vec3 baked; uniform mat4 bones[16]; varying vec3 vInfo,vBaked,vLocal;\n" +
      shader.vertexShader
        .replace(
          "#include <beginnormal_vertex>",
          `#include <beginnormal_vertex>
   int id=int(props.z+.1); mat4 rig=bones[id];
   if(id==2)rig=mix(0.,1.,smoothstep(1.02,1.745,position.y))*rig+(1.-smoothstep(1.02,1.745,position.y))*bones[1];
   if(id==10||id==11){
     float upper=smoothstep(.485,.722,position.y);
     float lower=smoothstep(.163,.36,position.y);
     rig=rig*upper+bones[id+2]*((1.-upper)*lower)+bones[id+4]*(1.-lower);
   }
   objectNormal=mat3(rig)*objectNormal;`,
        )
        .replace(
          "#include <begin_vertex>",
          `#include <begin_vertex>
   transformed=(rig*vec4(position,1.)).xyz;
   if(id==9)transformed=mix(position,transformed,smoothstep(.65,1.47,position.z));
   vInfo=props;vBaked=baked;vLocal=position;`,
        );
    shader.fragmentShader =
      "varying vec3 vInfo,vBaked,vLocal; uniform float heat,flare,time,closing;\n" +
      noise +
      "\n" +
      shader.fragmentShader
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
     float fine=noise3(vLocal*111.0);
     roughnessFactor=clamp(vInfo.y+.19*(fine-.5),.22,.89);`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
    vec3 d1=dFdx(vViewPosition), d2=dFdy(vViewPosition);
    float plates=0.;
    if(vInfo.z<3.5||vInfo.z>8.5){
      vec3 seed=vLocal*16.;
      vec3 cell=floor(seed);
      vec3 fractal=fract(seed);
      float a=8.,b=8.;
      for(int i=-1;i<2;i++)for(int j=-1;j<2;j++)for(int k=-1;k<2;k++){
        vec3 stepCell=vec3(i,j,k), at=cell+stepCell;
        vec3 d=stepCell-fractal+.23+.54*vec3(hash3(at),hash3(at-9.11),hash3(at+23.11));
        float r=dot(d,d);
        b=min(b,max(a,r));
        a=min(a,r);
      }
      plates=smoothstep(.009,.269,b-a);
    }
    float h=.000286*plates+.000173*fine+.00007*noise3(vLocal*266.);
    h+=.00048*pow(noise3(vLocal*36.),1.6);
    if(vInfo.z>3.5&&vInfo.z<5.5)h=0.;
    vec3 u=cross(d2,normal),v=cross(normal,d1);float det=dot(d1,u);
    normal=normalize(normal+sign(det)*(dFdx(h)*u+dFdy(h)*v)/max(1e-7,abs(det)));`,
        )
        .replace(
          "#include <opaque_fragment>",
          `
    float occ=.16+.84*smoothstep(.04,.96,vBaked.x);
    float vein=vInfo.x;
    if(vInfo.z>2.5&&vInfo.z<6.5)vein*=.085+1.2*flare+(vInfo.z>3.5&&vInfo.z<5.5?.48:0.);
    vec3 lava=vec3(1.,.135,.011);
    float hue=heat*(.57+.41*noise3(vLocal*18.+time*.36)+.14*fine);
    vec3 glow=(vInfo.z>3.5&&vInfo.z<5.5)?vec3(1.,.297,.009)*min(vein,.42)*.61:lava*(vein*hue+vBaked.y*.55*heat);
    outgoingLight*=(.943+.081*plates)*mix(.78,1.14,noise3(vLocal*10.))*occ*(.72+.2*vBaked.z+.14*fine);
    outgoingLight+=glow;
    if(vInfo.z>3.5&&vInfo.z<5.5){
      float y=vBaked.z;
      float edge=abs(y+.14*closing);
      float cover=smoothstep(.974,1.03,edge+closing*1.061);
      float crease=smoothstep(.027,.105,edge);
      float lighting=.47+.4*max(0.,dot(normal,normalize(vec3(-.5,.76,.36))))+.14*noise3(35.*vLocal);
      vec3 lids=vec3(.63,.050,.024)*lighting*(.106+.894*crease)*(.95+.24*y);
      outgoingLight=mix(outgoingLight,lids,cover);
    }
    #include <opaque_fragment>`,
        );
  };
  const noise = `
float hash3(vec3 p){p=fract(p*vec3(.1031,.103,.0973));p+=dot(p,p.yzx+33.33);return fract((p.x+p.y)*p.z);}
float noise3(vec3 p){
vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
return mix(mix(mix(hash3(i),hash3(i+vec3(1,0,0)),f.x),mix(hash3(i+vec3(0,1,0)),hash3(i+vec3(1,1,0)),f.x),f.y),
mix(mix(hash3(i+vec3(0,0,1)),hash3(i+vec3(1,0,1)),f.x),mix(hash3(i+vec3(0,1,1)),hash3(i+1.),f.x),f.y),f.z);}`;

  const dragon = new T.Mesh(shared.geometry, mat);
  dragon.frustumCulled = false;
  scene.add(dragon);
  const floor = new T.Mesh(
    new T.PlaneGeometry(5, 5),
    new T.ShaderMaterial({
      uniforms: { ...vfx, contact: { value: contact } },
      depthWrite: false,
      transparent: true,
      vertexShader: `varying vec2 p;void main(){p=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader:
        noise +
        `uniform float pawHeight; uniform sampler2D contact;uniform float flare;varying vec2 p; void main(){
 vec2 q=(p-vec2(.08,-.22))*vec2(.9,1.);
 float d=length(q);
 vec2 nearPaw=p-vec2(-.126,-.799);
 float density=texture2D(contact,p/5.+.5).r;
 density*=1.-.61*pawHeight*exp(-15.*dot(nearPaw,nearPaw));
 float shade=(1.-smoothstep(1.5,2.47,d))*(.23*exp(-d*d)+.95*density);
 vec3 spill=vec3(.43,.065,.004)*(exp(-4.*dot(p-vec2(.71,-1.49),p-vec2(.71,-1.49)))+flare*exp(-3.*dot(p+vec2(1.56,1.63),p+vec2(1.56,1.63))));
 gl_FragColor=vec4(spill,clamp(shade+spill.r,0.,.89));
 #include <colorspace_fragment>
 }`,
    }),
  );
  floor.rotation.x = -Math.PI / 2;
  floor.position.y = 0.0005;
  scene.add(floor);
  function flame(tail: boolean, textures: T.Data3DTexture[]) {
    const uniforms = {
      gas: { value: textures[0] },
      nextGas: { value: textures[1] },
      frame: { value: 0 },
      cam: { value: V() },
      ...vfx,
    };
    const mat = new T.ShaderMaterial({
      uniforms,
      transparent: true,
      depthWrite: false,
      premultipliedAlpha: true,
      blending: T.AdditiveBlending,
      side: T.FrontSide,
      vertexShader: `varying vec3 p;void main(){p=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `varying vec3 p; uniform vec3 cam;uniform highp sampler3D gas,nextGas;uniform float frame,flare,time;
 void main(){
 vec3 rd=normalize(p-cam);
 vec3 r0=(-.5-cam)/rd,r1=(.5-cam)/rd;
 float t0=max(max(min(r0.x,r1.x),min(r0.y,r1.y)),min(r0.z,r1.z));
 float t1=min(min(max(r0.x,r1.x),max(r0.y,r1.y)),max(r0.z,r1.z));
 float stepSize=(t1-t0)/72.;
 vec3 q=cam+rd*(t0+.5*stepSize)+.5;
 vec3 col=vec3(0.);
 for(int i=0;i<72;i++){
   vec3 uv=q;
   #ifndef TAIL
   uv.y+=.055*uv.x*sin(13.*uv.x-9.*time);
   uv.yz=.5+(uv.yz-.5)*1.15;
   #endif
   float f=mix(texture(gas,uv).r,texture(nextGas,uv).r,frame);
   #ifdef TAIL
   col+=vec3(3.7*f,1.34*f*f,.19*f*f*f*f)*stepSize*2.5;
   #else
   f*=1.-smoothstep(.33,.498,length(uv.yz-.5));
   col+=vec3(3.*f,1.36*f*f,.54*f*f*f*f)*stepSize*2.5;
   #endif
   q+=rd*stepSize;
 }
 gl_FragColor=vec4(col,1.);
 #include <tonemapping_fragment>
 #include <colorspace_fragment>
 gl_FragColor.a=clamp(max(gl_FragColor.r,max(gl_FragColor.g,gl_FragColor.b)),0.,1.);
 }`,
    });
    if (tail) mat.defines = { TAIL: 1 };
    const mesh = new T.Mesh(new T.BoxGeometry(1, 1, 1), mat);
    scene.add(mesh);
    mesh.onBeforeRender = (_renderer, _scene, camera) => {
      mesh.worldToLocal(camera.getWorldPosition(uniforms.cam.value));
    };
    function setFrame(t: number) {
      const i = Math.floor(t);
      uniforms.gas.value = textures[i];
      uniforms.nextGas.value = textures[(i + 1) % textures.length];
      uniforms.frame.value = t - i;
    }
    return { mesh, setFrame };
  }
  const { mesh: fire, setFrame: breathFrame } = flame(false, shared.gas);
  const { mesh: torch, setFrame: torchFrame } = flame(true, shared.torch);
  torch.renderOrder = 2;
  function wisps() {
    const count = 198;
    const geometry = new T.BufferGeometry();
    const position = new T.BufferAttribute(new Float32Array(count * 3), 3);
    const props = new T.BufferAttribute(new Float32Array(count * 3), 3);
    geometry.setAttribute("position", position);
    geometry.setAttribute("params", props);
    const material = new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      premultipliedAlpha: true,
      blending: T.AdditiveBlending,
      uniforms: { height: { value: 220 } },
      vertexShader: `attribute vec3 params; varying vec3 info; uniform float height;
   void main(){
    vec4 pt=modelViewMatrix*vec4(position,1.);
    gl_Position=projectionMatrix*pt; info=params;
    gl_PointSize=max(1.,height*params.x*projectionMatrix[1][1]*.5/-pt.z);
   }`,
      fragmentShader: `varying vec3 info;void main(){
   vec2 d=gl_PointCoord*2.-1.;
   float r=dot(d,d);
   vec3 smoke=vec3(.68,.75,.85)*pow(max(0.,1.-r),3.);
   vec3 spark=vec3(1.3,.33,.06)*exp(-r*8.)+vec3(.95,.55,.2)*exp(-r*42.);
   vec3 energy=mix(smoke,spark,info.z)*info.y;
   gl_FragColor=vec4(energy,clamp(max(energy.r,max(energy.g,energy.b)),0.,1.));
  }`,
    });
    const points = new T.Points(geometry, material);
    points.frustumCulled = false;
    points.renderOrder = 3;
    scene.add(points);
    const viewport = new T.Vector2();
    points.onBeforeRender = (renderer) => {
      material.uniforms["height"]!.value =
        renderer.getDrawingBufferSize(viewport).y *
        scene.getWorldScale(scale).x;
    };
    const random = (i: number) =>
      (((Math.sin(i * 227.51) * 16347.8) % 1) + 1) % 1;
    return (
      time: number,
      t: number,
      B: T.Matrix4,
      mouth: T.Vector3,
      aim: T.Vector3,
      rise: number,
    ) => {
      for (let i = 0; i < 96; i++) {
        const sign = i < 48 ? 1 : -1;
        const a = (time * 0.69 + i / 48 + sign * 0.032 + 1) % 1,
          phase = 3.12 * (time - a / 0.69);
        const breath = Math.pow(0.5 - 0.5 * Math.sin(phase), 2);
        const p = fromHead(0.224 * sign, 0.04, 0.681).applyMatrix4(B);
        p.addScaledVector(
          front,
          0.045 + 0.19 * Math.sqrt(a) + a * 0.122 * Math.sin(11 * a - time * 2),
        ).addScaledVector(
          axis,
          sign * (0.1 * a + 0.078 * a * Math.sin(time * 3 - 9 * a)),
        );
        p.y += 0.016 + a * (0.62 + 0.12 * Math.cos(time - 4 * a));
        position.setXYZ(i, p.x, p.y, p.z);
        props.setXYZ(
          i,
          0.042 + 0.263 * a,
          0.046 *
            breath *
            (1 - rise) *
            Math.sin(Math.PI * a) ** 0.74 *
            (1 - 0.76 * a),
          0,
        );
      }
      for (let i = 168; i < count; i++) {
        const a = (time * (0.78 + random(i) * 0.54) + random(i + 43)) % 1;
        const p = glowLight.position.clone();
        p.y += a * (0.34 + 0.34 * random(i + 29));
        p.x +=
          0.084 * Math.sin(time * 2.4 - a * 3) +
          a * 0.31 * (random(i + 53) - 0.5);
        p.z += a * 0.34 * (random(i + 42) - 0.5);
        position.setXYZ(i, p.x, p.y, p.z);
        props.setXYZ(
          i,
          0.014 + 0.027 * random(i + 37),
          Math.sin(a * Math.PI) ** 2 * (0.48 + 0.4 * rise),
          1,
        );
      }
      for (let i = 96; i < 168; i++) {
        const a = clamp(
          (t - 0.81 - 0.89 * random(i)) / (0.41 + 0.36 * random(i + 103)),
        );
        const p = plus(
          mouth,
          aim,
          0.04 + (1.46 + 0.68 * random(i + 101)) * (1 - (1 - a) ** 1.36),
        );
        p.addScaledVector(axis, a * (random(i + 65) - 0.5) * 0.91);
        p.y += a * (random(i + 23) - 0.44) * 1.2 - 0.28 * a * a;
        position.setXYZ(i, p.x, p.y, p.z);
        props.setXYZ(
          i,
          0.029 + 0.045 * random(i + 58),
          Math.sin(Math.PI * a) * 1.17,
          1,
        );
      }
      position.needsUpdate = props.needsUpdate = true;
    };
  }
  const motes = wisps();
  function tailFlame(t: number, tip: T.Vector3, puff: number) {
    torchFrame((t * 41) % 48);
    const size = 0.823 + 0.068 * Math.sin(t * 8.1) + 0.28 * puff;
    const up = V(
      0.19 * Math.sin(t * 2.4),
      1,
      0.074 * Math.cos(t * 3.7),
    ).normalize();
    torch.position.copy(plus(tip, up, size * 0.415));
    torch.quaternion.setFromUnitVectors(V(0, 1, 0), up);
    torch.scale.set(0.928 * size, size, 0.928 * size);
    glowLight.position.copy(plus(tip, up, 0.157));
    glowLight.intensity = 0.048 + 0.102 * size;
  }
  const up = V(0, 1, 0);
  const bell = (t: number, c: number, w: number) =>
    Math.exp(-((t - c) ** 2) / (w * w));
  // The stance is solved from shoulder to planted wrist. Preserve the animal's
  // natural elbow plane when lifting a paw, and let the toes follow the wrist.
  const limbs = [1, -1].map((sign) => {
    const shoulder = body(0.338 * sign, 1.016, 0.083);
    const elbow = body(0.483 * sign, 0.604, 0.087);
    const wrist = body(0.353 * sign, 0.168, 0.546);
    const upper = elbow.clone().sub(shoulder),
      lower = wrist.clone().sub(elbow);
    const a = upper.length(),
      b = lower.length();
    const u = upper.clone().normalize(),
      v = lower.clone().normalize();
    const span = wrist.clone().sub(shoulder).normalize();
    const bend = plus(upper, span, -upper.dot(span)).normalize();
    const first = sign === 1 ? 10 : 11;
    function align(
      m: T.Matrix4,
      src: T.Vector3,
      dir: T.Vector3,
      target: T.Vector3,
      other: T.Vector3,
    ) {
      const q = new T.Quaternion().setFromUnitVectors(
        dir,
        other.clone().sub(target).normalize(),
      );
      m.makeRotationFromQuaternion(q);
      m.setPosition(target.clone().sub(src.clone().applyMatrix4(m)));
    }
    return (
      bones: T.Matrix4[],
      breath: number,
      phase: number,
      puff: number,
      rise: number,
    ) => {
      const rest = 1 - rise;
      const lift =
        sign === 1
          ? bell(phase, 1.554, 0.254) * rest
          : bell(phase, 4.93, 0.177) * rest * 0.24;
      if (sign === 1) pawHeight.value = lift;
      const S = shoulder
        .clone()
        .add(body(-0.019 * lift, breath * 0.73, 0.054 * puff - 0.026 * rise));
      const travel = body(sign * 0.057 * lift, 0.183 * lift, 0.059 * lift);
      const W = wrist.clone().add(travel);
      const d = W.clone().sub(S);
      const len = d.length();
      d.normalize();
      const h = (a * a - b * b + len * len) / (2 * len);
      const out = plus(bend, d, -bend.dot(d)).normalize();
      const E = plus(plus(S, d, h), out, Math.sqrt(Math.max(0, a * a - h * h)));
      align(bones[first]!, shoulder, u, S, E);
      align(bones[first + 2]!, elbow, v, E, W);
      const lag =
        (bell(phase, 1.467, 0.17) - 0.49 * bell(phase, 1.731, 0.133)) * rest;
      bones[first + 4]!.makeTranslation(...travel.toArray()).multiply(
        pivot(
          wrist,
          rot(axis, sign === 1 ? 0.121 * lag : 0.055 * lift).multiply(
            rot(up, 0.16 * sign * lift),
          ),
        ),
      );
    };
  });
  function draw(time: number, act: number) {
    const t = act,
      inhale = (1 - Math.cos(time * 3.12)) * 0.5;
    const rise = smooth(0.06, 0.6, t) - smooth(2.06, 2.95, t);
    const stretch = smooth(0.24, 0.8, t) - smooth(1.87, 2.81, t);
    const puff = smooth(0.754, 0.95, t) - smooth(1.64, 2, t);
    const open = smooth(0.64, 0.92, t) - smooth(1.71, 2.14, t);
    const breath =
      0.048 * inhale +
      0.083 * rise -
      0.086 * puff -
      0.069 * bell(t, 0.154, 0.109) +
      0.048 * bell(t, 2.313, 0.115) -
      0.033 * bell(t, 2.531, 0.134);
    const phase = time % 7.32;
    const glance = smooth(0.32, 0.77, phase) - smooth(1.64, 2.15, phase);
    const look = smooth(3.19, 3.63, phase) - smooth(4.7, 5.26, phase);
    const blink =
      Math.max(
        bell(phase, 2.077, 0.071),
        bell(phase, 5.84, 0.083),
        bell(phase, 6.13, 0.068),
      ) *
      (1 - rise);
    closing.value = blink;
    const tilt =
      (0.368 * glance - 0.314 * look + 0.052 * Math.sin(3.16 * time)) *
        (1 - rise) -
      0.398 * rise +
      0.037 * puff * Math.sin(7 * t);
    const roll =
      (0.172 * glance - 0.213 * look + 0.027 * Math.sin(time * 3.12 + 0.73)) *
      (1 - rise);
    const nod =
      (0.092 -
        0.082 * inhale +
        0.176 * bell(phase, 4.3, 0.31) -
        0.121 * bell(phase, 1.02, 0.24)) *
        (1 - rise) +
      0.123 * puff -
      0.328 * rise +
      0.18 * bell(t, 0.165, 0.126);
    now.value = time;
    heat.value = 0.84 + 0.37 * inhale + 1.27 * puff;
    flare.value = puff;
    const B = bones.value;
    B[1]!.makeScale(1, 1 + breath, 1);
    const flick = 0.152 * Math.sin(time * 2.13) + 0.065 * Math.sin(time * 4.09);
    B[9]!.makeTranslation(
      flick + 0.136 * rise,
      0.079 + 0.072 * Math.sin(time * 3.26) + 0.133 * rise,
      0.035 * Math.cos(time * 2.13),
    );
    tailFlame(time, body(1.592, 0.422, 0.729).applyMatrix4(B[9]!), puff);
    const chin = pivot(
      head,
      rot(up, tilt).multiply(rot(axis, nod)).multiply(rot(front, roll)),
    );
    const shift = body(
      0.085 * glance - 0.043 * look,
      breath * 1.76 +
        0.078 * rise -
        0.174 * bell(phase, 4.3, 0.31) * (1 - rise),
      0.075 * inhale - 0.164 * rise + 0.317 * puff,
    );
    B[3]!.makeTranslation(...shift.toArray()).multiply(chin);
    B[2]!.copy(B[3]!);
    for (const sign of [-1, 1]) {
      B[sign > 0 ? 4 : 5]!.copy(B[3]!);
      limbs[sign > 0 ? 0 : 1]!(B, breath, phase, puff, rise);
      const root = body(0.288 * sign, 1.005, -0.244);
      const twitch =
        bell(phase, 2.73 + sign * 0.053, 0.184) +
        0.57 * bell(phase, 3.063 + sign * 0.054, 0.121) +
        0.82 * bell(phase, 5.47 + sign * 0.113, 0.192);
      const flap =
        (-0.265 + 0.069 * Math.sin(time * 3.12 - 0.7) + 0.25 * twitch) *
          (1 - rise) +
        0.645 * stretch +
        0.137 * bell(t, 0.79, 0.152) -
        0.081 * bell(t, 1.18, 0.156) -
        0.11 * bell(t, 2.45, 0.18);
      B[sign > 0 ? 7 : 8]!.makeTranslation(0, breath * 1.18, 0).multiply(
        pivot(
          root,
          rot(front, sign * flap).multiply(
            rot(
              up,
              sign * (0.609 - 0.942 * stretch - 0.251 * twitch * (1 - rise)),
            ),
          ),
        ),
      );
    }
    B[6]!
      .copy(B[3]!)
      .multiply(
        pivot(
          fromHead(0, -0.14, 0.183),
          rot(
            axis,
            0.482 * open +
              0.08 * bell(phase, 1.035, 0.29) * (1 - rise) +
              0.022 * inhale,
          ),
        ),
      );
    const mouth = fromHead(0, -0.314, 0.813).applyMatrix4(B[3]!);
    const aim = front
      .clone()
      .applyAxisAngle(axis, 0.176 * open)
      .transformDirection(B[3]!);
    motes(time, t, B[3]!, mouth, aim, rise);
    const p = (act - 0.74) * 40;
    fire.visible = shared.gas.length > 0 && p >= 0 && p < 63;
    if (fire.visible) {
      breathFrame(p);
      fire.position.copy(plus(mouth, aim, 0.818));
      fire.scale.set(1.94, 1.08, 1.02);
      fire.quaternion.setFromUnitVectors(V(1, 0, 0), aim);
    }
    ember.position
      .copy(plus(mouth, aim, 0.34))
      .addScaledVector(V(0, 1, 0), 0.11);
    ember.intensity = 0.015 + 0.055 * inhale + 3.8 * puff;

    return stretch;
  }
  draw(0, -1);
  return {
    scene,
    draw,
    dispose() {
      scene.removeFromParent();
      mat.dispose();
      scene.traverse((obj) => {
        if (
          obj !== dragon &&
          (obj instanceof T.Mesh || obj instanceof T.Points)
        ) {
          obj.geometry.dispose();
          obj.material.dispose();
        }
      });
    },
  };
}
const duration = 3.09;

/** Preview uses the same orbit pivot as the other cosmetics. Pull back as the wings open. */
export async function cinderSubject(
  base: string,
  trigger: { current: number },
  preview: boolean,
): Promise<Model3DSubject> {
  const shared = await resources(base, preview);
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
  function frame(stretch: number) {
    const az = -0.275 + 0.272 * stretch,
      el = 0.261;
    const span =
      ((3.65 + 1.35 * stretch) *
        Math.max(1, (1.055 + 0.148 * stretch) / camera.aspect)) /
      (preview ? 1.05 - 0.065 * stretch : 1.08);
    const distance = span / 0.517;
    pet.scene.position.set(
      -0.178 + 0.548 * stretch,
      -1.16 - 0.09 * stretch,
      -0.097 - 0.23 * stretch,
    );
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
    exposure: 0.78,
    lights: [
      new T.HemisphereLight(0xc4d5ff, 0x925341, 0.81),
      sun(0xffecd3, 2.83, -4, 6, 4),
      sun(0x98cfff, 5.2, 3, 3, -4),
      sun(0xff9329, 3.93, -5, 2, -4),
    ],
    configureCamera(cam, width, height) {
      camera = cam;
      camera.aspect = width / height;
      camera.fov = 29;
      frame(0);
      camera.updateProjectionMatrix();
    },
    update(t) {
      if (last !== trigger.current) {
        last = trigger.current;
        if (t - start >= duration) start = t;
      }
      const age = t - start;
      const stretch = pet.draw(reduced.matches ? 0 : t, age);
      frame(reduced.matches ? 0 : stretch);
    },
    dispose() {
      pet.dispose();
      shared.dispose();
    },
  };
}

export async function loadCinder(base: string) {
  const shared = await resources(base, true);
  return {
    dispose: shared.dispose,
    create() {
      const pet = rig(shared, true),
        root = new T.Group();
      root.name = "Cinder";
      // Aim the plume across the mat and keep the tail inside the right edge.
      pet.scene.rotation.y = -0.18;
      pet.scene.position.x = -0.34;
      root.add(pet.scene);
      const pick = new T.Mesh(
        new T.SphereGeometry(1, 16, 12),
        new T.MeshBasicMaterial({ visible: false }),
      );
      pick.position.set(-0.34, 1.22, 0);
      pick.scale.set(1.28, 1.38, 1.07);
      root.add(pick);
      let start = -10;
      return {
        root,
        pick,
        flare(t: number) {
          if (t - start >= duration) start = t;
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
