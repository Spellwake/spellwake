import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import {
  ALL_COSMETIC_DICE_3D_SPECS,
  buildDice3DAssembly,
  resolveDice3DSpec,
  type BuiltDice3DAssembly,
  type CosmeticDice3DSpec,
} from "./cosmetic-dice-3d";

/**
 * Any canonical 3D dice cosmetic ID (from `ALL_COSMETIC_DICE_3D_SPECS`) or
 * legacy tabletop dice style alias (`cream`, `charcoal`, `obsidian-ember`, `gold-relic`).
 */
export type TabletopDiceStyle =
  | "cream"
  | "charcoal"
  | "obsidian-ember"
  | "gold-relic"
  | (string & {});

export type TabletopDeckBoxColor = "W" | "U" | "B" | "R" | "G";

const LEATHER_COLOR_BY_MANA: Record<TabletopDeckBoxColor, number> = {
  W: 0xc9b999,
  U: 0x203552,
  B: 0x1e1d24,
  R: 0x5c1f20,
  G: 0x213d29,
};

function resolveDeckBoxTint(
  colors: readonly TabletopDeckBoxColor[] | undefined,
): number {
  if (!colors || colors.length === 0) return 0x2b2622;
  if (colors.length >= 3) return 0x6e532b;
  if (colors.length === 1) return LEATHER_COLOR_BY_MANA[colors[0]!] ?? 0x2b2622;
  const a = new THREE.Color(LEATHER_COLOR_BY_MANA[colors[0]!] ?? 0x2b2622);
  const b = new THREE.Color(LEATHER_COLOR_BY_MANA[colors[1]!] ?? 0x2b2622);
  return a.lerp(b, 0.5).getHex();
}

function resolveTabletopDiceSpec(
  style: TabletopDiceStyle | undefined,
): CosmeticDice3DSpec {
  return (
    resolveDice3DSpec(style) ??
    ALL_COSMETIC_DICE_3D_SPECS[0]!
  );
}

export type TabletopPropsOptions = {
  assetBaseUrl?: string | undefined;
  deckBoxColors?: readonly TabletopDeckBoxColor[] | undefined;
  diceStyle?: TabletopDiceStyle | undefined;
  onUpdate?: (() => void) | undefined;
};

type TumbleAnim = {
  active: boolean;
  age: number;
  duration: number;
  startPos: THREE.Vector3;
  peakY: number;
  spinAxis: THREE.Vector3;
  totalSpin: number;
  endQuat: THREE.Quaternion;
};

/**
 * Real approved 3D tabletop props seated cleanly beside the viewer's playmat:
 * - Unified 3D Leather Deck Box (`models/deck-box-leather.glb` + PBR leather maps)
 * - Tactile 3D Polyhedral d20 + Milled d2 Coin with live physics-style roll/flip animations
 */
export type TabletopDieSides = 4 | 6 | 8 | 10 | 12 | 20;

export class TabletopPropsRig {
  readonly group = new THREE.Group();
  private readonly deckBoxAnchor = new THREE.Group();
  private readonly diceAnchor = new THREE.Group();
  private readonly d20Mesh = new THREE.Group();
  private readonly dieMeshes = new Map<TabletopDieSides, THREE.Group>();
  private readonly coinGroup = new THREE.Group();
  private diceAssembly: BuiltDice3DAssembly | null = null;
  private activeDiceSpecId = "";
  private diceAnimPhase = 0;
  private readonly ownedGeos: THREE.BufferGeometry[] = [];
  private readonly ownedMats: THREE.Material[] = [];
  private readonly ownedTex: THREE.Texture[] = [];
  private leatherMats: THREE.MeshStandardMaterial[] = [];
  private deckBoxLoaded = false;
  private disposed = false;
  private reducedMotion = false;
  private fastMode = false;
  private readonly d20BasePos = new THREE.Vector3(0, 0.56, 0);
  private readonly coinBasePos = new THREE.Vector3(1.18, 0.08, 0.36);
  private d20Linger = 0;
  private coinLinger = 0;

  private d20Anim: TumbleAnim = {
    active: false,
    age: 0,
    duration: 0.82,
    startPos: new THREE.Vector3(),
    peakY: 3.1,
    spinAxis: new THREE.Vector3(1, 0.7, 0.4).normalize(),
    totalSpin: Math.PI * 6,
    endQuat: new THREE.Quaternion(),
  };

  private coinAnim: TumbleAnim = {
    active: false,
    age: 0,
    duration: 0.88,
    startPos: new THREE.Vector3(),
    peakY: 4.0,
    spinAxis: new THREE.Vector3(1, 0.15, 0.08).normalize(),
    totalSpin: Math.PI * 8,
    endQuat: new THREE.Quaternion(),
  };

