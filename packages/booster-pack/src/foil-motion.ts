import * as T from "three";
import { resolveAssetUrl } from "./editions";
import type { BakedPackInstance } from "./baked-pack";

type MotionMaps = readonly [T.DataTexture, T.DataTexture];
let field: Promise<MotionMaps> | undefined;

// Shared with every opening. A closed thumbnail never requests these maps.
// 41 frames of 128 x 88 samples, body first (64 rows), then the tear strip.
export function loadFoilMotion(): Promise<MotionMaps> {
  return (field ??= fetch(resolveAssetUrl("/models/sealed/foil-opening.bin"))
    .then(async (r) => {
      if (!r.ok) throw Error("Missing foil motion");
      const bytes = await r.arrayBuffer(),
        n = 128 * 88 * 41 * 4;
      if (bytes.byteLength !== n * 3) throw Error("Invalid foil field");
      const pos = new T.DataTexture(
        new Uint16Array(bytes, 0, n),
        128,
        88 * 41,
        T.RGBAFormat,
        T.HalfFloatType,
      );
      const slope = new T.DataTexture(
        new Uint8Array(bytes, n * 2),
        128,
        88 * 41,
      );
      for (const m of [pos, slope]) {
        m.minFilter = m.magFilter = T.LinearFilter;
        m.needsUpdate = true;
      }
      return [pos, slope] as const;
    })
    .catch((error) => {
      field = undefined;
      throw error;
    }));
}
export function bindFoilMotion(pack: BakedPackInstance, maps: MotionMaps) {
  const phase = { value: 0 },
    m = pack.bodyMesh.material as T.MeshPhysicalMaterial;
  for (const [i, node] of [pack.bodyMesh, pack.capMesh].entries()) {
    // The template is shared with store stills. Only attach tags to this instance.
    const g = node.geometry.clone(),
      p = g.getAttribute("position"),
      tags = new Float32Array(p.count * 2);
    for (let k = 0; k < p.count; k++) {
      tags[k * 2] = i;
      tags[k * 2 + 1] = Math.sign(p.getZ(k));
    }
    g.setAttribute("sheet", new T.BufferAttribute(tags, 2));
    node.geometry = g;
    node.frustumCulled = false;
  }
  const prev = m.onBeforeCompile,
    key = m.customProgramCacheKey();
  m.customProgramCacheKey = () => key + "-foil-opening-v1";
  m.onBeforeCompile = function (sh, r) {
    prev.call(this, sh, r);
    sh.uniforms.ripFrame = phase;
    sh.uniforms.ripBend = { value: maps[0] };
    sh.uniforms.ripNormal = { value: maps[1] };
    sh.vertexShader =
      `
  attribute vec2 sheet;
  uniform sampler2D ripBend,ripNormal;
  uniform float ripFrame;
  varying vec3 edgeInfo;
  vec4 posed(sampler2D tex,vec2 st,float frame){
    vec2 coord=(st+vec2(0.5,0.5+floor(frame)*88.))/vec2(128.,3608.);
    return mix(texture2D(tex,coord),texture2D(tex,coord+vec2(0.,1./41.)),fract(frame));
  }
  ` +
      sh.vertexShader
        .replace(
          "#include <beginnormal_vertex>",
          `
    #include <beginnormal_vertex>
    float top=sheet.x;
    float d=mix((.68681-position.y)/1.58382,position.y/.2103,top);
    vec2 atlas=vec2(clamp(position.x+.5,0.,1.)*127.,mix(63.*clamp(d,0.,1.),64.+23.*clamp(d,0.,1.),top));
    vec4 delta=posed(ripBend,atlas,ripFrame);
    vec4 fold=posed(ripNormal,atlas,ripFrame);
    float stress=smoothstep(0.,2.5,ripFrame);
    vec2 slope=(fold.xy-.5)*4.;
    objectNormal=normalize(objectNormal-vec3(slope,0.)*objectNormal.z*stress);
    float front=min(1.,ripFrame/32.)*1.16-.51;
    edgeInfo=vec3(d*mix(1.58382,.2103,top),smoothstep(-.01,.13,front-position.x),exp(-pow(abs(front-position.x)*14.,2.))*stress);
  `,
        )
        .replace(
          "#include <begin_vertex>",
          `
    #include <begin_vertex>
    transformed.xyz+=delta.xyz;
    transformed.z+=sheet.y*delta.w;
  `,
        )
        .replace(
          "stockUV=uv;",
          "stockUV=uv; occlusion*=mix(1.,fold.b,stress);",
        );
    sh.fragmentShader =
      "varying vec3 edgeInfo;\n" +
      sh.fragmentShader.replace(
        "#include <opaque_fragment>",
        `
   float lip=1.-smoothstep(.0015,.009,max(0.,edgeInfo.x));
   outgoingLight=mix(outgoingLight,vec3(1.55,1.45,1.25),lip*edgeInfo.y*.87);
   outgoingLight+=vec3(2.4,1.23,.54)*edgeInfo.z*exp(-max(0.,edgeInfo.x)*28.);
   #include <opaque_fragment>
  `,
      );
  };
  m.needsUpdate = true;
  return {
    setPose(tear: number, collapse: number) {
      phase.value = tear * 32 + collapse * 8;
    },
    dispose() {
      pack.bodyMesh.geometry.dispose();
      pack.capMesh.geometry.dispose();
    },
  };
}
