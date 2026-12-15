import * as T from "three";

// Indexed by the same stable finish IDs as the dice volume materials.
const metal = [
  "dbac62",
  "e6b96f",
  "f5bf65",
  "d4e7ff",
  "e2ae60",
  "d1dff7",
  "f4b843",
  "eb803b",
  "e1ad54",
  "e2b55f",
  "e6a649",
  "dfb259",
  "eef5fe",
  "c1dcf4",
  "b6e7ff",
  "ea943c",
  "e8b861",
  "d5ae61",
];
// A cut edge with recessed reeds between two continuous rolled shoulders.
export function createCoinEdge(id: number, radius: number) {
  const n =
    [88, 88, 64, 80, 72, 60, 88, 72, 84, 84, 64, 78, 84, 80, 72, 72, 88, 60][
      id
    ]! * 8;
  const p: number[] = [],
    indices: number[] = [],
    c: number[] = [];
  const profile: [number, number][] = [
    [0.944, -0.103],
    [0.956, -0.112],
    [0.974, -0.114],
    [0.992, -0.101],
    [1, -0.082],
    [0.998, -0.067],
    [0.984, -0.059],
    [0.982, -0.052],
    [0.994, -0.049],
    [0.997, -0.041],
    [0.997, 0.041],
    [0.994, 0.049],
    [0.982, 0.052],
    [0.984, 0.059],
    [0.998, 0.067],
    [1, 0.082],
    [0.992, 0.101],
    [0.974, 0.114],
    [0.956, 0.112],
    [0.944, 0.103],
  ];
  for (let j = 0; j < profile.length; j++)
    for (let k = 0; k < n; k++) {
      const t = (k * 2 * Math.PI) / n;
      let [r, z] = profile[j]!;
      const cut =
        [1, 0.72, 0.09, 0, 0, 0, 0.09, 0.72][k % 8]! *
        (j >= 8 && j <= 11 ? 1 : 0);
      r -= 0.016 * cut;
      p.push(radius * r * Math.sin(t), radius * z, radius * r * Math.cos(t));
      const tone = (1 - 0.44 * cut) * ([6, 7, 12, 13].includes(j) ? 0.4 : 1);
      c.push(tone, tone, tone);
      if (j) {
        const b = j * n + k,
          a = b - n,
          f = j * n + ((k + 1) % n),
          h = f - n;
        indices.push(a, h, b, h, f, b);
      }
    }
  const g = new T.BufferGeometry();
  g.setAttribute("position", new T.Float32BufferAttribute(p, 3));
  g.setAttribute("color", new T.Float32BufferAttribute(c, 3));
  g.setIndex(indices);
  g.computeVertexNormals();
  const material = new T.MeshStandardMaterial({
    color: "#" + metal[id],
    metalness: 0.88,
    roughness: 0.286,
    vertexColors: true,
  });
  return new T.Mesh(g, material);
}

// Preserve the set's live mineral or glass shader under the stamped metal.
export function finishCoin(
  material: T.MeshPhysicalMaterial,
  id: number,
  heads: boolean,
) {
  const decorate = material.onBeforeCompile.bind(material);
  const gem = heads && [2, 4, 5, 6, 10, 11, 13, 14, 16, 17].includes(id);
  material.customProgramCacheKey = () => "mint-" + id + "-" + gem;
  material.onBeforeCompile = (shader, renderer) => {
    decorate(shader, renderer);
    shader.fragmentShader =
      "#define MINT " +
      id +
      "\n" +
      (gem ? "#define COIN_GEM\n" : "") +
      shader.fragmentShader.replace("#include <opaque_fragment>", finish);
  };
}
const finish = `
{
 vec2 p=vMapUv*2.-1.;
 float radius=length(p);
 vec3 E=normalize(vViewPosition);
 vec2 eye=vec2(dot(tbn[0],E),dot(tbn[1],E));
 vec2 gl=vec2(.777146,-.629320);
 vec2 walk=p-1.86*eye-0.24*mapN.xy;
 float band=dot(walk,gl)+.20;
 float sweep=exp(-band*band*5.1);
 float lip=exp(-pow(abs(band-.17)*14.,2.));
 float blade=dot(walk,vec2(-gl.y,gl.x))-.54;
 float side=exp(-blade*blade*14.);
 float inlay=texelRoughness.r;
 vec3 pigment=diffuseColor.rgb;
 vec3 c=outgoingLight;
 vec3 nickel=mix(c,pigment,.20)+sqrt(pigment)*(.37*sweep+.095*lip+.14*side);
 vec3 base=c;
 #if MINT == 17
 base=c*vec3(.27,.71,1.12)+vec3(.001,.008,.015);
 #endif
 #if MINT == 5
 base=c*vec3(.86,.58,1.15);
 #endif
 float edgeMask=smoothstep(.045,.67,inlay);
 vec3 result=mix(base,nickel,edgeMask);
 #ifdef COIN_GEM
 float center=1.-smoothstep(.72,.82,radius);
 float stone=(1.-smoothstep(.32,.74,metalnessFactor))*edgeMask*center;
 vec3 internal=pow(pigment,vec3(1.4))*(.48+.5*sweep);
 result=mix(result,internal+min(c,vec3(.60))*.26+vec3(.42,.52,.56)*lip,stone);
 #endif
 outgoingLight=result;
}
#include <opaque_fragment>
`;
