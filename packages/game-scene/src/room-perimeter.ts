import {
  DataTexture, LinearFilter, MathUtils, Mesh, MeshBasicMaterial, type Object3D,
} from "three";

type RGB = readonly [number, number, number];
interface Setting {
  floor: string;
  span: number;
  light: (x: number, z: number) => RGB;
  rim: RGB;
}

// Distances in metres on the central tile of the floor UVs.
const { abs, exp, sin, cos } = Math;
const soft = MathUtils.smoothstep;
const pool = (x: number, z: number) => exp(-x*x - z*z);
const pane = (x: number, spacing: number) =>
  soft(abs(x - spacing * Math.round(x / spacing)), .012, .065);

const settings = new Map<string, Setting>([
  ["arcane-sanctum", {
    floor: "Midnight floral", span: 4.48, rim: [.55, .81, 1.65],
    light(x, z) {
      const candle = pool((x + .78) / .59, (abs(z) - .84) / .61);
      const stars = pool((x - .74) / .54, (abs(z) - .86) / .57);
      return [.52 + 1.65*candle + .21*stars, .59 + .68*candle + .92*stars, .84 + 2.1*stars];
    },
  }],
  ["alchemist-workshop", {
    floor: "Moonlit ash", span: 6.8, rim: [.45, 1.36, 1.22],
    light(x, z) {
      // Coloured light through the rounded bases of bottles on the sill.
      const u = x + .48*z, v = abs(z) - .98;
      const glass = (offset: number) => {
        const r = Math.hypot((u - offset) / .145, v / .37);
        return exp(-r*r) + 1.35*exp(-32*(r-.82)**2);
      };
      const mint = glass(.07) + .55*glass(1.09), honey = glass(-.41), lilac = glass(.48);
      return [.57 + 2.32*honey + 1.13*lilac, .72 + 1.62*mint + .89*honey, .87 + 1.12*mint + 1.84*lilac];
    },
  }],
  ["cartographers-cabin", {
    floor: "Moonlit cabin", span: 6.8, rim: [.58, 1.24, 1.58],
    light(x, z) {
      const swell = sin(12*z + 2.4*sin(4*x)) + sin(8*x - 7*z + sin(13*z));
      const glint = exp(-6*swell*swell) * pool((x-.34)/1.3, (abs(z)-1)/.55);
      const lamp = pool((x+.88)/.54, (abs(z)-.91)/.62);
      return [.62 + 1.8*lamp, .81 + .83*lamp + .93*glint, .99 + 1.53*glint];
    },
  }],
  ["the-glasshouse", {
    floor: "Morning floor", span: 6.8, rim: [1.53, 1.28, .53],
    light(x, z) {
      const canopy = sin(8*x + 5*z) + .62*cos(17*z - 6*x) + .42*sin(23*x + 16*z);
      const roof = pane(x - .42*z, .46) * pane(z + .18*x + .1, .61);
      const sun = roof * soft(canopy, -1.37, .49);
      return [.38 + 1.98*sun, .58 + 1.32*sun, .72 + .53*sun];
    },
  }],
  ["clockmakers-loft", {
    floor: "Parquet at dusk", span: 6.8, rim: [1.62, .86, .44],
    light(x, z) {
      // Low sun through a spoked wheel on either side of the bench.
      const u = x + (z < 0 ? .64 : -.87), v = (abs(z) - .94)*1.3;
      const r = Math.hypot(u, v), angle = Math.atan2(v, u);
      const spokes = soft(r*abs(sin(4*angle)), .025, .103) * soft(r, .057, .126);
      const brass = spokes * (1 - soft(r, .353, .419)) + soft(r, .47, .55);
      const sun = brass * pool(u/.94, v/.77);
      return [.61 + 2.26*sun, .56 + 1.05*sun, .75 + .22*sun];
    },
  }],
  ["dragons-vault", {
    floor: "Basalt tile", span: 6.8, rim: [1.64, .69, .27],
    light(x, z) {
      const fire = pool((x+.76)/.53, (abs(z)-.95)/.45) * (.81 + .19*sin(19*x + sin(15*z)));
      const jewel = pool((x-.8)/.55, (abs(z)-.91)/.34);
      return [.77 + 3.1*fire, .64 + .65*fire + 1.25*jewel, .77 + 2.16*jewel];
    },
  }],
  ["moonveil-shrine", {
    floor: "Woven rush", span: 6.8, rim: [1.41, .74, .96],
    light(x, z) {
      const paper = pane(x + .32*z, .29) * pane(z - .12*x, .39);
      const moon = paper * pool((x-.19)/1.29, (abs(z)-1.1)/.7);
      const lantern = pool((x+.73)/.45, (abs(z)-.87)/.44);
      return [.42 + .64*moon + 1.54*lantern, .44 + .85*moon + .58*lantern, .76 + 1.59*moon];
    },
  }],
  ["mothlight-hollow", {
    floor: "Underfoot", span: 6.8, rim: [.49, 1.56, 1.75],
    light(x, z) {
      const moss = sin(7*x + 4*z) + .62*cos(11*z - 3*x) + .29*sin(21*x - 8*z);
      const violet = soft(moss, -.37, 1.33), teal = soft(-moss, -.84, 1.04);
      return [.7 + 2.7*violet, .32 + 1.34*teal, .83 + 1.78*violet + .42*teal];
    },
  }],
  ["vampire-study", {
    floor: "Garnet damask", span: 6.8, rim: [1.16, .67, 1.48],
    light(x, z) {
      const shaft = pool((x + .56*z)/.39, (abs(z)-1.04)/.65);
      const ruby = pool((x - .86)/.57, (abs(z)-1)/.46);
      return [.65 + 1.19*ruby, .54 + 1.25*shaft, .79 + 2.18*shaft];
    },
  }],
]);

