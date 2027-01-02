import * as T from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import { bump, petActions } from "./pet-motion";

export const WICK_ID = "e0000007-0001-4000-8000-000000000001";
const { duration: FLARE_SECONDS, beats } = petActions.wick;
const smooth = (a: number, b: number, x: number) =>
  T.MathUtils.smoothstep(x, a, b);
const bell = (x: number) => Math.exp(-x * x);

let pending: Promise<Uint8Array> | undefined;
/** Only an allowlisted companion ever reaches this loader. Share the bake between seats. */
export function loadWick(base: string): Promise<Uint8Array> {
  pending ??= fetch(base.replace(/\/$/, "") + "/cosmetics/pets/wick/flow.bin")
    .then(async (response) => {
      if (!response.ok) throw new Error("Wick volume unavailable");
      const bytes = new Uint8Array(await response.arrayBuffer());
      if (bytes.length !== 96 ** 3 * 4) throw new Error("Invalid Wick volume");
      return bytes;
    })
    .catch((error: unknown) => {
      pending = undefined;
      throw error;
    });
  return pending;
}

export function wickVolume(data: Uint8Array) {
  const volume = new T.Data3DTexture(data, 96, 96, 96);
  volume.format = T.RGBAFormat;
  volume.wrapS = volume.wrapT = volume.wrapR = T.RepeatWrapping;
  volume.magFilter = volume.minFilter = T.LinearFilter;
  volume.needsUpdate = true;
  return volume;
}