  private readonly onUpdate?: (() => void) | undefined;

  constructor(options: TabletopPropsOptions) {
    this.group.name = "spellwake-tabletop-props";
    this.onUpdate = options.onUpdate;
    this.group.add(this.deckBoxAnchor, this.diceAnchor);
    // Keep idle props hidden on the playmat so no gray box or loose dice/coin
    // obstructs cards; d20 and coin appear transiently during active rolls/flips.
    this.group.visible = false;
    this.deckBoxAnchor.visible = false;
    this.diceAnchor.visible = false;

    // Default placement near the outer right corner of the viewer's playmat; refined dynamically from playmat bounds.
    this.deckBoxAnchor.position.set(13.6, 0.02, 7.6);
    this.deckBoxAnchor.rotation.y = -0.34;
    this.diceAnchor.position.set(-12.4, 0.02, 8.8);

    this.d20Mesh.position.copy(this.d20BasePos);
    this.d20Mesh.rotation.set(0.32, 0.48, 0.14);
    this.diceAnchor.add(this.d20Mesh);

    this.coinGroup.position.copy(this.coinBasePos);
    this.diceAnchor.add(this.coinGroup);

    this.mountDiceSpec(resolveTabletopDiceSpec(options.diceStyle));

    this.loadUnifiedLeatherDeckBox(
      options.assetBaseUrl ?? "/",
      options.deckBoxColors,
    );
  }

  private mountDiceSpec(spec: CosmeticDice3DSpec): void {
    if (this.activeDiceSpecId === spec.id && this.diceAssembly) return;
    this.activeDiceSpecId = spec.id;

    this.d20Mesh.clear();
    this.dieMeshes.clear();
    this.coinGroup.clear();
    this.diceAssembly?.dispose();

    const assembly = buildDice3DAssembly(spec, {
      includeD6: true,
      includeCoin: true,
      includePolyhedralSet: true,
      d20Radius: 0.56,
      d6HalfSize: 0.34,
      coinRadius: 0.46,
      includeLights: false,
    });
    this.diceAssembly = assembly;
    const entries: ReadonlyArray<readonly [TabletopDieSides, THREE.Group | undefined]> = [
      [4, assembly.d4],
      [6, assembly.d6],
      [8, assembly.d8],
      [10, assembly.d10],
      [12, assembly.d12],
      [20, assembly.d20],
    ];
    for (const [sides, mesh] of entries) {
      if (!mesh) continue;
      mesh.visible = sides === 20;
      this.dieMeshes.set(sides, mesh);
      this.d20Mesh.add(mesh);
    }
    if (assembly.coin) {
      this.coinGroup.add(assembly.coin);
    }
  }

  private loadUnifiedLeatherDeckBox(
    assetBaseUrl: string,
    deckBoxColors?: readonly TabletopDeckBoxColor[],
  ): void {
    if (typeof window === "undefined") return;
    const prefix = assetBaseUrl.endsWith("/")
      ? assetBaseUrl
      : `${assetBaseUrl}/`;
    const glbUrl = `${prefix}models/deck-box-leather.glb`;
    const loader = new GLTFLoader();
    const texLoader = new THREE.TextureLoader();
    texLoader.setCrossOrigin("anonymous");

    const tintHex = resolveDeckBoxTint(deckBoxColors);

    const loadMap = (
      relPath: string,
      isSrgb: boolean,
    ): THREE.Texture => {
      const tex = texLoader.load(`${prefix}${relPath}`, () => {
        if (!this.disposed) this.onUpdate?.();
      });
      tex.colorSpace = isSrgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
      tex.wrapS = THREE.RepeatWrapping;
      tex.wrapT = THREE.RepeatWrapping;
      tex.repeat.set(2, 2);
      this.ownedTex.push(tex);
      return tex;
    };

    try {
      loader.load(
        glbUrl,
        (gltf) => {
        if (this.disposed) return;
        const root = gltf.scene;
        const colorMap = loadMap("materials/leather-color.jpg", true);
        const normalMap = loadMap("materials/leather-normal.jpg", false);
        const roughMap = loadMap("materials/leather-roughness.jpg", false);

        const leatherMat = new THREE.MeshStandardMaterial({
          color: tintHex,
          map: colorMap,
          normalMap,
          normalScale: new THREE.Vector2(0.55, 0.55),
          roughnessMap: roughMap,
          roughness: 0.74,
          metalness: 0.08,
        });
        this.ownedMats.push(leatherMat);
        this.leatherMats.push(leatherMat);

        root.traverse((child) => {
          if (!(child instanceof THREE.Mesh)) return;
          child.castShadow = true;
          child.receiveShadow = true;
          const orig = child.material;
          const origName =
            !Array.isArray(orig) && orig && "name" in orig
              ? String(orig.name).toLowerCase()
              : "";
          // Preserve metal clasps/magnets if explicitly named; apply PBR oiled leather to body meshes.
          if (
            origName.includes("metal") ||
            origName.includes("brass") ||
            origName.includes("clasp")
          ) {
            return;
          }
          child.material = leatherMat;
        });

        // Normalize model scale so the leather deck box sits at realistic physical tabletop scale (~3.4 units tall)
        const box = new THREE.Box3().setFromObject(root);
        const size = new THREE.Vector3();
        const center = new THREE.Vector3();
        box.getSize(size);
        box.getCenter(center);
        const maxDim = Math.max(size.x, size.y, size.z, 0.001);
        const scale = 3.3 / maxDim;
        root.scale.setScalar(scale);
        root.position.set(
          -center.x * scale,
          -box.min.y * scale,
          -center.z * scale,
        );

        this.deckBoxAnchor.clear();
        this.deckBoxAnchor.add(root);
        this.deckBoxLoaded = true;
        this.onUpdate?.();
      },
      undefined,
        () => {
          // Silently skip in headless/test environments without the GLB asset server.
          this.deckBoxLoaded = false;
        },
      );
    } catch {
      this.deckBoxLoaded = false;
    }
  }

