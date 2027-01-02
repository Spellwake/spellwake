import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import { contactTexture, petGeometry, readPetPart } from "./pet-bakes";
import { arc, bump, petActions, ring, slam } from "./pet-motion";
const { duration, beats } = petActions.gilt;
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

// Gilt's Blackwell bake includes the hinge, clasp, handles, jaws and minted coins.
async function resources(base: string) {
  const [model, ground] = await Promise.all([
    readPetPart(base, "gilt", "model", 4476224),
    readPetPart(base, "gilt", "shadow", 512 * 512),
  ]);
  const geometry = petGeometry(model, 56162, 92208),
    contact = contactTexture(ground, 512);
  return {
    geometry,
    contact,
    dispose() {
      geometry.dispose();
      contact.dispose();
    },
  };
}

function rig(shared: Awaited<ReturnType<typeof resources>>, tabletop: boolean) {
  const { geometry, contact } = shared;
  const scene = new T.Group(),
    pose = { value: Array.from({ length: 12 }, M) };
  const teethShown = { value: 0 };
  const light = new T.PointLight(0xff4c1b, 0.0, 1.7);
  if (!tabletop) scene.add(light);
  light.position.set(0, 1.245, 0.606);
  const fall = { value: 0 },
    shadowCenter = { value: V() },
    scoop = { value: 0 },
    reach = { value: 0 },
    tempo = { value: 0 },
    gape = { value: 0 };
  const mat = new T.MeshStandardMaterial({
    metalness: 0.01,
    roughness: 0.58,
    vertexColors: true,
    envMapIntensity: tabletop ? 0.38 : 0.83,
    side: T.DoubleSide,
  });
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, {
      gape,
      reach,
      tempo,
      scoop,
      pose,
      teethShown,
    });
    shader.vertexShader =
      "uniform mat4 pose[12];uniform float reach,tempo,gape,scoop,teethShown;attribute vec3 baked,props; varying vec3 p,B,F;\n" +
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
 if(props.z==9.){
  float f=smoothstep(.18,1.82,p.z);
  float dy=smoothstep(.85,1.79,p.z);
  transformed.z=mix(.18+.222*p.z,p.z,reach)-.115*dy*scoop;
  transformed.x=p.x*mix(.54,1.,reach)+(.058*sin(tempo*5.-3.*f)+.039*sin(tempo*9.+f))*f;
  transformed.y=1.139+(p.y-1.139)*reach+f*(.141*sin(3.14*reach)+.032*sin(tempo*6.+6.*f)+.057*dy)-scoop*.802*smoothstep(1.03,1.78,p.z);
 }
 transformed=(joint*vec4(transformed,1.)).xyz;
 if((props.z==9. && reach<=.021) || ((props.z==7. || props.z==8.) && teethShown<=.05))transformed=vec3(0.);
 `,
        );
    shader.fragmentShader =
      "varying vec3 p,B,F;uniform float gape;\n" +
      noise +
      "\n" +
      shader.fragmentShader
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
 float minted=step(9.5,F.z);
 float imprint=minted*step(.425,F.y);
 float gold=(1.-smoothstep(.33,.392,F.y))*(1.-step(.05,F.x));
 float timber=smoothstep(.52,.54,F.y)*(1.-smoothstep(.60,.625,F.y));
 float grain=noise3(p*193.);
 float fleck=noise3(p*29.);
 vec3 q=vec3(1.2*p.x,9.*p.y,9.*p.z);
 float swirl=noise3(q+noise3(.52*q)*1.52);
 float strand=sin(185.*(p.y+.42*p.z)+18.*swirl+2.*sin(p.x*3.)+2.*noise3(q*2.7));
 float curl=swirl+.063*sin(p.x*8.+p.z);
 float ring=sin(74.*p.y+10.*curl+4.*p.z);
 float scratch=pow(max(0.,1.-abs(strand)),4.);
 float streak=noise3(vec3(7.,118.,81.)*p);
 float patina=(1.-minted)*smoothstep(.62,.86,.36*noise3(p*7.)+.38*fleck+.26*grain);
 diffuseColor.rgb*=.78+.21*fleck+.18*grain;
 diffuseColor.rgb*=mix(1.,.53+.61*swirl+.33*streak-.29*scratch+.17*ring,timber);
 diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.018,.142,.111),gold*patina*.53);
 roughnessFactor=clamp(F.y+mix(.188,.048,minted)*(grain-.44)+.16*patina,.14,.94);`,
        )
        .replace(
          "#include <metalnessmap_fragment>",
          `#include <metalnessmap_fragment>
 metalnessFactor+=.76*gold;`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
 float h=.00042*grain+.00086*fleck+.0018*(streak-.42*scratch)*timber+.00022*noise3(p*251.);
 h*=1.-.79*minted;
 vec3 d1=dFdx(vViewPosition),d2=dFdy(vViewPosition);
 vec3 u=cross(d2,normal),v=cross(normal,d1);
 float det=dot(d1,u);
 normal=normalize(normal+sign(det)*(dFdx(h)*u+dFdy(h)*v)/max(1e-7,abs(det)));`,
        )
        .replace(
          "#include <opaque_fragment>",
          `
 float moving=max(step(6.5,F.z),step(2.5,F.z)*(1.-step(4.5,F.z)));
 float visibility=mix(smoothstep(.06,1.,B.x),1.,(.37*gape+.23)*moving+.33*gape*float(F.z<2.1)*smoothstep(.8,1.,p.y)*(1.-smoothstep(1.025,1.168,p.y)));
 outgoingLight*=mix(.136,1.,visibility)*(.8+.44*B.z+.04*fleck);
 outgoingLight*=1.-.46*imprint;
 outgoingLight+=vec3(.013,.67,.72)*F.x*(1.+gape);
 if(F.x>.01){
   float edge=1.-abs(dot(normal,normalize(vViewPosition)));
   outgoingLight+=vec3(.021,.75,.53)*F.x*(.5+3.*edge*edge);
 }
 outgoingLight+=vec3(.13,.055,.013)*gold*pow(1.-abs(dot(normal,normalize(vViewPosition))),3.)*visibility;
 #include <opaque_fragment>`,
        );
  };

  const mesh = new T.Mesh(geometry, mat);
  mesh.frustumCulled = false;
  scene.add(mesh);
  const plane = new T.Mesh(
    new T.PlaneGeometry(5, 5),
    new T.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      uniforms: { contact: { value: contact }, fall, shadowCenter },
      vertexShader: `varying vec2 p;void main(){p=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `uniform sampler2D contact;uniform float fall;uniform vec3 shadowCenter;varying vec2 p;void main(){
 float r=length(p-vec2(0.,.28));
 float density=texture2D(contact,p/5.+.5).r;
 float residual=1.-smoothstep(.155,.265,length(p-vec2(.36,-1.573)));
 density=mix(density,.052,residual*fall);
 float e=length(p-shadowCenter.xz*vec2(1.,-1.));
 density+=.39*exp(-e*e/(.025+.19*shadowCenter.y))*fall/(1.+4.*shadowCenter.y);
 gl_FragColor=vec4(.01,.013,.019,clamp(1.45*density,0.,.88)*(1.-smoothstep(2.1,2.49,r)));
 }`,
    }),
  );
  plane.rotation.x = -Math.PI / 2;
  scene.add(plane);
  const X = V(1, 0, 0),
    Y = V(0, 1, 0),
    Z = V(0, 0, 1);
  const shift = (x = 0, y = 0, z = 0) => M().makeTranslation(x, y, z);
  const hinge = V(0, 1.074, -0.804);
  function draw(time: number, t: number) {
    // Keep the idle peep and lick out of the snap, then settle back into the loop.
    const phase = time % 8.8;
    const peep = smooth(1.01, 1.68, phase) - smooth(2.28, 2.72, phase);
    const lick = smooth(4.04, 4.76, phase) - smooth(6.37, 6.99, phase);
    const taste = smooth(4.73, 5.32, phase) - smooth(5.97, 6.53, phase);
    const waking = t >= 0 ? 1 - smooth(0, 0.132, t) + smooth(2.05, duration, t) : 1;
    // The lid gathers speed until the jaws meet, so the chomp lands on one frame.
    const open = smooth(0.1, 0.36, t) - slam(t, 0.85, beats.chomp);
    const steal = smooth(0.255, 0.552, t) - smooth(0.655, 0.934, t);
    const recoil = ring(t, beats.chomp, 36, 10);
    // A pleased shimmy once the coin is safely down.
    const shimmy = Math.sin((t - 2.08) * 27) * bump(t, 2.08, 2.26, 2.56);
    const squish =
      -0.098 * bump(t, 0, beats.crouch, 0.21) +
      0.062 * bump(t, 0.15, 0.27, 0.43) -
      0.055 * bump(t, 0.42, 0.49, 0.66) -
      0.1 * bump(t, beats.chomp, 1.05, 1.2) +
      0.068 * recoil;
    const hop =
      0.115 * arc(t, 0.16, 0.43) + 0.05 * arc(t, beats.chomp + 0.04, 1.2);
    // Rock on a bottom corner. The far edge lifts and nothing dips into the mat.
    const tilt = -0.017 * open + 0.042 * recoil + 0.026 * shimmy;
    const body = shift(
      0.019 * ring(t, beats.chomp, 32, 6),
      hop + 1.27 * Math.abs(Math.sin(tilt)),
      0,
    )
      .multiply(rot(Y, 0.024 * peep * waking + 0.055 * open + 0.085 * recoil))
      .multiply(rot(Z, tilt))
      .multiply(
        M().makeScale(1 - squish * 0.49, 1 + squish, 1 - squish * 0.49),
      );
    const idle =
      0.0008 + 0.135 * peep + (0.389 + 0.018 * Math.sin(time * 5)) * lick;
    const angle =
      idle * waking +
      (0.671 + 0.17 * bump(t, 0.28, beats.gape, 0.58)) * open +
      0.073 * Math.abs(recoil);
    const lid = body.clone().multiply(pivot(hinge, rot(X, -angle)));
    const swing =
      // The clasp trails the lid and claps down just after it.
      0.783 *
        Math.max(
          smooth(0.02, 0.38, idle * waking),
          smooth(0.13, 0.4, t) - slam(t, 0.93, 1.062),
        ) +
      0.09 * bump(t, 0.3, 0.41, 0.56) +
      0.2 * Math.abs(ring(t, 1.062, 30, 11));
    const catchPlate = lid
      .clone()
      .multiply(pivot(V(0, 1.162, 0.887), rot(X, -swing)));
    const bail = catchPlate
      .clone()
      .multiply(
        pivot(V(0, 0.815, 0.968), rot(X, -0.18 * angle - 0.68 * recoil)),
      );
    const teeth = smooth(0.015, 0.117, angle);
    const lower = body
      .clone()
      .multiply(pivot(V(0, 1.04, 0), M().makeScale(1, teeth + 0.002, 1)));
    const upper = lid
      .clone()
      .multiply(pivot(V(0, 1.077, 0), M().makeScale(1, teeth + 0.002, 1)));
    // The tongue collects the front coin, which spins and lands in its original spot.
    const coin = V(0.36, 0.043, 1.573),
      pick = smooth(0.542, 0.676, t) - smooth(1.027, 1.615, t);
    const flip = clamp((t - beats.lick) / (beats.coin - beats.lick));
    // It hops, then rolls round its rim faster and flatter until it lies still.
    const rim =
      0.25 * smooth(beats.coin, 1.73, t) * (1 - smooth(1.7, beats.coinRest, t));
    const roll = 18 * Math.max(0, t - beats.coin) ** 1.5 * 2.1;
    const coinPose = shift(
      -0.112 * pick,
      1.02 * pick +
        Math.sin(flip * Math.PI) * 0.843 +
        0.11 * arc(t, beats.coin, beats.coinHop) +
        0.02 * arc(t, beats.coinHop, 1.87) +
        0.17 * Math.sin(rim),
      0.16 * pick - 0.357 * Math.sin(flip * Math.PI),
    )
      .multiply(pivot(coin, rot(X, flip * Math.PI * 4)))
      .multiply(pivot(coin, rot(Z, flip * Math.PI * 2)))
      .multiply(
        pivot(
          coin,
          rot(Y, roll).multiply(rot(X, rim)).multiply(rot(Y, -roll)),
        ),
      );
    reach.value = 0.835 * taste * waking + steal;
    scoop.value = smooth(0.379, 0.536, t) - smooth(0.541, 0.661, t);
    tempo.value = time;
    gape.value = smooth(0.018, 0.42, angle);
    light.intensity = (0.171 + 0.259 * open) * gape.value;
    shadowCenter.value.copy(coin).applyMatrix4(coinPose);
    fall.value = smooth(0.048, 0.2, shadowCenter.value.y);
    const handle = body
      .clone()
      .multiply(
        pivot(
          V(1.28, 0.705, 0),
          rot(Z, 0.44 * open + 0.71 * recoil + 0.2 * shimmy + 0.032 * peep * waking),
        ),
      );
    const farHandle = body
      .clone()
      .multiply(pivot(V(-1.28, 0.705, 0), rot(Z, -0.26 * open - 0.6 * recoil + 0.2 * shimmy)));

    teethShown.value = teeth;
    // Pose IDs match the approved mesh. Coin stack and body stay separate during the lunge.
    pose.value = [
      pose.value[0]!,
      body,
      lid,
      catchPlate,
      bail,
      handle,
      farHandle,
      lower,
      upper,
      body,
      pose.value[10]!,
      coinPose,
    ];
    return smooth(0.02, 0.475, t) - smooth(1.06, 1.89, t);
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
    },
  };
}
export async function giltSubject(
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
    const az = 0.486,
      el = 0.313;
    const span = (3.792 + 0.341 * open) * Math.max(1, 1.088 / camera.aspect);
    const distance = span / 0.517;
    pet.scene.position.set(0.026, -0.893 - 0.133 * open, -0.177);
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
    exposure: 0.87,
    lights: [
      new T.HemisphereLight(0xc4d5ff, 0xb7816b, 1.13),
      sun(0xffefdc, 2.57, -4, 6, 4),
      sun(0xfff2dd, 1.57, 4, 1, 5),
      sun(0x9cdcff, 4.92, 3, 3, -4),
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
      const open = pet.draw(reduced.matches ? 0 : t, age);
      frame(reduced.matches ? 0 : open);
    },
    dispose() {
      pet.dispose();
      shared.dispose();
    },
  };
}

export async function loadGilt(base: string) {
  const shared = await resources(base);
  return {
    dispose: shared.dispose,
    create() {
      const pet = rig(shared, true),
        root = new T.Group();
      root.name = "Gilt";
      // Aim the tongue and loose coin into the playmat.
      pet.scene.rotation.y = -0.41;
      pet.scene.position.x = -0.21;
      root.add(pet.scene);
      const pick = new T.Mesh(
        new T.SphereGeometry(1, 16, 12),
        new T.MeshBasicMaterial({ visible: false }),
      );
      pick.position.set(-0.21, 1.02, 0);
      pick.scale.set(1.54, 1.13, 1.15);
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