export function createWick(volume: T.Data3DTexture, tabletop: boolean) {
  const u = {
    gas: { value: volume },
    phase: { value: 0 },
    power: { value: 0 },
    rush: { value: 0 },
    gaze: { value: new T.Vector3() },
    crest: { value: 1 },
    spark: { value: 0 },
  };
  const root = new T.Group();
  root.name = "Wick";
  // The store pose hangs the brass socket below zero. Stand it on the mat.
  const stand = tabletop ? 0.38 : 0;
  // Keep hit testing tied to the flame, independent of the march bounds.
  const pick = new T.Mesh(
    new T.SphereGeometry(1, 24, 20),
    new T.MeshBasicMaterial({ visible: false }),
  );
  root.add(pick);
  const mat = new T.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    side: T.FrontSide,
    toneMapped: false,
    uniforms: u,
    vertexShader: `
    varying vec3 localPoint, eye;
    void main(){
      vec3 origin=vec3(0.,2.598,0.);
      localPoint=position+origin;
      eye=(inverse(modelMatrix)*vec4(cameraPosition,1.)).xyz+origin;
      gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);
    }`,
    fragmentShader: `
    varying vec3 localPoint, eye;
    uniform highp sampler3D gas;
    uniform float phase,power,rush,crest,spark;
    uniform vec3 gaze;
    const float tau=6.283185307;
    float sat(float x){return clamp(x,0.,1.);}

    float band(float x){return exp(-x*x);}

    vec4 air(vec3 uv){return (texture(gas,uv)-.5)*2.;}
    // Eye glints embedded at a fixed depth, with visibility falling off on the sides.
    vec3 coal(vec3 ro,vec3 rd,float side){
      float x=side*.196+gaze.x;
      vec3 c=vec3(x,.844+gaze.y,.536-.42*x*x);
      vec3 a=ro-c;
      vec3 d=a-rd*dot(a,rd);
      float r=length(d*vec3(1.,.454/max(.07,gaze.z),1.));
      float front=smoothstep(-.1,.49,dot(-rd,normalize(vec3(x,.08,1.))));
      return front*(vec3(1.28,1.23,1.06)*(1.-smoothstep(.026,.039,r))+
          vec3(.34,.367,.087)*band(r/.062)+vec3(.038,.103,.017)*band(length(d)/.123));
    }
    void main(){
      vec3 rd=normalize(localPoint-eye);
      vec3 ro=localPoint-vec3(0.,.125,0.);
      // Intersect the fire's moving bounds before sampling.
      vec3 lo=vec3(-1.53,.0,-1.27),hi=vec3(1.53,3.16*(crest+.435*power),1.27);
      vec3 r0=(lo-ro)/rd,r1=(hi-ro)/rd;
      vec3 nearT=min(r0,r1),farT=max(r0,r1);
      float start=max(0.,max(nearT.x,max(nearT.y,nearT.z)));
      float end=min(farT.x,min(farT.y,farT.z));
      if(start>=end)discard;
      // Bound each ray by a tapered column and sub-sample the narrow flame sheets.
      float closest=-dot(ro.xz,rd.xz)/max(.0001,dot(rd.xz,rd.xz));
      float height=(ro.y+rd.y*closest)/(crest+.435*power);
      float width=mix(1.23,.91,smoothstep(1.12,2.5,height));
      float side=length(ro.xz+closest*rd.xz);
      float margin=1.43-.41*smoothstep(1.42,2.95,height)*(1.-smoothstep(.31,.78,-rd.y));
      if(side>margin)discard;
      float falloff=1.-smoothstep(margin-.105,margin,side);
      float pad=min(width,sqrt(max(.0,1.47*1.47-side*side)))/max(.55,length(rd.xz));
      if(abs(rd.y)>.8){closest=.5*(start+end);pad=end-start;}
      start=max(start,closest-pad);
      end=min(end,closest+pad);
      if(end<=start)discard;
      int steps=${tabletop ? "32" : "72"};
      float stepSize=(end-start)/float(steps);
      float shift=fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(0.06711056,0.00583715))));
      vec3 p=ro+rd*(start+stepSize*shift);
      float t=phase*tau;
      vec3 radiance=vec3(0.);
      float trans=1.;
      for(int j=0;j<steps;j++,p+=rd*stepSize){
        float y=p.y;
        float h=y/(crest+power*.435);
        if(h>3.16||y<0.)continue;
        if(length(p.xz)>1.44)continue;
        float low=smoothstep(.02,.61,y);
        float high=smoothstep(.81,2.84,h);
        float up=smoothstep(.0,.82,y);
        float top=smoothstep(1.18,2.61,h);
        float origin=pow(sat(y/.64),.633);
        float tail=1.-smoothstep(2.53,3.16,h);
        // A narrow stem feeds a broad base. Higher layers trail the draft.
        vec2 center=vec2(.046*sin(3.*t-2.*h)+.022,.04*cos(2.*t-3.1*h))*up;
        center+=high*vec2(.213*sin(3.7*h-4.*t)+.159*sin(2.21*h-3.*t),
                           .133*sin(3.14*h-4.*t));
        vec2 r=p.xz-center;
        r.y*=1.12;
        if(length(r)>1.47-.46*top)continue;
        vec3 uv=vec3(p.x*.368+.29,h*.144-2.*phase-rush+.3,p.z*.368+.51);
        uv.xz+=vec2(.019*sin(5.*t-4.3*h),.022*cos(4.*t-4.61*h));
        vec4 field=air(uv);
        vec4 detail=air(uv*vec3(1.78,2.,1.78)+vec3(.21,.51,.37)+.047*field.gbr);
        float f=field.r*.6+field.a*.4;
        float chaos=.043+.174*smoothstep(.24,1.69,h)+.098*high;
        vec2 pos=r+chaos*(.83*field.gb+.25*detail.gb);
        float d=length(pos);
        float fuel=f*.69+detail.r*.31;
        float pinch=.05*sin(6.12*h-8.*t)+.038*cos(8.31*h-11.*t);
        float rad=(.727+.072*power)*origin*(1.-.262*smoothstep(.61,1.38,h))
                 -.452*smoothstep(1.05,2.86,h)-.253*smoothstep(2.42,3.52,h);
        rad+=low*(pinch+fuel*(.123+.256*high));
        float skin=rad-d;
        // Strands of burning gas peel away around the lower plume.
        vec2 wing=vec2(abs(pos.x),pos.y);
        float draft=.66+.105*sin(4.84*h-6.*t+sign(pos.x)*1.7);
        float tongues=.157-length(vec2(wing.x-draft*smoothstep(.01,.696,y),wing.y*.81))
              +.228*fuel-.25*smoothstep(.81,1.87,h)-.47*smoothstep(1.52,2.36,h)
              -.51*(1.-smoothstep(.08,.75,y));
        float s=max(skin,tongues);
        float fade=falloff*tail*smoothstep(.0,.137,y)*(1.-smoothstep(1.13,1.43,length(p.xz)));
        float base=band((y-.161)/.187)*band(length(p.xz)/.298);
        float edge=band(s/${tabletop ? ".043" : ".040"});
        float ribbon=band((s-.012)/.025);
        float fire=smoothstep(-.033,.129,s);
        float rootHeat=1.-smoothstep(.119,.727,y+.121*field.a);
        float heart=band((y-.81)/.39)*band(length(r)/.56);
        float front=band((y-.86-gaze.y)/.35)*band((r.x-gaze.x)/.54)*smoothstep(.09,.57,p.z);
        float lift=low*(.39+.61*high);
        float hot=sat(.18+fuel*.91+.72*rootHeat+.139*power+.11*spark+.122*edge+.149*field.a-.171*high);
        // Emission is concentrated on folded reaction fronts.
        vec3 flame=mix(vec3(.002,.51,.236),vec3(.028,1.68,.289),smoothstep(.06,.48,hot));
        flame=mix(flame,vec3(1.069,2.37,.193),smoothstep(.52,.989,hot));
        vec3 light=flame*(.27*fire*(.8+fuel)+3.65*edge+1.83*ribbon)*(.75+lift);
        // Secondary reaction layer, visible through the thin outer sheets.
        float seams=band((skin-.11-.094*field.a)/.039);
        float inner=seams*smoothstep(-.32,.65,fuel+.27*power+.28*field.g)*low;
        light+=vec3(3.1,3.74,.282)*inner*(1.-.58*high);
        light+=vec3(.005,.146,.061)*band((s+.033)/.102);
        light+=vec3(.018,.051,.006)*fire;
        light+=vec3(.79,1.32,.035)*rootHeat*fire*1.79;
        light*=1.-.864*front;
        light*=1.-.72*heart;
        light+=vec3(9.8,12.4,6.5)*base;
        float opacity=(fire*2.56+edge*1.27+2.74*heart+1.67*front*fire+base*3.)*fade;
        radiance+=trans*light*fade*stepSize*1.81;
        trans*=exp(-opacity*stepSize);
        if(trans<.012)break;
      }
      vec3 shine=coal(ro,rd,-1.)+coal(ro,rd,1.);
      radiance+=vec3(.002,.125,.069)*(1.-trans);
      vec3 color=1.-exp(-radiance);
      color=pow(color,vec3(1.11,1.24,.94))+shine;
      float alpha=max(1.-trans,max(color.r,max(color.g,color.b)));
      if(alpha<.001)discard;
      gl_FragColor=vec4(color/clamp(alpha,.0001,1.),min(alpha,1.));
    }`,
  });
  const fire = new T.Mesh(new T.BoxGeometry(3.2, 5.06, 2.66), mat);
  fire.position.y = 2.598 + stand;
  fire.renderOrder = 2;
  fire.raycast = () => {};
  root.add(fire);
  function pose(
    t: number,
    a: number,
    lx: number,
    ly: number,
    reduced: boolean,
    lift: number,
  ) {
    const q = (t * Math.PI) / 4;
    const rush =
      smooth(0, 0.129, a) * (1 - smooth(0.86, 2.48, a)) * (reduced ? 0.065 : 1);
    // Duck into the bowl, catch, overshoot, then gutter twice on the way home.
    const duck = bump(a, 0, beats.duck, beats.catch);
    const burn =
      (smooth(beats.duck, 0.31, a) * (1 - smooth(beats.fade, 2.3, a)) +
        0.16 * bump(a, 0.2, beats.crest, 0.66) +
        0.07 * Math.sin(a * 17) * bump(a, 0.4, 0.8, 1.7) -
        0.34 * duck -
        0.13 * bump(a, 1.84, beats.gutter, 2.46)) *
      (reduced ? 0.065 : 1);
    const flash = bump(a, beats.duck, beats.catch, 0.46) * (reduced ? 0 : 1);
    const awake =
      smooth(0, 0.1, a) * (1 - smooth(1.5, 2.4, a)) * (reduced ? 0 : 1);
    const beat =
      0.041 * Math.sin(q * 5) +
      0.032 * Math.sin(q * 11) +
      0.019 * Math.sin(q * 16);
    const sec = t % 8;
    const glance =
      smooth(1.61, 1.87, sec) -
      smooth(2.49, 2.97, sec) -
      0.73 * (smooth(5.23, 5.43, sec) - smooth(6.33, 6.71, sec));
    u.phase.value = sec / 8;
    u.power.value = burn;
    // One whole turn of the tiling field, quickest as the flame catches.
    const spent = T.MathUtils.clamp(a / FLARE_SECONDS, 0, 1);
    u.rush.value = reduced ? 0 : 1 - (1 - spent) ** 4 * (1 + 4 * spent);
    u.spark.value = flash;
    u.crest.value = 1 + beat - 0.056 * burn - 0.11 * duck * (reduced ? 0 : 1);
    u.gaze.value.set(
      0.134 * glance + 0.048 * Math.sin(2 * q) + 0.074 * lx,
      0.023 * Math.cos(q * 3) +
        0.023 * glance -
        0.022 * ly +
        0.13 * lift +
        0.044 * burn -
        0.05 * duck,
      // Eyes squeeze on the duck and go wide as the fire jumps.
      1 -
        0.94 *
          Math.max(bell((sec - 3.013) / 0.079), bell((sec - 6.336) / 0.098)) *
          (1 - awake) -
        0.72 * duck +
        0.5 * bump(a, 0.17, 0.3, 1.2),
    );
    const reach = Math.max(0, burn);
    pick.scale.set(1.01, 1.54 + 0.61 * reach, 0.834);
    pick.position.y = 1.57 + 0.59 * reach + stand;
    return { heat: 0.918 + beat * 1.68 + 0.543 * rush + 0.36 * flash, burn };
  }
  const foot = buildHearth();
  foot.position.y = stand;
  root.add(foot);
  const sparks = sparkCloud(tabletop);
  sparks.position.y = stand;
  root.add(sparks);
  let flashed = -10;
  function flare(now: number) {
    if (now - flashed >= FLARE_SECONDS) flashed = now;
  }
  function tick(now: number, reduced: boolean, x = 0, y = 0, offset = 0) {
    const age = now - flashed;
    const t = reduced ? 0 : now + offset;
    const { burn, heat } = pose(t, age, x, y, reduced, tabletop ? 0.45 : 0);
    sparks.material.uniforms["time"]!.value = t;
    sparks.material.uniforms["power"]!.value = burn;
    foot.material.emissiveIntensity = heat;
    return !reduced || age < FLARE_SECONDS;
  }
  function isFlaring(now: number) {
    return flashed >= 0 && now - flashed < FLARE_SECONDS;
  }
  tick(0, true);
  return {
    root,
    pick,
    tick,
    flare,
    isFlaring,
    dispose() {
      root.removeFromParent();
      for (const obj of [foot, fire, pick, sparks]) {
        obj.geometry.dispose();
        obj.material.dispose();
      }
    },
  };
}
// Lathed brass socket, dark channels, wax and a charred wick in one draw.
function buildHearth() {
  const profile = [
    [0.001, -0.38],
    [0.52, -0.38],
    [0.58, -0.354],
    [0.58, -0.316],
    [0.55, -0.3],
    [0.46, -0.26],
    [0.464, -0.202],
    [0.63, -0.119],
    [0.655, -0.096],
    [0.66, -0.056],
    [0.678, -0.041],
    [0.674, -0.017],
    [0.644, -0.006],
    [0.59, -0.031],
    [0.43, -0.039],
    [0.42, 0.036],
    [0.384, 0.048],
    [0.284, 0.014],
    [0.025, 0.012],
    [0.018, 0.156],
    [0.001, 0.163],
  ] as const;
  const geo = new T.LatheGeometry(
    profile.map(([x, y]) => new T.Vector2(x, y)),
    48,
  );
  const colors = [];
  for (let i = 0; i < geo.attributes["position"]!.count; i++) {
    const k = i % profile.length;
    const tint =
      k >= 18
        ? 0x352014
        : k >= 14
          ? 0xc9c48e
          : [4, 5, 7, 8, 13].includes(k)
            ? 0x16262a
            : 0xcf8b38;
    colors.push(...new T.Color(tint).toArray());
  }
  geo.setAttribute("color", new T.Float32BufferAttribute(colors, 3));
  return new T.Mesh(
    geo,
    new T.MeshStandardMaterial({
      vertexColors: true,
      roughness: 0.3,
      metalness: 0.62,
      emissive: 0x14270d,
    }),
  );
}