  /** Position the props relative to the viewer's playmat without showing idle clutter. */
  alignToViewerPlaymat(
    cx: number,
    cz: number,
    halfW: number,
    halfH: number,
    visible: boolean,
  ): void {
    // Keep the idle deck box and dice hidden on the playmat; dice/coin reveal only while rolling/flipping.
    this.group.visible = visible && this.hasActive;
    if (!visible) return;
    this.deckBoxAnchor.position.set(
      cx + halfW - 1.65,
      0.085,
      cz + halfH - 1.35,
    );
    this.diceAnchor.position.set(
      cx + halfW - 4.15,
      0.085,
      cz + halfH - 0.95,
    );
  }

  configure(options: { reducedMotion: boolean; fastMode: boolean }): void {
    this.reducedMotion = options.reducedMotion;
    this.fastMode = options.fastMode;
  }

  setDeckBoxColors(colors: readonly TabletopDeckBoxColor[] | undefined): void {
    const tintHex = resolveDeckBoxTint(colors);
    for (const mat of this.leatherMats) {
      mat.color.setHex(tintHex);
      mat.needsUpdate = true;
    }
    if (this.deckBoxLoaded) this.onUpdate?.();
  }

  setDiceStyle(style: TabletopDiceStyle): void {
    this.mountDiceSpec(resolveTabletopDiceSpec(style));
    this.onUpdate?.();
  }

  getActiveDiceSpecId(): string {
    return this.activeDiceSpecId;
  }

  /** Trigger a grounded 3D polyhedral die roll (d4, d6, d8, d10, d12, or d20) on the tabletop. */
  rollDie(sides: TabletopDieSides = 20, seedValue?: number): number {
    const result =
      seedValue !== undefined
        ? Math.min(sides, Math.max(1, Math.round(seedValue)))
        : 1 + Math.floor(Math.random() * sides);
    for (const [dieSides, mesh] of this.dieMeshes.entries()) {
      mesh.visible = dieSides === sides;
    }
    this.group.visible = true;
    this.diceAnchor.visible = true;
    this.d20Mesh.visible = true;
    this.d20Linger = this.fastMode ? 0.8 : 1.5;
    if (this.reducedMotion) {
      this.d20Mesh.rotation.set(result * 0.55, result * 0.85, 0.2);
      this.onUpdate?.();
      return result;
    }
    this.d20Anim = {
      active: true,
      age: 0,
      duration: this.fastMode ? 0.38 : 0.84,
      startPos: this.d20BasePos.clone(),
      peakY: this.fastMode ? 2.1 : 3.2,
      spinAxis: new THREE.Vector3(
        0.8 + (result % 3) * 0.25,
        0.55 + (result % 5) * 0.12,
        0.35,
      ).normalize(),
      totalSpin: Math.PI * (this.fastMode ? 4 : 7) + result * 0.31,
      endQuat: new THREE.Quaternion().setFromEuler(
        new THREE.Euler(result * 0.61, result * 0.92, (result % 4) * 0.35),
      ),
    };
    this.onUpdate?.();
    return result;
  }

  /** Trigger a grounded 3D d20 roll animation on the tabletop. Returns the rolled value (1..20). */
  rollD20(seedValue?: number): number {
    return this.rollDie(20, seedValue);
  }

