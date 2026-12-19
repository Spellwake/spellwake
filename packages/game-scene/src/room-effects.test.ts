import { expect, test } from "bun:test";
import { BufferGeometry, Float32BufferAttribute, Group, Mesh, MeshBasicMaterial, ShaderLib, ShaderMaterial, Texture, type WebGLRenderer } from "three";
import { fitIslandOutlet } from "./island-outlet";
import { mountRoomEffects } from "./room-effects";

test("only the study adds two warm halos to each moving candle", async () => {
  for (const room of ["arcane-sanctum", "vampire-study"]) {
    const setting = new Group();
    setting.userData.spellwakeCandles = [[0, 0.1, 0, 0.04]];
    const effects = await mountRoomEffects(new Group().add(setting), async () => new Uint8Array(96 ** 3 * 4), room);
    const flame = setting.getObjectByName("Candle flame")!;
    expect(flame.children).toHaveLength(room === "vampire-study" ? 2 : 0);
    effects!.beginFrame(0);
    for (const halo of flame.children) {
      const material = (halo as Mesh).material as ShaderMaterial;
      expect(material.uniforms.strength!.value).toBeGreaterThan(0);
    }
    effects!.dispose();
  }
});

test("Floating Islands animates the falls and cloud sea without moving the table", async () => {
  const table = new Mesh();
  const island = new Group();
  island.userData.skyDrift = true;
  const falls = new Mesh(undefined, new MeshBasicMaterial());
  falls.userData.skyWater = true;
  const sea = new Mesh(undefined, new MeshBasicMaterial({ map: new Texture() }));
  sea.userData.skySea = true;
  island.add(falls);
  const model = new Group().add(table, island, sea);
  const effects = (await mountRoomEffects(model, undefined, "floating-islands"))!;
  const shader = { ...ShaderLib.basic, uniforms: {} } as Parameters<typeof falls.material.onBeforeCompile>[0];
  falls.material.onBeforeCompile(shader, {} as WebGLRenderer);
  expect(shader.fragmentShader).toContain("cascadeTime");
  expect(shader.vertexShader).toContain("smoothstep(.32, .72, fall)");
  expect(falls.material.forceSinglePass).toBe(true);
  effects.beginFrame(1);
  expect(shader.uniforms.cascadeTime?.value).toBe(1);
  expect(sea.material.map!.offset.x).toBeGreaterThan(0);
  expect(island.position.y).toBeGreaterThan(0);
  expect(table.position.y).toBe(0);
  effects.dispose();
});

test("the outlet clears the rim at every garden scale and follows its parent", async () => {
  for (const radius of [.033, .116]) {
    const island = new Group();
    island.userData.skyDrift = true;
    const stream = new Mesh(new BufferGeometry(), new MeshBasicMaterial());
    stream.userData.skyWater = true;
    const positions = new Float32BufferAttribute([
      -.2, .22, .65,  .2, .22, .65,
      -.2, .06, .90,  .2, .06, .90,
      -.1, -2.30, .91, .1, -2.30, .91,
    ].map(v => v * radius), 3);
    stream.geometry.setAttribute("position", positions);
    stream.geometry.setAttribute("uv", new Float32BufferAttribute([0,0, 1,0, 0,.25, 1,.25, 0,1, 1,1], 2));
    const bank = new Mesh(new BufferGeometry(), new MeshBasicMaterial({ name: "Spring pasture" }));
    const moss = new Float32BufferAttribute([0,.28,.95, .8,.28,.95].map(v => v * radius), 3);
    bank.geometry.setAttribute("position", moss);
    island.add(bank, stream);
    const effects = await mountRoomEffects(new Group().add(island), undefined, "floating-islands");
    expect(moss.getY(0)).toBeLessThan(positions.getY(0));
    expect(moss.getY(1)).toBeCloseTo(.28 * radius);
    expect(positions.getZ(2)).toBeGreaterThan(radius);
    expect(positions.getZ(4) - .0012).toBeGreaterThan(radius);
    expect(stream.geometry.boundingBox!.max.z).toBeGreaterThan(radius);
    const outlet = positions.array.slice();
    fitIslandOutlet(island);
    expect(positions.array).toEqual(outlet);
    for (const t of [0, Math.PI / 1.12, 3 * Math.PI / 1.12]) {
      effects?.beginFrame(t);
      island.updateMatrixWorld();
      expect(bank.matrixWorld.equals(stream.matrixWorld)).toBe(true);
    }
    effects?.dispose();
  }
});

function prop(kind: string) {
  const pivot = new Group();
  pivot.userData.spellwakeMotion = kind;
  pivot.add(new Mesh());
  return pivot;
}

