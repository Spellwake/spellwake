import * as THREE from "three";
import type { PremiumPrint } from "./premium-prints";
import { sleeveAssetBase } from "./specialty-sleeve";

// Clearcoat, coat roughness, specular strength and emboss depth, respectively.
const surface = {
  ruby: [0.15, 0.36, 0.18, 0.76],
  brushed: [0.055, 0.51, 0.47, 0.89],
  gold: [0.04, 0.52, 0.4, 0.89],
  lacquer: [0.16, 0.4, 0.18, 0.82],
  glass: [0.12, 0.43, 0.23, 0.94],
  velvet: [0.027, 0.55, 0.4, 1],
  nacre: [0.19, 0.29, 0.28, 0.8],
} as const;

export function applyPremiumPrint(
  mat: THREE.MeshPhysicalMaterial,
  maps: PremiumPrint,
  loader: THREE.TextureLoader,
  track: <T extends THREE.Texture>(tex: T) => T,
) {
  function load(path: string) {
    const tex = track(loader.load(sleeveAssetBase + path));
    tex.anisotropy = 8;
    return tex;
  }
  const { finish } = maps;
  const pearl = finish === "nacre";
  mat.map = load(maps.ink);
  mat.map.colorSpace = THREE.SRGBColorSpace;
  mat.normalMap = load(maps.relief);
  // Red stores optical phase. The green and blue channels use standard ORM packing.
  mat.roughnessMap = mat.metalnessMap = load(maps.leaf);
  mat.metalness = pearl ? 1 : 0.86;
  mat.roughness = 1;
  mat.envMapIntensity = pearl ? 0.86 : 1.09;
  const [coat, roughness, specular, depth] = surface[finish];
  mat.clearcoat = coat;
  mat.clearcoatRoughness = roughness;
  mat.specularIntensity = specular;
  mat.normalScale.setScalar(depth);
  if (finish === "velvet") {
    mat.sheen = 0.2;
    mat.sheenColor.setHex(0x428465);
    mat.sheenRoughness = 0.67;
  }
  mat.customProgramCacheKey = () => "sleeve-print-" + finish;
  mat.onBeforeCompile = (shader) => {
    shader.fragmentShader =
      `#define PRINT_${finish.toUpperCase()}\n` +
      shader.fragmentShader.replace(
        "#include <opaque_fragment>",
        pearl ? nacreShader : metalShader,
      );
  };
}

const nacreShader = `
    {
     vec3 w=normalize(vViewPosition);
     vec2 q=(vMapUv-.5)*vec2(2.,2.8);
     vec2 e=vec2(dot(tbn[0],w),dot(tbn[1],w));
     vec2 d=mapN.xy;
     float depth=texture2D(roughnessMap,vMapUv).r;
     float f=9.*(depth-.5)+.67*q.x-.33*q.y+dot(e,vec2(5.8,4.7))+.91*d.x;
     vec3 tint=cos(f+vec3(0.,2.09,4.18));
     float pass=dot(q,vec2(.79,.54))-dot(e+d*.45,vec2(2.4,1.8))+.28;
     float glimmer=exp(-pow(abs(pass)/.49,2.));
     vec3 c=diffuseColor.rgb;
     vec3 pearly=c*(.84+.181*tint)+.034+.16*glimmer*(.95+.51*tint);
     vec3 shine=mix(outgoingLight,pearly,.81);
     vec3 silver=mix(min(outgoingLight,vec3(.78)),c*.72,.55)+vec3(.26,.27,.31)*glimmer;
     outgoingLight=mix(shine,silver,metalnessFactor);
    }
    #include <opaque_fragment>`;

const metalShader = `
    {
      vec2 uvP=vMapUv;
      vec3 finishP=texture2D(roughnessMap,uvP).rgb;
      float filmP=finishP.r;
      float wireP=smoothstep(.06,.87,finishP.b);
      vec2 qP=(uvP-.5)*vec2(2.,2.8);
      float radiusP=length(qP);
      vec3 vP=normalize(vViewPosition);
      vec2 eyeP=vec2(dot(tbn[0],vP),dot(tbn[1],vP));
      vec2 deltaP=mapN.xy;
      vec2 slopeP=eyeP+deltaP*.36;
      float passP=dot(qP,vec2(.86,.43))-dot(slopeP,vec2(2.25,1.66))+.28;
      float ribbonP=exp(-pow(abs(passP)/.34,2.));
      float edgeP=exp(-pow(abs(passP-.13)/.049,2.));
      float rimP=exp(-pow(abs(qP.y-.59*qP.x-2.7*slopeP.y-1.)/.16,2.));
      vec3 colP=outgoingLight;
      vec3 pigP=diffuseColor.rgb;
      vec3 metalP=mix(colP,pigP,.25)+sqrt(pigP)*(.23*ribbonP+.31*edgeP+.12*rimP);
      vec2 cellP=floor(uvP*vec2(169.,237.));
      float seedP=fract(sin(dot(cellP,vec2(53.1,92.7)))*4389.113);
      float pinP=exp(-pow(abs(passP+.42*(seedP-.5))/.036,2.))*smoothstep(.84,.999,seedP);
      metalP+=vec3(1.35,1.18,.85)*pinP*wireP;
      #if defined(PRINT_RUBY) || defined(PRINT_LACQUER)
        float cutP=.5+.5*sin(filmP*8.+eyeP.x*14.-eyeP.y*6.+radiusP*3.);
        float causticP=exp(-pow(abs(passP+filmP*.64-.3)/.155,2.));
        colP=mix(colP,pigP,.32)*(.69+.47*cutP)+vec3(.79,.008,.023)*pigP.r*(.39*causticP+.23*cutP);
        colP+=vec3(1.,.43,.43)*(.061*ribbonP+.073*edgeP+.018*rimP);
      #elif defined(PRINT_BRUSHED)
        float bP=qP.y+.12*qP.x-2.54*slopeP.y-.76*slopeP.x;
        float streakP=exp(-bP*bP*11.)+.40*exp(-pow(abs(bP-.5)*17.,2.));
        colP=(colP*.62+vec3(.058,.083,.123)*streakP*(.4+.55*filmP));
      #elif defined(PRINT_GLASS)
        float fireP=.5+.5*cos(filmP*16.+dot(qP,vec2(3.,-1.5))+eyeP.x*8.-eyeP.y*5.);
        colP=mix(colP,pigP,.46)*(.89+.48*fireP+.16*ribbonP)+vec3(.009,.016,.021)*ribbonP;
        colP+=sqrt(pigP)*(.055+.078*edgeP);
      #elif defined(PRINT_VELVET)
        colP+=vec3(.075,.18,.026)*filmP*(.11+.6*ribbonP);
      #endif
      outgoingLight=mix(colP,metalP,wireP);
    }
    #include <opaque_fragment>`;