  /** Trigger a grounded 3D d2 coin flip animation on the tabletop. Returns "heads" or "tails". */
  flipCoin(forced?: "heads" | "tails"): "heads" | "tails" {
    const side = forced ?? (Math.random() < 0.5 ? "heads" : "tails");
    const targetRotX = side === "heads" ? 0 : Math.PI;
    this.group.visible = true;
    this.diceAnchor.visible = true;
    this.coinGroup.visible = true;
    this.coinLinger = this.fastMode ? 0.8 : 1.5;
    if (this.reducedMotion) {
      this.coinGroup.rotation.set(targetRotX, 0.25, 0);
      this.onUpdate?.();
      return side;
    }
    this.coinAnim = {
      active: true,
      age: 0,
      duration: this.fastMode ? 0.42 : 0.9,
      startPos: this.coinBasePos.clone(),
      peakY: this.fastMode ? 2.8 : 4.2,
      spinAxis: new THREE.Vector3(1, 0.12, 0.06).normalize(),
      totalSpin: Math.PI * (side === "heads" ? 8 : 9),
      endQuat: new THREE.Quaternion().setFromEuler(
        new THREE.Euler(targetRotX, 0.3, 0),
      ),
    };
    this.onUpdate?.();
    return side;
  }

  get hasActive(): boolean {
    return (
      this.d20Anim.active ||
      this.coinAnim.active ||
      this.d20Linger > 0 ||
      this.coinLinger > 0
    );
  }

  getDiceWorldPosition(): { x: number; z: number } {
    const v = new THREE.Vector3();
    this.d20Mesh.getWorldPosition(v);
    return { x: v.x, z: v.z };
  }

  getCoinWorldPosition(): { x: number; z: number } {
    const v = new THREE.Vector3();
    this.coinGroup.getWorldPosition(v);
    return { x: v.x, z: v.z };
  }

  step(dt: number): void {
    this.stepTumble(this.d20Anim, this.d20Mesh, this.d20BasePos, dt);
    this.stepTumble(this.coinAnim, this.coinGroup, this.coinBasePos, dt);
    if (!this.d20Anim.active && this.d20Linger > 0) {
      this.d20Linger = Math.max(0, this.d20Linger - dt);
      if (this.d20Linger === 0) this.d20Mesh.visible = false;
    }
    if (!this.coinAnim.active && this.coinLinger > 0) {
      this.coinLinger = Math.max(0, this.coinLinger - dt);
      if (this.coinLinger === 0) this.coinGroup.visible = false;
    }
    const anyDiceVisible =
      this.d20Anim.active ||
      this.coinAnim.active ||
      this.d20Linger > 0 ||
      this.coinLinger > 0;
    if (anyDiceVisible && this.diceAssembly) {
      this.diceAnimPhase = (this.diceAnimPhase + dt * 1.4) % (Math.PI * 2);
      this.diceAssembly.animate(this.diceAnimPhase, this.d20Mesh.quaternion);
    }
    this.diceAnchor.visible = anyDiceVisible;
    this.group.visible = anyDiceVisible;
  }

  private stepTumble(
    anim: TumbleAnim,
    target: THREE.Object3D,
    basePos: THREE.Vector3,
    dt: number,
  ): void {
    if (!anim.active) return;
    anim.age += dt;
    const t = Math.min(1, anim.age / anim.duration);
    // Primary parabolic arc (0..0.72) + crisp damped secondary bounce (0.72..1.0)
    let liftY = 0;
    if (t < 0.72) {
      const u = t / 0.72;
      liftY = 4 * u * (1 - u) * anim.peakY;
    } else {
      const u = (t - 0.72) / 0.28;
      liftY = 4 * u * (1 - u) * (anim.peakY * 0.2);
    }
    const lateralArc = Math.sin(t * Math.PI) * 0.42;
    target.position.set(basePos.x + lateralArc, basePos.y + liftY, basePos.z);

    if (t < 0.92) {
      const spinAngle = anim.totalSpin * (1 - Math.pow(1 - t, 1.9));
      target.quaternion.setFromAxisAngle(anim.spinAxis, spinAngle);
    } else {
      const settle = (t - 0.92) / 0.08;
      target.quaternion.slerp(anim.endQuat, settle);
    }

    if (t >= 1) {
      anim.active = false;
      target.position.copy(basePos);
      target.quaternion.copy(anim.endQuat);
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.group.removeFromParent();
    this.diceAssembly?.dispose();
    this.diceAssembly = null;
    for (const g of this.ownedGeos) g.dispose();
    for (const m of this.ownedMats) m.dispose();
    for (const t of this.ownedTex) t.dispose();
    this.leatherMats = [];
  }
}