test("the lava channel advances independently of the frame rate without moving the stone", async () => {
  const flow = prop("lava");
  const mesh = flow.children[0] as Mesh;
  const material = mesh.material as MeshBasicMaterial;
  const effects = (await mountRoomEffects(new Group().add(new Group().add(flow))))!;
  const shader = { uniforms: {}, fragmentShader: "#include <map_fragment>" } as Parameters<typeof material.onBeforeCompile>[0];
  material.onBeforeCompile(shader, {} as Parameters<typeof material.onBeforeCompile>[1]);
  const time = shader.uniforms.lavaTime!;
  effects.beginFrame(19.75);
  expect(time.value).toBe(19.75);
  effects.beginFrame(0);
  expect(time.value).toBe(0);
  expect(flow.position.length()).toBe(0);
  expect(mesh.position.length()).toBe(0);
  effects.dispose();
});

test("the star and planets turn around a fixed pivot and return to their rest pose", async () => {
  const star = prop("star");
  const carriage = prop("orrery");
  const model = new Group().add(new Group().add(star, carriage));
  const effects = (await mountRoomEffects(model))!;
  effects.beginFrame(0);
  const material = (star.children[0] as Mesh).material as MeshBasicMaterial;
  const initial = material.color.clone();
  effects.beginFrame(18.75);
  expect(carriage.rotation.y).toBeCloseTo(-Math.PI / 8);
  expect(star.rotation.y).toBeGreaterThan(0);
  expect(material.color.equals(initial)).toBeFalse();
  effects.beginFrame(0);
  expect(material.color.equals(initial)).toBeTrue();
  expect(star.rotation.y).toBeCloseTo(0);
  expect(carriage.rotation.y).toBeCloseTo(0);
});

test("the droplet detaches, accelerates into the receiver, and leaves a fading wave", async () => {
  const drop = prop("drop");
  const model = new Group().add(new Group().add(drop));
  const effects = (await mountRoomEffects(model))!;
  const bead = drop.children[0]!;
  const surface = drop.getObjectByName("Receiver") as Mesh;
  const impact = (surface.material as ShaderMaterial).uniforms.impact!;
  effects.beginFrame(.85);
  const start = bead.position.y;
  effects.beginFrame(.93);
  const mid = bead.position.y;
  effects.beginFrame(1);
  expect(mid).toBeLessThan(start);
  expect(mid - bead.position.y).toBeGreaterThan(start - mid);
  expect(bead.visible).toBeTrue();
  expect(impact.value).toBe(1);
  effects.beginFrame(1.04);
  expect(bead.visible).toBeFalse();
  expect(impact.value).toBeLessThan(.1);
  effects.beginFrame(1.55);
  expect(impact.value).toBe(1);
  effects.beginFrame(2.78);
  expect(bead.visible).toBeTrue();
});

test("rooms without animation stay idle and malformed fixtures fail before loading gas", async () => {
  const room = new Group().add(new Group());
  expect(await mountRoomEffects(room)).toBeUndefined();
  room.children[0]!.add(prop("unknown"));
  await expect(mountRoomEffects(room)).rejects.toThrow("Unknown room motion");
});

test("warm and cool lights share one flow volume and release it with the room", async () => {
  const setting = new Group();
  setting.userData.spellwakeSpiritLamps = [[.55, .05, .1, .043]];
  setting.userData.spellwakeCandles = [[-.55, .05, .1, .034]];
  let loads = 0;
  const effects = (await mountRoomEffects(new Group().add(setting), async () => {
    loads++;
    return new Uint8Array(96 ** 3 * 4);
  }))!;
  expect(loads).toBe(1);
  const candle = setting.getObjectByName("Candle flame") as Mesh;
  const lamp = setting.getObjectByName("Spirit flame") as Mesh;
  const cold = lamp.material as ShaderMaterial;
  const warm = candle.material as ShaderMaterial;
  expect(cold.defines.SPIRIT).toBe(1);
  expect(warm.defines.SPIRIT).toBeUndefined();
  expect(cold.uniforms.gas!.value).toBe(warm.uniforms.gas!.value);
  effects.beginFrame(5);
  expect(cold.uniforms.clock!.value).toBe(5);
  let releases = 0;
  warm.uniforms.gas!.value.addEventListener("dispose", () => releases++);
  effects.dispose();
  expect(releases).toBe(1);
});

test("cabin fittings move around fixed anchors during the swell", async () => {
  const compass = prop("compass");
  const lamp = prop("lantern");
  const setting = new Group().add(compass, lamp);
  const effects = (await mountRoomEffects(new Group().add(setting)))!;
  const center = lamp.position.clone();
  effects.beginFrame(0);
  const angle = compass.rotation.y;
  effects.beginFrame(9);
  expect(lamp.rotation.z).not.toBeCloseTo(0);
  expect(compass.rotation.y).not.toBeCloseTo(angle);
  expect(lamp.position.equals(center)).toBeTrue();
  expect(setting.rotation.y).toBe(0);
  effects.dispose();
});