function sparkCloud(tabletop: boolean) {
  const geo = new T.BufferGeometry();
  const points = [];
  for (let i = 0; i < 72; i++)
    points.push((i * 0.618034) % 1, (i * 0.4723) % 1, (i * 0.2731) % 1);
  geo.setAttribute("position", new T.Float32BufferAttribute(points, 3));
  const mat = new T.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    blending: T.AdditiveBlending,
    uniforms: { time: { value: 0 }, power: { value: 0 } },
    vertexShader: `
      uniform float time,power;
      varying float light;
      void main(){
        float u=fract(position.x+time*(position.z<.45?.625:.875));
        float theta=position.y*6.283185+.711*u;
        float r=(.21+1.1*position.z)*(.73+.38*sin(u*2.81));
        vec3 p=vec3(r*sin(theta)+.12*cos(7.*u+theta),.25+u*(2.32+position.y+power),r*cos(theta)*.79);
        gl_Position=projectionMatrix*modelViewMatrix*vec4(p,1.);
        light=pow(max(0.,sin(u*3.14159)),1.7)*(.46+.54*position.z);
        gl_PointSize=${tabletop ? "(.54+.61*light)" : "(1.8+3.4*light)"}*(1.+.53*power);
      }`,
    fragmentShader: `
      varying float light;
      void main(){
        float r=length(gl_PointCoord-.5);
        gl_FragColor=vec4(.8,1.,.4,light*exp(-r*r*20.));
      }`,
  });
  const pointsMesh = new T.Points(geo, mat);
  pointsMesh.frustumCulled = false;
  pointsMesh.renderOrder = 3;
  return pointsMesh;
}

export async function wickSubject(
  base: string,
  trigger: { current: number },
  preview: boolean,
): Promise<Model3DSubject> {
  const volume = wickVolume(await loadWick(base));
  const wick = createWick(volume, false);
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let last = trigger.current;
  return {
    object: wick.root,
    configureCamera(camera, width, height) {
      const span = Math.max(preview ? 5.6 : 4.14, (3.52 * height) / width);
      camera.fov = T.MathUtils.radToDeg(2 * Math.atan(span / 19.2));
      camera.aspect = width / height;
      const center = preview ? 1.97 : 1.36;
      camera.position.set(0.8, center + 1.26, 9.48);
      camera.lookAt(0, center, 0);
      camera.updateProjectionMatrix();
    },
    update(t, pointer) {
      if (last !== trigger.current) {
        last = trigger.current;
        wick.flare(t);
      }
      wick.tick(t, reduced.matches, pointer.x, pointer.y);
    },
    dispose() {
      wick.dispose();
      volume.dispose();
    },
  };
}
