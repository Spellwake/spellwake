import * as THREE from "three";
import { SLEEVE_WIDTH, SLEEVE_HEIGHT } from "./card-geometry";
import type { PlaymatPattern } from "./playmat-effects";
import { roll, looseThreads } from "./playmat-wear-geometry";

export type PlaymatFinish = PlaymatPattern & {
  texture: THREE.Texture;
  library: THREE.Vector4;
  footprint: THREE.Vector4;
};

type Bounds = { x: number; y: number; width: number; height: number };
/** Stage coordinates increase downward, while the printed face's V increases upward. */
export function positionPlaymatLibrary(
  finish: PlaymatFinish,
  mat: Bounds,
  deck: (Omit<Bounds, "height"> & { rotateDeg: number }) | undefined,
) {
  const { library, footprint } = finish;
  if (!deck || deck.width <= 0 || mat.width <= 0 || mat.height <= 0) {
    library.set(0, 0, 0, 0);
    return;
  }
  const a = THREE.MathUtils.degToRad(deck.rotateDeg);
  library.set(
    0.5 + (deck.x - mat.x) / mat.width,
    0.5 - (deck.y - mat.y) / mat.height,
    mat.width / deck.width,
    mat.height / deck.width,
  );
  footprint.set(
    Math.cos(a),
    Math.sin(a),
    0.5,
    (0.5 * SLEEVE_HEIGHT) / SLEEVE_WIDTH,
  );
}

// The live texture contains only cloth wear. Apply the deck-shaped clean spot
// in units of one card width, so resizing a seat never stretches the print.
const libraryMask = `
 if(pmLibrary.z>0.){
  vec2 delta=(vMapUv-pmLibrary.xy)*vec2(pmLibrary.z,-pmLibrary.w);
  vec2 q=abs(vec2(dot(delta,pmFootprint.xy),dot(delta,vec2(-pmFootprint.y,pmFootprint.x))))-pmFootprint.zw+.055;
  float dist=length(max(q,vec2(0.)))+min(max(q.x,q.y),0.)-.055;
  float rim=exp(-pow(abs(dist-.026)/.054,2.))*clamp(.48+2.8*(b-.08)+.23*(a-.35),.12,1.);
  a=clamp(a*mix(.23,1.,smoothstep(-.03,.045,dist))+.72*rim,0.,1.);
  b=min(1.,b+.3*rim);
 }
`;

