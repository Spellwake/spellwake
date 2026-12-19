import { MathUtils, Mesh, MeshBasicMaterial, type Object3D } from "three";

// Bake patches of warm light into the existing meadow vertices once. The
// standing stones and grass share the same local axes and ground level.
function lightMeadow(mesh: Mesh, name: string): void {
  const grass = name.startsWith("Sweet vernal grass");
  if (!grass && !name.startsWith("Ferns and meadow flowers") && name !== "Ring of standing stones") return;
  const color = mesh.geometry.getAttribute("color");
  if (!color) return;
  const position = mesh.geometry.getAttribute("position");
  const height = name === "Ring of standing stones" ? .54 : .085;
  for (let i = 0; i < position.count; i++) {
    const x = position.getX(i), z = position.getZ(i);
    const tip = MathUtils.smoothstep(position.getY(i), 0, height);
    const gaps = Math.sin(8 * x + 5 * z) + .53 * Math.sin(17 * z - 11 * x) + .24 * Math.cos(31 * x + 14 * z);
    const sun = tip * MathUtils.smoothstep(gaps, -.68, .92);
    color.setXYZ(i,
      Math.min(1, color.getX(i) * (.47 + .42 * tip + 1.12 * sun)),
      Math.min(1, color.getY(i) * (.59 + .36 * tip + .58 * sun)),
      Math.min(1, color.getZ(i) * (.85 + .21 * tip) + .018 * (1 - sun)),
    );
  }
  color.needsUpdate = true;
}

// Paired hind feet and staggered forepaws in the powder beyond the
// stools. Use the clearing's own surface so the prints cannot float.
function snowTracks(snow: MeshBasicMaterial): void {
  snow.onBeforeCompile = shader => {
    shader.vertexShader = "varying vec2 snowXZ;\n" + shader.vertexShader.replace(
      "#include <begin_vertex>", "$&\nsnowXZ = position.xz;",
    );
    shader.fragmentShader = "varying vec2 snowXZ;\n" + shader.fragmentShader.replace(
      "#include <color_fragment>",
      `#include <color_fragment>
       vec2 p = snowXZ * sign(snowXZ.y);
       float stepId = floor((p.x + .13) / .26);
       float bend = 1.38 + .115 * sin(stepId * .85) + .085 * stepId;
       float light = smoothstep(-.6, .9, sin(5.*p.x + 3.*p.y) + .4*cos(13.*p.y - 7.*p.x));
       diffuseColor.rgb *= mix(vec3(.55,.70,.95), vec3(1.21,1.14,1.05), light);
       if (abs(stepId) <= 5. && abs(p.y - bend) < .10) {
         vec2 q = p - vec2(.26*stepId, bend);
         q.y -= q.x * (.37*cos(stepId*.85) + .33);
         vec2 hind = (vec2(q.x,abs(q.y)) - vec2(.044,.031)) / vec2(.036,.015);
         vec2 fore = vec2(q.x+.06, q.y-.38*(q.x+.06)) / vec2(.04,.015);
         fore.x = (abs(fore.x) - .55)*2.5;
         vec2 foot = dot(hind,hind) < dot(fore,fore) ? hind : fore;
         float d = length(foot);
         float printDepth = 1. - smoothstep(.48,1.08,d);
         float rim = (1. - smoothstep(.0,.48,abs(d-1.08))) * .28;
         diffuseColor.rgb *= 1. + rim - printDepth*vec3(.58,.48,.31);
       }`,
    );
  };
}

export function shadeLandscape(model: Object3D, roomId?: string): void {
  if (roomId !== "druids-circle" && roomId !== "frostpine-refuge") return;
  for (const part of model.children) {
    if (!(part instanceof Mesh) || !(part.material instanceof MeshBasicMaterial)) continue;
    if (roomId === "druids-circle") lightMeadow(part, part.material.name);
    else if (part.material.name === "Powder") snowTracks(part.material);
  }
}
