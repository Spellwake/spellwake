import * as THREE from "three";
import type {
  CardWearProfile,
  CardWearTierSpec,
  SleeveWearProfile,
  SleeveWearTierSpec,
} from "./wear-effects";

export type WearStock = "paper" | "film";

export function wearMapUrl(stock: WearStock): string {
  const base =
    (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";
  return `${base}cosmetics/wear/${stock}.webp`;
}

/** First encoded row is v=0. These are linear measurements, including the RGB in dark pixels. */
export function configureWearMap(texture: THREE.Texture): THREE.Texture {
  texture.flipY = false;
  texture.colorSpace = THREE.NoColorSpace;
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.anisotropy = 4;
  texture.needsUpdate = true;
  return texture;
}

// Paper channels encode erosion, exposed fibers and cuts. Film channels
// encode scratch coverage, buffing haze and local stress at the seams.
const paper = /* glsl */ `
// Rounded signed distance in units of the card width. High pressure at the tips.
vec2 pos=(coord-.5)*vec2(1.,1.396);
vec2 gap=vec2(.5,.698)-abs(pos);
float rad=.048;
vec2 q=rad-gap;
float edge=rad-length(max(q,0.))-min(max(q.x,q.y),0.);
float corner=1.-smoothstep(.028,.18,length(gap));
float shoulder=1.-smoothstep(.012,.24,edge);
float pressure=.52+.54*grain.r+.54*corner+.29*macro.r;
float fiber=grain.g-.49;
float chip=(grain.r-.5)*1.72+fiber*.8+(macro.r-.5)*1.13;
float depth=(.00049+.012*level*level)*pressure;
float rag=depth*(.14+chip+.91*corner+.32*level);
float width=max(fwidth(edge)*.58,.00034);
float raw=smoothstep(-width,width,rag-edge)*smoothstep(.14,.43,level)*smoothstep(-.44,.29,chip+.3*corner+.32*level);
float bruised=(1.-smoothstep(rag,rag+.003+.016*level,edge))*level;
float fleck=smoothstep(.655,.965,grain.g*.47+grain.r*.3+macro.r*.23+.14*grain.b);
float sand=(1.-smoothstep(0.,.105*level+.024,edge))*fleck*level;
float chalk=0.;float valley=0.;float creaseHeight=0.;
for(int i=0;i<2;i++){
 vec4 line=fold[i];
 vec2 uv=coord-line.xy;
 float ca=cos(line.z),sa=sin(line.z);
 float d=uv.y*ca-uv.x*sa;
 float s=abs(dot(uv,vec2(ca,sa)))/line.w;
 float taper=1.-smoothstep(.43,1.,s);
 float strength=(i==0?bend:smoothstep(.24,1.,bend))*taper;
 float ragged=d+.0026*fiber+.0042*(grain.r-.49)+.006*(macro.g-.49);
 float thin=.00035+strength*.0035*(.14+grain.r+fiber);
 float fracture=1.-smoothstep(max(thin-width*.45,0.),thin+width,abs(ragged));
 float intact=smoothstep(.62-.42*bend,.8-.28*bend,grain.g*.60+.40*macro.r+.28*grain.b);
 float branch=abs(ragged-.009*sin(11.*s+line.z)*s);
 float vein=1.-smoothstep(0.,width+.00082,branch);
 chalk+=(fracture+.41*vein*strength)*strength*(.26+.74*intact);
 float groove=exp(-abs(ragged)*245.);
 valley+=strength*groove;
 creaseHeight+=strength*(.0018*exp(-abs(d)*74.)-.0017*groove);
}
// Flattened stock catches light on the shoulders of a true corner fold.
float diag=dot(.5-(coord-.5)*cornerSign,vec2(.81,1.12))-.154;
float dog=bend*exp(-abs(diag+.002*chip)*140.);
float splits=dog*smoothstep(.38,.84,grain.g+.22*grain.r);
float scuff=grain.b*(.03+.32*level*level)*(.26+shoulder);
float rub=smoothstep(.40,.93,macro.r+.34*grain.r)*shoulder*level;
float distress=clamp(raw*(.89+.38*fiber)+sand*.91+scuff+1.18*chalk+.74*splits,0.,1.);
vec3 core=mix(vec3(.77,.725,.635),vec3(.42,.285,.149),clamp(level*level*(.16+.34*macro.r+.49*grain.r),0.,1.));
core*=.96+.61*fiber+.14*grain.b;
float luma=dot(diffuseColor.rgb,vec3(.26,.65,.09));
vec3 ink=mix(diffuseColor.rgb,vec3(luma)*vec3(1.08,1.,.81),level*(.037+.3*rub));
ink*=mix(vec3(1.),vec3(.83,.65,.45),level*(.07+.41*bruised+.23*rub));
ink*=1.-.42*valley-.24*dog;
ink+=vec3(.078,.064,.044)*(rub*.61+bruised*.20+grain.b*.12*level);
diffuseColor.rgb=mix(ink,core,distress);
reliefOut=creaseHeight+.0013*dog+.00052*fiber*(.17+bruised+distress)-.00059*distress-.00033*scuff;
matteOut=clamp(.11*level+.28*rub+.8*distress+.33*valley+.16*bruised,0.,1.);
`;
const film = /* glsl */ `
vec2 gap=(.5-abs(coord-.5))*vec2(1.,1.396);
float rad=.03172;
vec2 q=rad-gap;
float edge=rad-length(max(q,0.))-min(max(q.x,q.y),0.);
float reach=1.-smoothstep(.012,.23,edge);
float corner=1.-smoothstep(.025,.155,length(gap));
float seam=min(min(coord.x,1.-coord.x),1.396*coord.y);
float aa=max(.00043,fwidth(seam)*.6);
float weld=1.-smoothstep(.0015,.022,seam);
float bead=1.-smoothstep(.0002,.001+aa,abs(seam-.009));
float lip=1.-smoothstep(.0,.008,1.-coord.y);
float stress=0.;
for(int i=0;i<4;i++){
 vec4 h=fold[i];
 vec2 tip=(.5-(coord-.5)*h.xy)*vec2(1.,1.396);
 float axis=dot(tip,vec2(1.,1.13))-.069;
 float activeBend=smoothstep(h.z,1.,bend)*h.w;
 stress+=activeBend*(.79*exp(-abs(axis)*151.)+.29*exp(-abs(axis-.012)*305.));
}
float dx=split.x>0.?1.-coord.x:coord.x;
float rip=split.y-dx*split.z-(1.-coord.y)*(2.-split.z)*.82
 -sin(coord.x*38.+coord.y*29.+split.w)*.013-cos(coord.x*71.-coord.y*53.+split.w*.7)*.007;
rip+=.006*(grain.b-.48)+.009*(macro.b-.46);
float torn=smoothstep(.92,.997,bend);
if(torn>.5&&rip>.0)discard;
float fray=exp(-abs(rip)*131.)*torn;
float white=clamp((weld*.59+lip*.60+corner*.68)*smoothstep(.30,.91,grain.b+.29*macro.g)*level+bead*(.06+.42*grain.b)*bend+stress*.9+fray,0.,1.);
float cloud=smoothstep(.25,.99,grain.g*.72+macro.g*.48)*(.48+.52*reach);
float smudge=smoothstep(.49,.87,macro.g*.61+grain.b*.54)*reach;
float drags=grain.r*(.28+.74*reach+.44*cloud)*smoothstep(.13,.83,grain.g+.38*macro.b);
float scuff=clamp(drags*(.11+.99*level*level)*(.64+.62*grain.b),0.,1.);
float fog=cloud*level*level;
float grime=smudge*level*level;
reliefOut=.00175*stress+.0011*bead+.0019*fray-.00078*scuff+.00029*grain.b*(level+white)+.00071*weld;
matteOut=clamp(.62*white+.64*scuff+fog*.74+grime*.20,0.,1.);
float marks=clamp(.27*white+.35*scuff+.22*fray,0.,.92);
#ifdef TRANSPARENT_SIDE
 diffuseColor.rgb=mix(vec3(.81,.876,.938),vec3(.34,.267,.18),grime*.6);
 diffuseColor.a=clamp(.052+.118*fog+.066*grime+.72*marks,.035,.82);
#else
 vec3 filmColor=diffuseColor.rgb*(1.-.48*grime-.17*level*reach);
 filmColor=mix(filmColor,vec3(.28,.305,.32),.17*fog+.009*level);
 diffuseColor.rgb=mix(filmColor,vec3(.76,.82,.87),marks);
#endif
`;

export type WearSurface = {
  stock: WearStock;
  uniforms: Record<string, THREE.IUniform>;
};

function common(
  texture: THREE.Texture,
  seed: number,
  level: number,
  bend: number,
  fold: THREE.Vector4[],
) {
  return {
    swAtlas: { value: texture },
    offsetWear: {
      value: new THREE.Vector2(
        (seed * 0.75487766) % 1,
        (seed * 0.569840296) % 1,
      ),
    },
    level: { value: level },
    bend: { value: bend },
    fold: { value: fold },
  };
}

export function paperWear(
  texture: THREE.Texture,
  profile: CardWearProfile,
  tier: CardWearTierSpec,
): WearSurface {
  const corner = profile.corner;
  const folds = profile.creases.map(
    (c) => new THREE.Vector4(c.cx, c.cy, c.angle, c.halfLen),
  );
  return {
    stock: "paper",
    uniforms: {
      ...common(texture, profile.seed, tier.wear, tier.bend, folds),
      cornerSign: { value: new THREE.Vector2(corner.sx, corner.sy) },
    },
  };
}

export function filmWear(
  texture: THREE.Texture,
  profile: SleeveWearProfile,
  tier: SleeveWearTierSpec,
): WearSurface {
  const folds = profile.corners.map(
    (c) => new THREE.Vector4(c.sx, c.sy, c.gate, c.weight),
  );
  return {
    stock: "film",
    uniforms: {
      ...common(texture, profile.seed, tier.grimeHaze, tier.cornerBend, folds),
      split: {
        value: new THREE.Vector4(
          profile.splitSide,
          profile.tearReach,
          profile.tearSkew,
          profile.seed,
        ),
      },
    },
  };
}

/** Mirror geometry across the sheet, so the crease or tear meets at the same physical edge. */
export function wearShader(
  stock: WearStock,
  back: boolean,
  clear = !back,
): string {
  return /* glsl */ `
    ${stock === "film" && clear ? "#define TRANSPARENT_SIDE" : ""}
    uniform sampler2D swAtlas;
    uniform vec2 offsetWear;
    uniform float level,bend;
    ${stock === "film" ? "uniform vec4 fold[4],split;" : "uniform vec4 fold[2]; uniform vec2 cornerSign;"}
    void swWear(vec2 uvWear,inout vec4 diffuseColor,out float reliefOut,out float matteOut){
      vec2 coord=${back ? "vec2(1.-uvWear.x,uvWear.y)" : "uvWear"};
      vec3 grain=texture2D(swAtlas,coord+offsetWear).rgb;
      vec3 macro=texture2D(swAtlas,.34*coord.yx-offsetWear).rgb;
      ${stock === "film" ? film : paper}
    }
  `;
}

/** Layer wear over the existing finish while retaining its normal map and custom optics. */
export function applyWear(
  material: THREE.MeshPhysicalMaterial,
  surface: WearSurface,
  back: boolean,
): void {
  const { stock, uniforms } = surface;
  const previous = material.onBeforeCompile;
  const key = material.customProgramCacheKey();
  if (stock === "paper") material.clearcoat *= 0.64;
  else material.side = THREE.DoubleSide;
  const clear = !back || material.transparent;
  material.customProgramCacheKey = () =>
    key + ":sw-wear:" + stock + ":" + back + ":" + clear;
  material.onBeforeCompile = (shader, renderer) => {
    previous.call(material, shader, renderer);
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader =
      "varying vec2 swUv;\n" +
      shader.vertexShader.replace(
        "#include <uv_vertex>",
        "#include <uv_vertex>\nswUv=uv;",
      );
    shader.fragmentShader =
      "varying vec2 swUv;\n" +
      wearShader(stock, back, clear) +
      shader.fragmentShader
        .replace(
          "#include <color_fragment>",
          `#include <color_fragment>
        float swRelief,swMatte;
        swWear(swUv,diffuseColor,swRelief,swMatte);`,
        )
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
        roughnessFactor=mix(roughnessFactor,${stock === "film" ? ".71" : ".91"},swMatte);`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
        vec3 qx=dFdx(-vViewPosition),qy=dFdy(-vViewPosition);
        vec3 rx=cross(qy,normal),ry=cross(normal,qx);
        float detWear=dot(qx,rx);
        vec3 shift=(dFdx(swRelief)*rx+dFdy(swRelief)*ry);
        normal=normalize(normal-sign(detWear)*shift/max(abs(detWear),1.e-10));`,
        )
        .replace(
          "#include <lights_physical_fragment>",
          `#include <lights_physical_fragment>
        #ifdef USE_CLEARCOAT
          material.clearcoat *= 1.-.66*swMatte;
          material.clearcoatRoughness=mix(material.clearcoatRoughness,.72,swMatte);
        #endif`,
        );
  };
}