// Work in linear light. Keep the base weave and the physical highlights of the current mat.
const treatments: Record<PlaymatPattern["id"], [number, number, string]> = {
  dusty: [
    0.94,
    0.0028,
    `
  c=mix(c,c*.28+vec3(.041,.041,.042),a);
  c=mix(c,mix(vec3(.58,.57,.55),vec3(.14,.129,.121),smoothstep(.10,.42,light)),clamp(b*(.095+.67*b),0.,1.));
  mask=min(1.,a+b*.87);`,
  ],
  oil_stained: [
    0.61,
    0.003,
    `
  c=c*exp(-vec3(1.17,1.44,1.72)*a)+vec3(.003,.0016,.0006)*a;
  c+=vec3(.029,.017,.006)*b;
  mask=clamp(1.26*a,0.,1.);`,
  ],
  frayed: [
    0.98,
    0.006,
    `
  c*=1.-a*.86;
  c=mix(c,mix(vec3(.22,.18,.13),vec3(.39,.32,.23),sqrt(light)),min(1.,b*.83));
  mask=clamp(a+b*1.4,0.,1.);`,
  ],
  creased: [
    0.97,
    0.047,
    `
  c=c*(1.-.78*a)+vec3(.13,.115,.097)*b;
  mask=clamp(2.*a+b,0.,1.);`,
  ],
  drink_spill: [
    0.85,
    0.0029,
    `
  // Dried coffee leaves a muted umber tide line. On dark fabric the lip catches the light.
  float darkCloth=1.-smoothstep(.06,.31,light);
  c*=exp(-vec3(1.37,1.68,2.10)*a);
  c+=vec3(.011,.0078,.0042)*a;
  c+=vec3(.148,.113,.067)*b*darkCloth;
  mask=clamp(.65*a+.48*b,0.,1.);`,
  ],
  lgs_grime: [
    0.7,
    0.0035,
    `
  c*=exp(-vec3(1.35,1.63,1.94)*a);
  c+=vec3(.009,.005,.002)*a;
  c=mix(c,vec3(.36,.30,.21),clamp(b*.34,0.,1.));
  mask=clamp(.94*a+.36*b,0.,1.);`,
  ],
  scorched: [
    0.99,
    0.012,
    `
  vec3 toast=c*exp(-vec3(1.4,4.1,6.8)*a)+vec3(.18,.047,.002)*a;
  float charred=smoothstep(.41,.84,a);
  c=mix(toast,vec3(.006,.004,.003)+vec3(.09,.081,.074)*max(0.,relief+.20),charred);
  c+=vec3(.70,.15,.008)*b*b*(1.-.68*charred);
  mask=clamp(1.5*a+.85*b,0.,1.);`,
  ],
};
function shadePlaymat(mat: THREE.MeshPhysicalMaterial, fx: PlaymatFinish) {
  const { id, texture, library, footprint } = fx;
  const [rough, depth, shade] = treatments[id];
  const liveGrime = fx.table && id === "lgs_grime";
  const previous = mat.onBeforeCompile;
  const key = mat.customProgramCacheKey();
  mat.customProgramCacheKey = () =>
    key + "-playmat-wear-" + id + ":" + liveGrime;
  mat.onBeforeCompile = (s, renderer) => {
    previous.call(mat, s, renderer);
    s.uniforms.finishMap = { value: texture };
    s.uniforms.pmShift = { value: new THREE.Vector2(fx.dx, fx.dy) };
    if (liveGrime) {
      s.uniforms.pmLibrary = { value: library };
      s.uniforms.pmFootprint = { value: footprint };
    }
    s.fragmentShader =
      `uniform sampler2D finishMap;
   uniform vec2 pmShift;
   ${liveGrime ? "uniform vec4 pmLibrary,pmFootprint;" : ""}
   ` +
      s.fragmentShader
        .replace(
          "#include <color_fragment>",
          `#include <color_fragment>
    vec2 finishUv=vMapUv+4.*vMapUv*(1.-vMapUv)*pmShift;
    ${liveGrime ? "if(pmLibrary.y>.5) finishUv=1.-finishUv;" : ""}
    vec3 coat=texture2D(finishMap,finishUv).rgb;
    float a=max(0.,coat.r-.009),b=max(0.,coat.g-.008),relief=coat.b-.502;
    ${liveGrime ? libraryMask : ""}
    vec3 c=diffuseColor.rgb;
    float light=clamp(dot(c,vec3(.21,.72,.07)),0.,1.);
    float mask=0.;
    { ${shade} }
    diffuseColor.rgb=c;`,
        )
        .replace(
          "#include <roughnessmap_fragment>",
          `#include <roughnessmap_fragment>
    roughnessFactor=mix(roughnessFactor,${rough},mask);`,
        )
        .replace(
          "#include <metalnessmap_fragment>",
          `#include <metalnessmap_fragment>
    metalnessFactor*=1.-.84*mask;`,
        )
        .replace(
          "#include <normal_fragment_maps>",
          `#include <normal_fragment_maps>
    vec3 dxpm=dFdx(-vViewPosition),dypm=dFdy(-vViewPosition);
    vec3 rxpm=cross(dypm,normal),rypm=cross(normal,dxpm);
    float detpm=dot(dxpm,rxpm);
    vec3 gradpm=dFdx(relief)*rxpm+dFdy(relief)*rypm;
    normal=normalize(normal-sign(detpm)*gradpm*${depth}/max(abs(detpm),1.e-9));`,
        )
        .replace(
          "#include <lights_physical_fragment>",
          `#include <lights_physical_fragment>
    material.specularColor *= 1.-${id === "oil_stained" ? ".81" : id === "lgs_grime" ? ".64" : ".29"}*mask;
    #ifdef USE_CLEARCOAT
      material.clearcoat *= 1.-.88*mask;
    #endif
    #ifdef USE_SHEEN
      material.sheenColor *= 1.-.72*mask;
    #endif`,
        );
  };
}

/** Keep the shared base meshes untouched. Each textured finish is owned by its print. */
export function attachPlaymatFinish(
  fx: PlaymatFinish | undefined,
  group: THREE.Group,
  base: THREE.Mesh,
  print: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>,
) {
  if (!fx) return undefined;
  shadePlaymat(print.material, fx);
  if (fx.id === "frayed") return looseThreads(group, fx.seed, fx.table);
  if (fx.id === "creased") {
    const bottom = roll(base, fx);
    const top = roll(print, fx);
    return () => {
      top();
      bottom();
    };
  }
  return undefined;
}
