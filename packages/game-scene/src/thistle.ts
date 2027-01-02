import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import { contactTexture, petGeometry, readPetPart } from "./pet-bakes";
import { bump, petActions, ring, slam } from "./pet-motion";
const { duration, beats } = petActions.thistle;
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

function earSpine(s: number, a: number) {
  return V(
    s * (0.141 + 0.25 * (s > 0 ? 1 : 0.74) * a - 0.017 * Math.sin(Math.PI * a)),
    1.53 + 1.05 * a,
    0.314 - a * ((s > 0 ? 0.235 : 0.15) + 0.18 * a),
  );
}
// Closest station on the cartilage spine, shared by the skin, fur and rolled rim.
function station(point: T.Vector3, s: number) {
  let a = clamp((point.y - 1.53) / 1.05);
  for (let i = 0; i < 3; i++) {
    const normal = earSpine(s, a + 0.001)
      .sub(earSpine(s, a - 0.001))
      .multiplyScalar(500);
    a = clamp(
      a + point.clone().sub(earSpine(s, a)).dot(normal) / normal.lengthSq(),
    );
  }
  return a * 16;
}

async function resources(base: string) {
  const [data, ground] = await Promise.all([
    readPetPart(base, "thistle", "model", 16771592),
    readPetPart(base, "thistle", "shadow", 512 * 512),
  ]);
  const geometry = petGeometry(data, 237871, 208277),
    contact = contactTexture(ground, 512);
  const positions = geometry.getAttribute("position"),
    props = geometry.getAttribute("props");
  const stations = new T.BufferAttribute(new Float32Array(positions.count), 1);
  const origins = new Map<number, T.Vector3>();
  for (let i = 0; i < positions.count; i++) {
    const id = props.getZ(i);
    if (id === 6 || id === 7)
      stations.setX(
        i,
        station(V().fromBufferAttribute(positions, i), id === 6 ? 1 : -1),
      );
  }
  for (const j of geometry.getIndex()!.array) {
    const id = props.getZ(j);
    if (id >= 18 && !origins.has(id))
      origins.set(id, V().fromBufferAttribute(positions, j));
  }
  geometry.setAttribute("stationId", stations);
  return {
    geometry,
    contact,
    origins,
    dispose() {
      geometry.dispose();
      contact.dispose();
    },
  };
}
function rig(shared: Awaited<ReturnType<typeof resources>>, tabletop: boolean) {
  const { geometry, contact, origins } = shared;
  const scene = new T.Group();
  // Use a vertex texture for the joint palette to fit the WebGL 2 uniform budget.
  const palette = new Float32Array(43 * 16);
  const joints = new T.DataTexture(palette, 4, 43, T.RGBAFormat, T.FloatType);
  const light = new T.PointLight(0xfbcc45, 0.0, 2.34);
  if (!tabletop) scene.add(light);
  const muzzle = { value: V() },
    foldSpine = { value: 0 },
    lids = { value: 0 },
    wave = { value: 0 },
    roots = { value: Array.from({ length: 25 }, () => V()) };
  const earBones = { value: Array.from({ length: 34 }, () => M()) };
  function curl(s: number, bend: number, fan: number, swivel: number) {
    const start = s > 0 ? 0 : 17;
    const rest = earSpine(s, 0),
      tip = rest.clone();
    const q = new T.Quaternion(),
      last = q.clone();
    for (let j = 0; j <= 16; j++) {
      const a = j / 16;
      const flex = smooth(0.095, 0.792, a);
      const arc = 0.77 * flex + 0.23 * smooth(0.16, 0.49, a);
      q.setFromEuler(new T.Euler(bend * arc, swivel * flex, fan * flex, "ZXY"));
      const next = earSpine(s, a);
      // Integrate the rotated tangents to keep segment lengths fixed.
      tip.add(next.clone().sub(rest).applyQuaternion(last.slerp(q, 0.5)));
      earBones.value[start + j]!.makeRotationFromQuaternion(q).setPosition(
        tip.clone().sub(next.clone().applyQuaternion(q)),
      );
      rest.copy(next);
      last.copy(q);
    }
  }
  const glint = { value: 0 },
    clock = { value: 0 },
    shadowCenter = { value: V(0.59, 0, 0.32) },
    fall = { value: 0 };
  const mat = new T.MeshStandardMaterial({
    metalness: 0,
    roughness: 0.68,
    vertexColors: true,
    envMapIntensity: 0.187,
    side: T.DoubleSide,
  });
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, {
      glint,
      clock,
      wave,
      lids,
      foldSpine,
      earBones,
      joints: { value: joints },
    });
    shader.vertexShader =
      "uniform highp sampler2D joints;uniform mat4 earBones[34];attribute float stationId;uniform float clock,foldSpine;attribute vec3 baked,props;varying vec3 p,B,F;\n" +
      shader.vertexShader
        .replace(
          "#include <beginnormal_vertex>",
          `#include <beginnormal_vertex>
 int idx=int(props.z+.1);
 mat4 joint=mat4(texelFetch(joints,ivec2(0,idx),0),texelFetch(joints,ivec2(1,idx),0),texelFetch(joints,ivec2(2,idx),0),texelFetch(joints,ivec2(3,idx),0));
 mat4 earPose=mat4(1.);
 if(props.z>5.5&&props.z<7.5){
   int j=min(15,int(stationId));
   float u=stationId-float(j);
   if(props.z>6.5)j+=17;
   earPose=earBones[j]*(1.-u)+earBones[j+1]*u;
   objectNormal=mat3(earPose)*objectNormal;
 }
 if(idx<18)objectNormal=transpose(inverse(mat3(joint)))*objectNormal;
 else objectNormal=mat3(joint)*objectNormal;`,
        )
        .replace(
          "#include <begin_vertex>",
          `#include <begin_vertex>
 if(props.z>5.5&&props.z<7.5)transformed=(earPose*vec4(position,1.)).xyz;
 p=position; B=baked; F=props;
 if(props.z<1.5){
   float flex=smoothstep(-.59,.38,position.z)*foldSpine;
   transformed.y*=1.-.29*flex;
   transformed.z+=.102*flex;
 }
 if(props.z>17.5)transformed.x+=.061*position.y*sin(3.6*clock+position.z*3.+position.x*2.);
 transformed=(joint*vec4(transformed,1.)).xyz;
 `,
        );
    shader.fragmentShader =
      "varying vec3 p,B,F;uniform float glint,wave,lids;\n" +
      noise +
      "\n" +
      shader.fragmentShader
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
 float gold=float(F.y>=.245&&F.y<=.3&&F.z!=4.&&F.z!=5.);
 float fur=smoothstep(.749,.78,F.y);
 float lock=step(.9,F.y);
 float fine=noise3(p*148.);
 float fleck=noise3(p*29.);
 vec3 dir=(F.z==6.||F.z==7.)?vec3(134.,14.,105.):((F.z==2.)?vec3(119.,137.,22.):vec3(142.,39.,75.));
 float strand=noise3(dir*p+fleck*2.);
 diffuseColor.rgb*=.846+.18*fleck+.149*fine;
 diffuseColor.rgb*=mix(1.,.82+.36*strand,fur);
 roughnessFactor=clamp(F.y+.127*(fine-.47),.116,.99);`,
        )
        .replace(
          "#include <metalnessmap_fragment>",
          `#include <metalnessmap_fragment>
 metalnessFactor+=.77*gold;
 if(F.z>3.5&&F.z<5.5){
    float seam=p.y-1.386;
    float lid=smoothstep(.071-.041*lids,.089-.041*lids,abs(seam));
    diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.35,.147,.055)*(.78+.36*strand),lid);
    roughnessFactor=mix(.186,.84,lid);
    totalEmissiveRadiance*=1.-lid;
 }`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
 float h=.00021*fine+.00024*fleck+.00045*(strand-.39)*fur;
 vec3 d1=dFdx(vViewPosition),d2=dFdy(vViewPosition);
 vec3 u=cross(d2,normal),v=cross(normal,d1);
 float det=dot(d1,u);
 normal=normalize(normal+sign(det)*(dFdx(h)*u+dFdy(h)*v)/max(1e-7,abs(det)));`,
        )
        .replace(
          "#include <opaque_fragment>",
          `
 float ao=mix(.261,1.,smoothstep(.04,.95,B.x));
 ao=mix(ao,.8+.2*ao,step(17.5,F.z));
 ao=mix(ao,.59+.41*ao,lock);
 float velvet=pow(1.-abs(dot(normal,normalize(vViewPosition))),3.);
 float lighting=ao*(.835+.395*B.z+.06*fleck);
 if(F.z>1.5&&F.z<2.5&&F.y>.76){
    vec3 socket=vec3(abs(p.x),p.y,p.z)-vec3(.29,1.386,.698);
    float lidArea=1.-smoothstep(.08,.116,length(socket));
    lighting=mix(lighting,.935,lidArea*smoothstep(0.,.38,lids));
    float d=socket.y+.015-1.8*(socket.x-socket.z)*(socket.x-socket.z);
    float crease=(1.-smoothstep(.001,.005,abs(d)))*(1.-smoothstep(.079,.11,abs(socket.x-socket.z)));
    lighting*=1.-.93*crease*lidArea*smoothstep(.52,.83,lids);
 }
 outgoingLight*=lighting;
 if(abs(F.y-.69)<.007){
   float lip=.29+.71*velvet;
   outgoingLight+=diffuseColor.rgb*(.34+.59*lip)*(.54+.46*B.x);
 }
 outgoingLight+=vec3(.31,.19,.083)*velvet*fur*(.44+.56*B.z);
 outgoingLight+=vec3(1.,.55,.147)*F.x*(.53+glint*1.37)*((F.z>3.5&&F.z<5.5)?1.-smoothstep(.1,.64,lids):1.);
 if(F.z==2. && p.y>1.72 && F.y<.7){
  float q=(p.y-1.695)-wave*1.135;
  outgoingLight+=vec3(1.,.498,.068)*exp(-q*q*67.)*glint*1.77;
 }
 if(F.z>17.5 && F.x<.001)outgoingLight*=vec3(.49,.681,.538);
 #include <opaque_fragment>`,
        );
  };

  const rabbit = new T.Mesh(geometry, mat);
  rabbit.frustumCulled = false;
  scene.add(rabbit);
  const plane = new T.Mesh(
    new T.PlaneGeometry(5, 5),
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: {
        contact: { value: contact },
        fall,
        shadowCenter,
        muzzle,
        wave,
        roots,
      },
      vertexShader: `varying vec2 p;void main(){p=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader:
        noise +
        `uniform sampler2D contact;uniform float fall,wave;uniform vec3 roots[25];uniform vec3 shadowCenter,muzzle;varying vec2 p;void main(){
 float r=length(p-vec2(0.,.28));
 float grain=.52*noise3(vec3(15.*p,3.))+.48*noise3(vec3(118.*p,1.));
 float density=texture2D(contact,p/5.+.5).r;
 float e=length(p-shadowCenter.xz*vec2(1.,-1.));
 density*=1.-.72*exp(-e*e*12.)*fall;
 if(wave>0. && r<2.2){
    for(int i=0;i<25;i++){
      vec3 flower=roots[i];
      vec2 d=(p-flower.xy)*vec2(1.,1.22);
      float f=max(0.,1.-14.*dot(d,d));
      density+=flower.z*.409*f*f;
    }
 }
 vec2 underJaw=p-muzzle.xz*vec2(1.,-1.);
 density+=.74*exp(-8.5*dot(underJaw,underJaw))*(1.-smoothstep(.14,.7,muzzle.y));
 density=min(1.,density);

 float ring=(1.-smoothstep(.0,.19,abs(e-wave*2.85)))*smoothstep(.0,.11,wave)*(1.-smoothstep(.0,.69,wave))*(.56+.73*grain);
 gl_FragColor=vec4(mix(vec3(.014,.008,.016),vec3(.9,.68,.133),ring),max(.68*density,.42*ring)*(1.-smoothstep(1.9,2.43,r)));
 #include <tonemapping_fragment>
 #include <colorspace_fragment>
 }`,
    }),
  );
  plane.rotation.x = -Math.PI / 2;
  plane.position.y = 0.004;
  scene.add(plane);
  const moteGeo = new T.BufferGeometry(),
    motes = new T.BufferAttribute(new Float32Array(114 * 3), 3);
  moteGeo.setAttribute("position", motes);
  const alpha = new T.BufferAttribute(new Float32Array(114), 1);
  moteGeo.setAttribute("intensity", alpha);
  const height = { value: 650 };
  const dust = new T.Points(
    moteGeo,
    new T.ShaderMaterial({
      uniforms: { height },
      transparent: true,
      blending: T.AdditiveBlending,
      depthWrite: false,
      vertexShader: `attribute float intensity;varying float glow;uniform float height;void main(){
 vec4 p=modelViewMatrix*vec4(position,1.);gl_Position=projectionMatrix*p;
 gl_PointSize=height*.053*projectionMatrix[1][1]/-p.z;glow=intensity;}`,
      fragmentShader: `varying float glow;void main(){float r=length(gl_PointCoord-.5);gl_FragColor=vec4(1.,.832,.27,(exp(-r*r*180.)+.15*exp(-r*r*13.))*glow);}`,
    }),
  );
  dust.frustumCulled = false;
  scene.add(dust);
  const X = V(1, 0, 0),
    Y = V(0, 1, 0),
    Z = V(0, 0, 1);
  const bell = (t: number, c: number, w: number) =>
      Math.exp(-((t - c) ** 2) / (w * w)),
    rng = (i: number) => (((Math.sin(i * 347.21) * 4129.7) % 1) + 1) % 1;
  const shift = (q: T.Vector3) => M().makeTranslation(...q.toArray());

  dust.onBeforeRender = (renderer) => {
    height.value = renderer.domElement.height;
  };
  const base = V(0.586, 0, 0.37),
    neck = V(0, 1.087, 0.293);
  function draw(time: number, t: number) {
    const phase = time % 10.4;
    const windowed = (a: number, b: number, c: number, d: number) =>
      smooth(a, b, phase) - smooth(c, d, phase);
    // The ears find the sound before the head lifts. The rump stays over the hocks.
    const relax = 1 - smooth(0, 0.332, t) + smooth(3.14, 4.19, t);
    const listen = windowed(0.88, 1.193, 2.25, 2.743) * relax;
    const reach = windowed(3.94, 4.773, 6.146, 6.863) * relax;
    const lower = windowed(3.788, 4.722, 6.18, 6.757) * relax;
    const scent =
      (bell(phase, 4.889, 0.123) +
        0.83 * bell(phase, 5.195, 0.144) +
        bell(phase, 5.874, 0.12)) *
      relax;
    const noseBeat =
      windowed(0.05, 0.192, 0.65, 0.82) +
      windowed(1.6, 1.92, 2.53, 2.73) +
      windowed(3.19, 3.71, 6.25, 6.74) +
      windowed(7.785, 8.013, 8.491, 8.893);
    const twitch =
      noseBeat *
      (0.67 * Math.sin(time * 27) + 0.33 * Math.sin(time * 21)) *
      relax;
    const turn = windowed(7.59, 7.93, 8.81, 9.422) * relax;
    const impact = beats.stomp,
      after = Math.max(0, t - impact);
    // Lift, hold for a breath, then drop the foot with its full weight.
    const raise =
      smooth(beats.lift, beats.poised, t) - slam(t, 0.425, impact);
    const bounce = bump(t, impact, 0.57, 0.74),
      spring = bump(t, 0.6, 0.79, 1.12);
    const awake = smooth(0.17, 0.468, t) - smooth(2.4, 3.4, t);
    const recoil = ring(t, impact, 22, 6.4);
    const earFlick =
      (bell(phase, 0.699, 0.083) -
        0.35 * bell(phase, 0.859, 0.11) +
        0.62 * bell(phase, 2.991, 0.083) +
        0.41 * bell(phase, 3.232, 0.084)) *
      relax;
    const breath =
      0.012 * Math.sin((Math.PI * 12 * time) / 10.4) + 0.003 * twitch;
    const high =
      0.88 +
      breath +
      0.07 * raise -
      0.1 * bounce +
      0.03 * spring +
      0.049 * listen;
    const body = pivot(
      V(0, 0.013, 0),
      M().makeScale(
        1.045 - 0.32 * breath + 0.042 * bounce,
        high,
        1 + 0.01 * raise,
      ),
    );
    body.premultiply(shift(V(-0.064 * raise, 0.024 * raise, 0.034)));
    foldSpine.value = reach;
    const pitchAngle =
      0.117 +
      0.022 * Math.sin((Math.PI * 6 * time) / 10.4) -
      0.164 * listen +
      0.826 * lower +
      0.029 * scent -
      0.14 * raise +
      0.22 * bounce -
      0.148 * spring +
      0.02 * awake +
      0.051 * turn;
    const yawAngle =
      0.085 +
      0.261 * listen -
      0.364 * turn -
      0.148 * lower +
      0.136 * windowed(5.252, 5.814, 6.42, 6.82) * relax +
      0.171 * awake;
    const target = V(
      -0.058 * raise,
      0.96 + (high - 0.88) * 0.92 - 0.348 * reach - 0.014 * scent,
      0.383 + 0.224 * reach - 0.036 * listen,
    );
    const head = shift(target)
      .multiply(rot(Y, yawAngle))
      .multiply(rot(X, pitchAngle))
      .multiply(
        rot(Z, -0.078 * listen + 0.053 * awake - 0.047 * recoil + 0.047 * turn),
      )
      .multiply(shift(neck.clone().negate()));
    const blink = Math.min(
      1,
      (bell(phase, 2.712, 0.062) +
        bell(phase, 6.472, 0.07) +
        bell(phase, 9.353, 0.065)) *
        relax +
        bump(t, 0.47, 0.55, 0.7),
    );
    muzzle.value.set(0, 1.187, 0.837).applyMatrix4(head);
    lids.value = blink;
    const pose = [
      M(),
      body,
      head,
      head.clone().multiply(shift(V(0, 0.009 * twitch, 0.004 * twitch))),
    ];
    for (const s of [-1, 1]) {
      const near = s > 0;
      const eyelid = V(s * 0.29, 1.386, 0.698);
      pose[near ? 4 : 5] = head
        .clone()
        .multiply(
          shift(
            V(-s * 0.018 * blink ** 5, -0.011 * blink, -0.018 * blink ** 5),
          ),
        )
        .multiply(pivot(eyelid, M().makeScale(1, 1 - 0.875 * blink, 1)));
      const scan = windowed(4.63, 5.076, 5.63, 6.04) * relax;
      // Only the flexible upper ear turns. Both root joints stay inside the skull.
      const lay =
        -0.142 +
        0.025 * Math.sin((Math.PI * 6 * time) / 10.4 + s) +
        0.11 * raise -
        0.24 * bounce +
        0.2 * recoil -
        0.684 * lower +
        0.115 * listen +
        (near ? -0.078 * scan : 0.046 * scan);
      const fan = near
        ? -0.221 * earFlick - 0.172 * listen + 0.114 * turn - 0.105 * scan
        : 0.282 * turn +
          0.068 * listen -
          0.14 * bell(phase, 7.416, 0.114) * relax;
      curl(
        s,
        clamp(lay - s * 0.17 * earFlick, -0.93, 0.12),
        fan - s * 0.076 * lower,
        s * 0.087 + fan * 0.617 + (near ? 0.19 * scan : 0),
      );
      pose[near ? 6 : 7] = head;
      const legLift = near ? raise : 0;
      pose[near ? 9 : 10] = shift(
        V(-0.023 * raise, 0.085 * legLift, 0.02 * legLift),
      ).multiply(pivot(V(s * 0.421, 0.241, -0.353), rot(X, -legLift * 0.27)));
      pose[near ? 11 : 12] = pivot(
        V(0.481 * s, 0.118, -0.356),
        rot(X, -0.55 * legLift),
      ).premultiply(shift(V(-0.01 * legLift, 0.075 * legLift, 0.02 * legLift)));
      // Fold at the shoulder, anchored on the planted carpus.
      const wrist = V(0.174 * s, 0.131, 0.502);
      const fold = M().makeScale(1, high - 0.344 * reach, 1);
      fold.elements[6] = 0.082 + 0.143 * reach;
      fold.elements[4] = -0.045 * raise;
      pose[near ? 13 : 14] = pivot(wrist, fold);
      pose[near ? 15 : 16] = M();
    }
    pose[8] = head
      .clone()
      .multiply(
        pivot(
          V(0.685, 1.947, 0.397),
          rot(
            X,
            -pitchAngle + 0.148 * recoil + 0.085 * Math.sin(time * 3.7),
          ).multiply(rot(Z, 0.123 * Math.sin(4.08 * time) + 0.16 * raise)),
        ),
      );
    pose[17] = shift(V(0, -0.027, 0.077)).multiply(
      pivot(
        V(0, 0.44, -0.82),
        rot(
          X,
          0.04 * Math.sin(3.86 * time) +
            0.175 * raise +
            0.213 * recoil +
            0.24 * bell(phase, 8.76, 0.09),
        ),
      ),
    );
    const blossom = smooth(0.53, 1.52, t) - smooth(2.6, 3.75, t);
    const pulse = bell(t, 0.697, 0.203) + 0.38 * blossom;
    light.intensity = 0.84 * pulse;
    light.position.set(0.535, 0.263, 0.64);
    glint.value = pulse;
    fall.value = raise;
    wave.value = t > impact && t < duration ? after : 0;
    clock.value = time;
    for (let i = 18; i < 43; i++) {
      const origin = origins.get(i)!;
      const off = origin.distanceTo(base) * 0.361 + 0.106 * rng(i);
      const u = t - 0.491 - off;
      const grow =
        smooth(0, 0.32, u) *
        (1 - smooth(1.95, 2.62, u)) *
        (1 + 0.26 * bump(u, 0.16, 0.34, 0.5) - 0.07 * bump(u, 0.42, 0.55, 0.72));
      pose[i] = pivot(
        origin,
        rot(Y, 0.476 * Math.sin(time * 3.16 + i) * 0.23)
          .multiply(rot(Z, 0.12 * Math.sin(time * 3.2 + i)))
          .multiply(M().makeScale(Math.sqrt(grow), grow, Math.sqrt(grow))),
      );
      if (grow <= 0.002) pose[i] = M().makeScale(0, 0, 0);
      roots.value[i - 18]!.set(origin.x, -origin.z, grow);
    }

    for (let i = 1; i < pose.length; i++) pose[i]!.toArray(palette, i * 16);
    joints.needsUpdate = true;
    dust.visible = t > 0.49 && t < duration;
    for (let i = 0; i < 114; i++) {
      const d = rng(i + 401);
      const angle = i * 2.39996,
        w = rng(i + 117);
      const r = 0.88 + 0.63 * w;
      const a = V(Math.cos(angle) * r, 0, Math.sin(angle) * r);
      const age = t - 0.508 - 0.283 * a.distanceTo(base) - 0.75 * d;
      const f = clamp(age / (1.36 + 1.18 * w));
      const h = (0.72 + 1.062 * d) * f + 0.08;
      const arc = 0.14 * Math.sin(f * 4 + i) + 0.034 * Math.sin(time * 4 + i);
      const size =
        (0.41 + 0.76 * rng(i + 29)) *
        Math.sin(f * Math.PI) ** 0.62 *
        (0.81 + 0.31 * Math.sin(14 * time + i));
      motes.setXYZ(i, a.x + arc, h, a.z - 0.183 * f);
      alpha.setX(i, size);
    }
    motes.needsUpdate = alpha.needsUpdate = true;
    const frame = smooth(0.02, 1.168, t) - smooth(3.08, 4.19, t);

    return frame;
  }
  draw(0, -10);
  return {
    scene,
    draw,
    dispose() {
      joints.dispose();
      mat.dispose();
      plane.geometry.dispose();
      plane.material.dispose();
      moteGeo.dispose();
      dust.material.dispose();
    },
  };
}
export async function thistleSubject(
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
  function frame(open: number) {
    const az = 0.72,
      el = 0.216;
    const span =
      (3.28 + 0.784 * open) * Math.max(1, (0.92 + 0.14 * open) / camera.aspect);
    const distance = span / 0.517;
    pet.scene.position.set(-0.024, -1.17 + 0.052 * open, -0.076);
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
    exposure: 0.61,
    lights: [
      new T.HemisphereLight(0xc4d5ff, 0x513043, 0.52),
      sun(0xffebcc, 2.34, -4, 6, 4),
      sun(0xaae6ff, 3.75, 3, 3, -4),
      sun(0xffb652, 3.94, -5, 2, -4),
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
      const open = pet.draw(reduced.matches ? 0 : t, age);
      frame(reduced.matches ? 0 : open);
    },
    dispose() {
      pet.dispose();
      shared.dispose();
    },
  };
}

export async function loadThistle(base: string) {
  const shared = await resources(base);
  return {
    dispose: shared.dispose,
    create() {
      const pet = rig(shared, true),
        root = new T.Group();
      root.name = "Thistle";
      // Keep the flower ring centered around the seat.
      pet.scene.rotation.y = -0.57;
      pet.scene.scale.setScalar(0.93);
      root.add(pet.scene);
      const pick = new T.Mesh(
        new T.SphereGeometry(1, 16, 12),
        new T.MeshBasicMaterial({ visible: false }),
      );
      pick.position.set(0, 1.03, 0);
      pick.scale.set(0.87, 1.23, 1.01);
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