test("the full hourglass clears the table, turns over and drains downwards on both ends", async () => {
  const cage = prop("hourglass");
  cage.position.set(.469, .067, -.093);
  function insert(role: string) {
    const mesh = new Mesh();
    mesh.userData.hourglassPart = role;
    cage.add(mesh);
    return mesh;
  }
  const upper = insert("upper");
  const lower = insert("lower");
  const stream = insert("sand");
  const glass = insert("glass");
  const setting = new Group().add(cage);
  const effects = (await mountRoomEffects(new Group().add(setting)))!;
  const fraction = (mesh: Mesh) => (mesh.material as ShaderMaterial).uniforms.fill!.value;
  const start = cage.position.clone();
  const glassMaterial = glass.material as ShaderMaterial;
  expect(glassMaterial.transparent).toBeTrue();
  expect(glassMaterial.depthWrite).toBeFalse();
  for (const cycle of [0, 1, 2, 11, 287]) {
    const inverted = cycle % 2 === 1;
    const offset = cycle * 300;
    const from = inverted ? lower : upper;
    const to = inverted ? upper : lower;
    effects.beginFrame(offset + (cycle === 0 ? 75 : 97.5));
    expect(fraction(from)).toBeCloseTo(.75);
    expect(fraction(to)).toBeCloseTo(.25);
    expect(stream.visible).toBeTrue();
    expect(Math.cos(stream.rotation.z + cage.rotation.z)).toBeCloseTo(1);
    effects.beginFrame(offset + 299.99);
    expect(from.visible).toBeTrue();
    expect(stream.visible).toBeTrue();
    expect(cage.position.equals(start)).toBeTrue();
    effects.beginFrame(offset + 300);
    expect(fraction(from)).toBe(0);
    effects.beginFrame(offset + 300.25);
    expect(from.visible).toBeFalse();
    expect(fraction(to)).toBe(1);
    expect(stream.visible).toBeFalse();
    expect(cage.position.equals(start)).toBeTrue();
    for (let i = 0; i < 150; i++) {
      effects.beginFrame(offset + 300.34 + i * .197);
      const angle = cage.rotation.z;
      const extent = .066 * Math.abs(Math.cos(angle)) + .0442 * Math.abs(Math.sin(angle));
      expect(cage.position.y - extent).toBeGreaterThan(0);
      expect(stream.visible).toBeFalse();
      expect(from.visible).toBeFalse();
    }
    effects.beginFrame(offset + 315);
    expect(Math.abs(Math.sin(cage.rotation.z))).toBeCloseTo(1);
    effects.beginFrame(offset + 329.95);
    expect(Math.cos(cage.rotation.z)).toBeCloseTo(inverted ? 1 : -1);
    expect(cage.position.equals(start)).toBeTrue();
    expect(setting.rotation.z).toBe(0);
  }
  effects.beginFrame(630);
  expect(cage.rotation.z).toBe(0);
  expect(fraction(upper)).toBe(1);
  effects.dispose();
});

test("the Loft gear train meshes and the three hands advance at clock rates", async () => {
  const hour = prop("clock-hour"), minute = prop("clock-minute"), second = prop("clock-second");
  const drive = prop("clock-drive"), pinion = prop("clock-pinion"), balance = prop("clock-balance");
  const rig = new Group().add(hour, minute, second, drive, pinion, balance);
  const effects = (await mountRoomEffects(new Group().add(rig)))!;
  effects.beginFrame(0);
  const initial = [hour, minute, second].map(node => node.rotation.y);
  effects.beginFrame(3);
  expect(balance.rotation.y).toBeCloseTo(.06);
  effects.beginFrame(15);
  expect(drive.rotation.y).toBeCloseTo(-Math.PI / 8);
  expect(pinion.rotation.y * 20).toBeCloseTo(-drive.rotation.y * 32);
  for (const [i, node] of [hour, minute, second].entries()) {
    const advance = (initial[i]! - node.rotation.y + 2 * Math.PI) % (2 * Math.PI);
    expect(advance).toBeCloseTo(2 * Math.PI * 15 / [43200, 3600, 60][i]!, 6);
  }
  effects.dispose();
});

test("ambient props move gently, including across former tick boundaries", async () => {
  const props = [
    "clock-balance", "clock-drive", "clock-pinion", "clock-second",
    "compass", "lantern", "orrery", "star",
  ].map(kind => prop(kind));
  const effects = (await mountRoomEffects(new Group().add(new Group().add(...props))))!;
  effects.beginFrame(0);
  const previous = props.map(node => node.quaternion.clone());
  for (let frame = 1; frame <= 600; frame++) {
    effects.beginFrame(frame / 30);
    props.forEach((node, i) => {
      // Even the second hand should move no faster than six degrees per second.
      expect(previous[i]!.angleTo(node.quaternion) * 30).toBeLessThan(.106);
      previous[i]!.copy(node.quaternion);
    });
  }
  effects.dispose();
});