// The floor grids have only four vertices in the playable area. Bake a small
// linear irradiance map once, letting the existing unlit material sample it.
// RGB 64 is neutral and leaves room for highlights up to nearly four times.
function bakeFloor(material: MeshBasicMaterial, setting: Setting) {
  const size = 256;
  const pixels = new Uint8ClampedArray(size * size * 4);
  for (let j = 0; j < size; j++) {
    const z = ((j + .5) / size - .5) * setting.span;
    for (let i = 0; i < size; i++) {
      const x = ((i + .5) / size - .5) * setting.span;
      const [r, g, b] = setting.light(x, z);
      const k = (j * size + i) * 4;
      pixels[k] = 64*r;
      pixels[k+1] = 64*g;
      pixels[k+2] = 64*b;
      pixels[k+3] = 255;
    }
  }
  const map = new DataTexture(new Uint8Array(pixels.buffer), size, size);
  map.magFilter = map.minFilter = LinearFilter;
  map.needsUpdate = true;
  material.lightMap = map;
  material.lightMapIntensity = Math.PI * 255 / 64;
}

// Seat-local shading travels with the chair when the seating plan changes.
function lightSeat(mesh: Mesh, rim: RGB) {
  const { position, normal, color } = mesh.geometry.attributes;
  if (!position || !normal || !color) return;
  for (let i = 0; i < position.count; i++) {
    const x = position.getX(i), z = position.getZ(i);
    const height = soft(position.getY(i), .22, .66);
    const edge = soft(x + .43*z, -.13, .22);
    const facing = Math.max(0, .72*normal.getX(i) + .55*normal.getY(i) + .42*normal.getZ(i));
    const bounce = (.12 + .88*height) * edge * (.54 + .76*facing);
    const base = .45 + .31*height + .14*normal.getY(i);
    color.setXYZ(i,
      Math.min(1, color.getX(i)*base + (color.getX(i)+.026)*bounce*rim[0]),
      Math.min(1, color.getY(i)*base + (color.getY(i)+.026)*bounce*rim[1]),
      Math.min(1, color.getZ(i)*base + (color.getZ(i)+.026)*bounce*rim[2]),
    );
  }
  color.needsUpdate = true;
}

// Cold window light catches the edges facing away from the table lamps.
// Limit this to static props before batching, never animated or emissive parts.
function lightProps(mesh: Mesh, name: string, rim: RGB) {
  const metal = name === "Chased bronze" || name === "Chased silver";
  const leaves = name === "Leaves";
  if (!metal && !leaves && !name.startsWith("Reflected light ") &&
      name !== "Enamel and glazed ceramic" && name !== "Velvet" && name !== "Cased crystal") return;
  const { position, color, normal } = mesh.geometry.attributes;
  if (!position || !color || !normal) return;
  const shine = metal ? .41 : leaves ? .075 : .22;
  for (let i = 0; i < position.count; i++) {
    const x = position.getX(i);
    const lift = soft(position.getY(i), .001, .055);
    const nx = normal.getX(i), ny = normal.getY(i), nz = normal.getZ(i);
    const facing = Math.max(0, .68*nx*Math.sign(x) + .62*ny - .39*nz);
    const gloss = shine * (.26 + .74*lift) * facing ** (metal ? 16 : 7);
    const base = .58 + .28*lift + .18*ny + .31*facing;
    color.setXYZ(i,
      Math.min(1, color.getX(i)*base + gloss*rim[0]),
      Math.min(1, color.getY(i)*base + gloss*rim[1]),
      Math.min(1, color.getZ(i)*base + gloss*rim[2]),
    );
  }
  color.needsUpdate = true;
}

function shadeForge(mesh: Mesh, name: string) {
  const { position, color, normal } = mesh.geometry.attributes;
  if (!position || !color || !normal) return;
  if (name !== "Magma" && name !== "Ferric basalt") return;
  for (let i = 0; i < position.count; i++) {
    const z = abs(position.getZ(i));
    if (name === "Magma") {
      // Leave the narrow tabletop inlay alone. Cool the crust at the banks.
      if (position.getY(i) > .1) continue;
      const heat = soft(z, .85, 1.82);
      color.setXYZ(i, .39 + .55*heat, .23 + .56*heat, .28 + .41*heat);
    } else {
      const hot = soft(z, .68, .95) * (.36 + .64*abs(normal.getZ(i)));
      color.setXYZ(i, Math.min(1, .64*color.getX(i) + .22*hot),
        .72*color.getY(i) + .037*hot, .91*color.getZ(i) + .006*hot);
    }
  }
  color.needsUpdate = true;
}

export function lightRoomPerimeter(model: Object3D, roomId?: string) {
  if (!roomId) return;
  const setting = settings.get(roomId);
  if (!setting && roomId !== "deepforge") return;
  const rim: RGB = setting?.rim ?? [1.93, .62, .19];
  const shaded = new Set<Mesh["geometry"]>();
  model.traverse(part => {
    if (!(part instanceof Mesh) || !(part.material instanceof MeshBasicMaterial)) return;
    const material = part.material;
    if (setting && material.name === setting.floor && !material.lightMap) bakeFloor(material, setting);
    if (shaded.has(part.geometry)) return;
    shaded.add(part.geometry);
    if (/^(DinnerChair|Upholstery|Garnet_seat)/.test(part.name)) {
      lightSeat(part, rim);
    } else if (part.parent?.userData.spellwakeBatchProps === true) {
      lightProps(part, material.name, rim);
    } else if (roomId === "deepforge") {
      shadeForge(part, material.name);
    }
  });
}
