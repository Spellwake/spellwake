import * as THREE from "../packages/sealed-products/node_modules/three";
import {
  SEALED_MODEL_CATALOG,
  buildSealedProductModel,
  configureProductStudioLights,
  frameProduct,
  productRestAngles,
  openingMotion,
  renderSealedProductStill,
  type SealedProductModelKind,
  type SealedProductSkin,
  type SealedSurfaceFinish,
} from "../packages/sealed-products/src/index";
import {
  mountFoilCardStage,
  type CardBorderColor,
  type FoilCardHandle,
  type FoilFinishId,
  type NeonInkColor,
  type PatternFoilKind,
} from "../packages/booster-pack/src/foil-card-stage";
import type { PackThickness, PackTier } from "../packages/booster-pack/src/index";

type FoilShowcaseEntry = {
  readonly id: string;
  readonly label: string;
  readonly sub: string;
  readonly finish: FoilFinishId;
  readonly cardUrl: string;
  readonly neonColor?: NeonInkColor;
  readonly patternKind?: PatternFoilKind;
  readonly serialNumber?: string | null;
  readonly borderColor?: CardBorderColor;
  readonly squareCorners?: boolean;
  readonly isNew?: boolean;
};

type VariantShowcaseEntry = {
  readonly id: string;
  readonly label: string;
  readonly sub: string;
  readonly modelKind: SealedProductModelKind;
  readonly packCount?: number;
  readonly packThickness?: PackThickness;
  readonly packTier?: PackTier;
  readonly finish?: SealedSurfaceFinish;
  readonly badge: string;
  readonly contents: string;
};

type ActiveSelection =
  | { kind: "sealed"; modelKind: SealedProductModelKind; variantId?: string }
  | { kind: "foil"; entryId: string };

interface PalettePreset {
  readonly id: string;
  readonly label: string;
  readonly setCode: string;
  readonly title: string;
  readonly primaryColor: number;
  readonly accentColor: number;
  readonly trimColor: number;
  readonly artUrl: string;
  readonly secondaryArtUrl: string;
  readonly symbolUrl: string;
}

const PALETTE_PRESETS: readonly PalettePreset[] = [
  {
    id: "fdn",
    label: "Foundations",
    setCode: "FDN",
    title: "Foundations",
    primaryColor: 0x162442,
    accentColor: 0xe5b84b,
    trimColor: 0x0b101d,
    artUrl:
      "https://cards.scryfall.io/art_crop/front/7/a/7a69a618-d588-4745-8ede-0ff0a9f356f1.jpg?1783909092",
    secondaryArtUrl:
      "https://cards.scryfall.io/art_crop/front/c/b/cb28d217-795e-4320-a032-cd713f7ecc8a.jpg?1783909073",
    symbolUrl: "https://svgs.scryfall.io/sets/fdn.svg",
  },
  {
    id: "mh3",
    label: "Modern Horizons 3",
    setCode: "MH3",
    title: "Modern Horizons 3",
    primaryColor: 0x24163c,
    accentColor: 0xd4a4ff,
    trimColor: 0x11091f,
    artUrl:
      "https://cards.scryfall.io/art_crop/front/b/9/b914bfd9-5be3-4459-a68a-9b3ea2747bbc.jpg?1783911308",
    secondaryArtUrl:
      "https://cards.scryfall.io/art_crop/front/d/0/d0d33d52-3d28-4635-b985-51e126289259.jpg?1783930136",
    symbolUrl: "https://svgs.scryfall.io/sets/mh3.svg",
  },
  {
    id: "blb",
    label: "Bloomburrow",
    setCode: "BLB",
    title: "Bloomburrow",
    primaryColor: 0x163322,
    accentColor: 0xe6bc68,
    trimColor: 0x0b1a11,
    artUrl:
      "https://cards.scryfall.io/art_crop/front/b/e/be6627fd-729d-44f2-b6bf-5299f49d1e3d.jpg?1783910794",
    secondaryArtUrl:
      "https://cards.scryfall.io/art_crop/front/3/4/3462a3d0-5552-49fa-9eb7-100960c55891.jpg?1791803810",
    symbolUrl: "https://svgs.scryfall.io/sets/blb.svg",
  },
  {
    id: "dsk",
    label: "Duskmourn",
    setCode: "DSK",
    title: "Duskmourn",
    primaryColor: 0x36111c,
    accentColor: 0xe38c7c,
    trimColor: 0x16070c,
    artUrl:
      "https://cards.scryfall.io/art_crop/front/7/7/7740ff55-67bb-409e-90f7-2c2c8b8c770a.jpg?1783909475",
    secondaryArtUrl:
      "https://cards.scryfall.io/art_crop/front/e/f/efbb7256-9337-4183-8bda-a419f3f2c501.jpg?1783907977",
    symbolUrl: "https://svgs.scryfall.io/sets/dsk.svg",
  },
  {
    id: "isd",
    label: "Innistrad",
    setCode: "ISD",
    title: "Innistrad",
    primaryColor: 0x1b2230,
    accentColor: 0xcbd8ec,
    trimColor: 0x0c1018,
    artUrl:
      "https://cards.scryfall.io/art_crop/front/e/f/efbb7256-9337-4183-8bda-a419f3f2c501.jpg?1783907977",
    secondaryArtUrl:
      "https://cards.scryfall.io/art_crop/front/9/2/92613468-205e-488b-930d-11908477e9f8.jpg?1783928202",
    symbolUrl: "https://svgs.scryfall.io/sets/isd.svg",
  },
];

const VARIANT_SHOWCASES: readonly VariantShowcaseEntry[] = [
  {
    id: "pouch_slim",
    label: "Slim Micro / Promo Pouch",
    sub: "3-5 cards (Epilogue, Beyond, WPN Promo Pack)",
    modelKind: "booster_pack",
    packThickness: "slim",
    packTier: "play",
    finish: "collector_foil",
    badge: "PROMO PACK",
    contents: "3-5 MAGIC CARDS · SLIM FOIL POUCH",
  },
  {
    id: "pouch_standard",
    label: "Standard Play Booster Pouch",
    sub: "14-15 cards (Play, Draft, Set Booster)",
    modelKind: "booster_pack",
    packThickness: "standard",
    packTier: "play",
    finish: "satin",
    badge: "PLAY BOOSTER",
    contents: "14 MAGIC CARDS",
  },
  {
    id: "pouch_thick",
    label: "Thick Collector / Theme Pouch",
    sub: "20-35 cards (Theme, Jumpstart, Collector)",
    modelKind: "booster_pack",
    packThickness: "thick",
    packTier: "collector",
    finish: "collector_foil",
    badge: "COLLECTOR BOOSTER",
    contents: "15-35 MAGIC CARDS · THICK POUCH",
  },
  {
    id: "pouch_vintage",
    label: "Vintage 1993 Antique Pouch",
    sub: "Alpha / Beta / Arabian Nights antique wrapper",
    modelKind: "booster_pack",
    packThickness: "standard",
    packTier: "vintage",
    finish: "matte",
    badge: "VINTAGE BOOSTER",
    contents: "15 MAGIC CARDS · 1993 EDITION",
  },
  {
    id: "box_12",
    label: "12-Pack Collector Display",
    sub: "Compact 2-row x 6-pack display silhouette",
    modelKind: "booster_box",
    packCount: 12,
    packThickness: "thick",
    packTier: "collector",
    finish: "collector_foil",
    badge: "COLLECTOR DISPLAY",
    contents: "12 COLLECTOR BOOSTERS",
  },
  {
    id: "box_36",
    label: "36-Pack Play Display Box",
    sub: "Standard 3-row x 12-pack retail display",
    modelKind: "booster_box",
    packCount: 36,
    packThickness: "standard",
    packTier: "play",
    finish: "satin",
    badge: "PLAY BOOSTER DISPLAY",
    contents: "36 PLAY BOOSTERS",
  },
  {
    id: "box_60",
    label: "60-Pack Vintage Display Box",
    sub: "Oversized 4-row x 15-pack 1994 display",
    modelKind: "booster_box",
    packCount: 60,
    packThickness: "slim",
    packTier: "vintage",
    finish: "matte",
    badge: "VINTAGE 60-PACK DISPLAY",
    contents: "60 VINTAGE BOOSTERS",
  },
];

const CARD_ART = {
  bolt: "https://cards.scryfall.io/normal/front/7/7/77c6fa74-5543-42ac-9ead-0e890b188e99.jpg",
  niv: "https://cards.scryfall.io/normal/front/7/a/7a69a618-d588-4745-8ede-0ff0a9f356f1.jpg",
  liliana: "https://cards.scryfall.io/normal/front/c/b/cb28d217-795e-4320-a032-cd713f7ecc8a.jpg",
  emrakul: "https://cards.scryfall.io/normal/front/b/9/b914bfd9-5be3-4459-a68a-9b3ea2747bbc.jpg",
  valgavoth: "https://cards.scryfall.io/normal/front/7/7/7740ff55-67bb-409e-90f7-2c2c8b8c770a.jpg",
  mabel: "https://cards.scryfall.io/normal/front/b/e/be6627fd-729d-44f2-b6bf-5299f49d1e3d.jpg",
  solRing: "https://cards.scryfall.io/normal/front/8/2/82f1a8a3-7fdb-49a3-9649-b5c0b4755cd5.jpg",
};

const FOIL_SHOWCASES: readonly FoilShowcaseEntry[] = [
  {
    id: "double_rainbow",
    label: "Double Rainbow Serialized",
    sub: "Shader #10 · Counter-sweep + #042/500 Plaque",
    finish: "double_rainbow",
    cardUrl: CARD_ART.liliana,
    serialNumber: "042 / 500",
    isNew: true,
  },
  {
    id: "neon_pink",
    label: "Neon Ink (Pink)",
    sub: "Shader #8 · Fluorescent Edge Glow on Obsidian",
    finish: "neon_ink",
    neonColor: "pink",
    cardUrl: CARD_ART.valgavoth,
    isNew: true,
  },
  {
    id: "neon_rainbow",
    label: "Neon Ink (Rainbow)",
    sub: "Shader #8 · Chromatic Neon Cycle",
    finish: "neon_ink",
    neonColor: "rainbow",
    cardUrl: CARD_ART.emrakul,
    isNew: true,
  },
  {
    id: "pattern_compleat",
    label: "Pattern: Step-and-Compleat",
    sub: "Shader #9 · Embossed Phyrexian Lattice",
    finish: "pattern_foil",
    patternKind: "step_and_compleat",
    cardUrl: CARD_ART.valgavoth,
    isNew: true,
  },
  {
    id: "pattern_mana",
    label: "Pattern: Mana Foil",
    sub: "Shader #9 · WUBRG Medallion Lattice",
    finish: "pattern_foil",
    patternKind: "mana_foil",
    cardUrl: CARD_ART.niv,
    isNew: true,
  },
  {
    id: "pattern_dragonscale",
    label: "Pattern: Dragonscale",
    sub: "Shader #9 · Interlocking Metallic Scales",
    finish: "pattern_foil",
    patternKind: "dragonscale",
    cardUrl: CARD_ART.niv,
    isNew: true,
  },
  {
    id: "ced_square",
    label: "CED Gold Border + Square",
    sub: "Square-Corner Geometry + Gold Frame",
    finish: "nonfoil",
    borderColor: "gold",
    squareCorners: true,
    cardUrl: CARD_ART.solRing,
    isNew: true,
  },
  {
    id: "traditional",
    label: "Traditional Foil",
    sub: "Shader #1 · Prismatic Micro-Grating",
    finish: "traditional",
    cardUrl: CARD_ART.bolt,
  },
  {
    id: "etched",
    label: "Etched Foil",
    sub: "Shader #2 · Burnished Bronze Grit",
    finish: "etched",
    cardUrl: CARD_ART.solRing,
  },
  {
    id: "galaxy",
    label: "Galaxy Foil",
    sub: "Shader #3 · Cosmic Starfield & Bokeh",
    finish: "galaxy",
    cardUrl: CARD_ART.emrakul,
  },
  {
    id: "surge",
    label: "Surge Foil",
    sub: "Shader #4 · Liquid-Chrome S-Waves",
    finish: "surge",
    cardUrl: CARD_ART.mabel,
  },
  {
    id: "fractured",
    label: "Fractured Foil",
    sub: "Shader #5 · Dichroic Cut-Crystal Shards",
    finish: "fractured",
    cardUrl: CARD_ART.liliana,
  },
  {
    id: "halo",
    label: "Halo Foil",
    sub: "Shader #6 · Concentric Rings & Oil",
    finish: "halo",
    cardUrl: CARD_ART.mabel,
  },
  {
    id: "gilded",
    label: "Gilded Foil",
    sub: "Shader #7 · 24k Embossed Gold",
    finish: "gilded",
    cardUrl: CARD_ART.bolt,
  },
];

const NEW_SEALED_KINDS = new Set<SealedProductModelKind>([
  "secret_lair_bundle_box",
  "modern_tournament_pack",
]);

let selectedPreset: PalettePreset = PALETTE_PRESETS[2]!;
let selectedFinish: SealedSurfaceFinish = "satin";
let selectedPackCount = 36;
let selectedPackThickness: PackThickness = "standard";
let selectedPackTier: PackTier = "play";
let openProgress = 0;
let foilNeonColor: NeonInkColor = "pink";
let foilPatternKind: PatternFoilKind = "mana_foil";
let foilBorderColor: CardBorderColor = "black";
let foilSquareCorners = false;
let foilSerialNumber: string | null = null;
let foilCardOverrideUrl: string | null = null;
let active: ActiveSelection = { kind: "sealed", modelKind: "secret_lair_bundle_box" };
let openAnim: {
  from: number;
  to: number;
  startMs: number;
  durationMs: number;
} | null = null;

function setHeroOpenProgress(next: number): void {
  openProgress = Math.max(0, Math.min(1, next));
  currentHeroModel?.setOpenProgress?.(openProgress);
  const pct = document.getElementById("open-pct");
  if (pct) pct.textContent = `${Math.round(openProgress * 100)}%`;
  const slider = document.getElementById("open-slider") as HTMLInputElement | null;
  if (slider) slider.value = String(Math.round(openProgress * 100));
  if (currentHeroModel && active.kind === "sealed") {
    frameProduct(currentHeroModel.group, heroCamera);
    camDistance = heroCamera.position.z;
  }
}

function playOpeningAnimation(from: number, to: number): void {
  const kind = active.kind === "sealed" ? active.modelKind : "modern_deck_box";
  const baseDuration =
    kind !== "booster_pack" ? (openingMotion[kind]?.[0] ?? 1500) : 1300;
  const durationMs = to < from ? Math.round(baseDuration * 0.55) : baseDuration;
  setHeroOpenProgress(from);
  openAnim = {
    from,
    to,
    startMs: performance.now(),
    durationMs,
  };
  renderHeroControls();
}

function currentSkin(override?: Partial<SealedProductSkin>): SealedProductSkin {
  return {
    setCode: selectedPreset.setCode,
    title: selectedPreset.title,
    primaryColor: selectedPreset.primaryColor,
    accentColor: selectedPreset.accentColor,
    trimColor: selectedPreset.trimColor,
    finish: selectedFinish,
    artUrl: selectedPreset.artUrl,
    secondaryArtUrl: selectedPreset.secondaryArtUrl,
    symbolUrl: selectedPreset.symbolUrl,
    packTier: selectedFinish === "collector_foil" ? "collector" : selectedPackTier,
    packThickness: selectedPackThickness,
    packCount: selectedPackCount,
    ...override,
  };
}

// --- Shared Hero 360 Interactive PMREM Studio Stage ---
const heroHost = document.getElementById("hero-canvas-host") as HTMLDivElement;
const heroEyebrowEl = document.getElementById("hero-eyebrow") as HTMLElement;
const heroTitleEl = document.getElementById("hero-title") as HTMLElement;
const heroSubtitleEl = document.getElementById("hero-subtitle") as HTMLElement;
const heroControlsEl = document.getElementById("hero-controls") as HTMLElement;
const heroHintEl = document.getElementById("hero-hint") as HTMLElement;

const heroRenderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
heroRenderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
heroRenderer.outputColorSpace = THREE.SRGBColorSpace;
heroRenderer.toneMapping = THREE.ACESFilmicToneMapping;
heroRenderer.toneMappingExposure = 1.08;
heroRenderer.setClearColor(0x000000, 0);
heroHost.appendChild(heroRenderer.domElement);

const heroScene = new THREE.Scene();
configureProductStudioLights(heroScene, heroRenderer);

const ringGeo = new THREE.RingGeometry(1.16, 1.2, 64);
const ringMat = new THREE.MeshBasicMaterial({
  color: 0xe5b84b,
  transparent: true,
  opacity: 0.16,
  side: THREE.DoubleSide,
});
const pedestalRing = new THREE.Mesh(ringGeo, ringMat);
pedestalRing.rotation.x = -Math.PI / 2;
pedestalRing.position.y = -1.16;
heroScene.add(pedestalRing);

const heroCamera = new THREE.PerspectiveCamera(32, 1, 0.1, 40);
let camDistance = 4.3;
heroCamera.position.set(0, 0.16, camDistance);
heroCamera.lookAt(0, 0.08, 0);

let currentHeroModel: {
  group: THREE.Group;
  setOpenProgress?: (p: number) => void;
  dispose: () => void;
} | null = null;
let currentFoilHandle: FoilCardHandle | null = null;
let currentFoilWrap: HTMLDivElement | null = null;

let yaw = -0.28;
function startingPitch(selection: ActiveSelection): number {
  if (selection.kind !== "sealed") return 0.12;
  return productRestAngles(selection.modelKind)[0];
}
let pitch = startingPitch(active);
let spinPhase = 0;
let autoSpin = true;
let dragging = false;
let dragMoved = false;
let downX = 0;
let downY = 0;
let lastX = 0;
let lastY = 0;

function resizeHero() {
  const rect = heroHost.getBoundingClientRect();
  const w = Math.max(240, Math.floor(rect.width));
  const h = Math.max(240, Math.floor(rect.height));
  heroRenderer.setSize(w, h, false);
  heroRenderer.domElement.style.width = `${w}px`;
  heroRenderer.domElement.style.height = `${h}px`;
  heroCamera.aspect = w / h;
  heroCamera.updateProjectionMatrix();
}

heroHost.addEventListener("pointerdown", (e) => {
  if (active.kind === "foil") return;
  dragging = true;
  dragMoved = false;
  autoSpin = false;
  downX = e.clientX;
  downY = e.clientY;
  lastX = e.clientX;
  lastY = e.clientY;
  heroHost.setPointerCapture(e.pointerId);
});
heroHost.addEventListener("pointermove", (e) => {
  if (active.kind === "foil") {
    const rect = heroHost.getBoundingClientRect();
    const nx = ((e.clientX - rect.left) / Math.max(1, rect.width)) * 2 - 1;
    const ny = ((e.clientY - rect.top) / Math.max(1, rect.height)) * 2 - 1;
    currentFoilHandle?.setPointer(-ny * 0.85, nx * 0.85, true);
    return;
  }
  if (!dragging) return;
  const dx = e.clientX - lastX;
  const dy = e.clientY - lastY;
  if (Math.hypot(e.clientX - downX, e.clientY - downY) > 5) dragMoved = true;
  lastX = e.clientX;
  lastY = e.clientY;
  yaw += dx * 0.011;
  pitch = Math.max(-1.1, Math.min(1.1, pitch + dy * 0.011));
});
heroHost.addEventListener("pointerleave", () => {
  if (active.kind === "foil") {
    currentFoilHandle?.setPointer(0, 0, false);
  }
});
heroHost.addEventListener("pointerup", (e) => {
  if (!dragging) return;
  dragging = false;
  heroHost.releasePointerCapture(e.pointerId);
  if (!dragMoved && active.kind === "sealed") {
    if (openProgress >= 0.95) playOpeningAnimation(openProgress, 0);
    else playOpeningAnimation(0, 1);
  }
});
heroHost.addEventListener(
  "wheel",
  (e) => {
    if (active.kind === "foil") return;
    e.preventDefault();
    camDistance = Math.max(2.3, Math.min(6.8, camDistance + e.deltaY * 0.0025));
    heroCamera.position.set(0, 0.16, camDistance);
  },
  { passive: false },
);

function clearHeroStages() {
  if (currentHeroModel) {
    heroScene.remove(currentHeroModel.group);
    currentHeroModel.dispose();
    currentHeroModel = null;
  }
  if (currentFoilHandle) {
    currentFoilHandle.dispose();
    currentFoilHandle = null;
  }
  if (currentFoilWrap) {
    currentFoilWrap.remove();
    currentFoilWrap = null;
  }
}

function mountHeroModel() {
  clearHeroStages();

  if (active.kind === "foil") {
    heroRenderer.domElement.style.display = "none";
    const entry = FOIL_SHOWCASES.find((f) => f.id === active.entryId) ?? FOIL_SHOWCASES[0]!;
    const wrap = document.createElement("div");
    wrap.className = `foil-hero-wrap ${foilSquareCorners ? "square" : ""}`;
    heroHost.appendChild(wrap);
    currentFoilWrap = wrap;

    currentFoilHandle = mountFoilCardStage(wrap, {
      url: foilCardOverrideUrl ?? entry.cardUrl,
      finish: entry.finish,
      neonColor: foilNeonColor,
      patternKind: foilPatternKind,
      borderColor: foilBorderColor,
      squareCorners: foilSquareCorners,
      serialNumber: foilSerialNumber,
      canvasClassName: "foil-hero-canvas",
    });

    heroEyebrowEl.textContent = "Live WebGL2 Foil & Border Shader";
    heroTitleEl.textContent = entry.label;
    heroSubtitleEl.textContent = entry.sub;
    heroHintEl.textContent =
      "Move your cursor across the card to sweep specular foil light, holographic dispersion, and serial plaque reflections";
    renderHeroControls();
    highlightActiveCard();
    return;
  }

  heroRenderer.domElement.style.display = "block";
  heroEyebrowEl.textContent = "Interactive 3D Inspector";
  heroHintEl.textContent =
    "Click model (or Play Opening) to watch the animation · Drag to orbit 360° · Scroll to zoom";

  openAnim = null;
  const variant = active.variantId
    ? VARIANT_SHOWCASES.find((v) => v.id === active.variantId)
    : undefined;
  const meta = SEALED_MODEL_CATALOG.find((m) => m.kind === active.modelKind)!;
  const skin = variant
    ? currentSkin({
        ...(variant.packCount ? { packCount: variant.packCount } : {}),
        ...(variant.packThickness ? { packThickness: variant.packThickness } : {}),
        ...(variant.packTier ? { packTier: variant.packTier } : {}),
        ...(variant.finish ? { finish: variant.finish } : {}),
        retailBadgeOverride: variant.badge,
        contentsLineOverride: variant.contents,
      })
    : currentSkin();
  const model = buildSealedProductModel(active.modelKind, skin);
  model.setOpenProgress(openProgress);
  currentHeroModel = model;
  heroScene.add(model.group);
  void model.ready.then(() => {
    if (currentHeroModel !== model) return;
    frameProduct(model.group, heroCamera);
    camDistance = heroCamera.position.z;
  });
  heroTitleEl.textContent = variant
    ? `${selectedPreset.title} · ${variant.label}`
    : `${selectedPreset.title} ${meta.label}`;
  heroSubtitleEl.textContent = variant
    ? `${variant.sub} · ${variant.contents}`
    : `${meta.contentsLine} · Covers: ${meta.coversLines.map((l) => l.replace(/_/g, " ")).join(", ")}`;
  camDistance =
    active.modelKind === "booster_pack"
      ? 3.4
      : active.modelKind === "master_carton" || active.modelKind === "multiplayer_board_box"
        ? 4.6
        : 4.25;

  heroCamera.position.set(0, 0.16, camDistance);
  heroCamera.lookAt(0, 0.08, 0);
  renderHeroControls();
  highlightActiveCard();
}

function renderHeroControls() {
  heroControlsEl.innerHTML = "";

  if (active.kind === "foil") {
    const entry = FOIL_SHOWCASES.find((f) => f.id === active.entryId) ?? FOIL_SHOWCASES[0]!;
    if (entry.finish === "neon_ink") {
      const colors: NeonInkColor[] = [
        "pink",
        "blue",
        "green",
        "yellow",
        "red",
        "purple",
        "rainbow",
      ];
      for (const c of colors) {
        const btn = document.createElement("button");
        btn.className = `pill ${foilNeonColor === c ? "active" : ""}`;
        btn.textContent = `Neon: ${c}`;
        btn.onclick = () => {
          foilNeonColor = c;
          currentFoilHandle?.setFinish("neon_ink", { neonColor: c });
          renderHeroControls();
        };
        heroControlsEl.appendChild(btn);
      }
    }
    if (entry.finish === "pattern_foil") {
      const patterns: { id: PatternFoilKind; label: string }[] = [
        { id: "step_and_compleat", label: "Step-and-Compleat" },
        { id: "mana_foil", label: "Mana Foil" },
        { id: "dragonscale", label: "Dragonscale" },
        { id: "chocobo_track", label: "Chocobo Track" },
        { id: "singularity", label: "Singularity" },
        { id: "vault", label: "Vault" },
      ];
      for (const p of patterns) {
        const btn = document.createElement("button");
        btn.className = `pill ${foilPatternKind === p.id ? "active" : ""}`;
        btn.textContent = p.label;
        btn.onclick = () => {
          foilPatternKind = p.id;
          currentFoilHandle?.setFinish("pattern_foil", { patternKind: p.id });
          renderHeroControls();
        };
        heroControlsEl.appendChild(btn);
      }
    }

    const borders: CardBorderColor[] = ["black", "white", "silver", "gold", "borderless"];
    for (const b of borders) {
      const btn = document.createElement("button");
      btn.className = `pill ${foilBorderColor === b ? "active" : ""}`;
      btn.textContent = `Border: ${b}`;
      btn.onclick = () => {
        foilBorderColor = b;
        mountHeroModel();
      };
      heroControlsEl.appendChild(btn);
    }

    const cornerBtn = document.createElement("button");
    cornerBtn.className = `pill ${foilSquareCorners ? "active" : ""}`;
    cornerBtn.textContent = foilSquareCorners ? "Corners: Square (CED)" : "Corners: Rounded";
    cornerBtn.onclick = () => {
      foilSquareCorners = !foilSquareCorners;
      mountHeroModel();
    };
    heroControlsEl.appendChild(cornerBtn);

    const serialBtn = document.createElement("button");
    serialBtn.className = `pill ${foilSerialNumber ? "active" : ""}`;
    serialBtn.textContent = foilSerialNumber ? `Plaque: ${foilSerialNumber}` : "Add Serial Plaque";
    serialBtn.onclick = () => {
      foilSerialNumber = foilSerialNumber ? null : "042 / 500";
      mountHeroModel();
    };
    heroControlsEl.appendChild(serialBtn);

    const cardSwaps: readonly { label: string; url: string }[] = [
      { label: "Card: Bolt", url: CARD_ART.bolt },
      { label: "Card: Niv", url: CARD_ART.niv },
      { label: "Card: Liliana", url: CARD_ART.liliana },
      { label: "Card: Emrakul", url: CARD_ART.emrakul },
      { label: "Card: Valgavoth", url: CARD_ART.valgavoth },
      { label: "Card: Sol Ring", url: CARD_ART.solRing },
    ];
    const activeUrl = foilCardOverrideUrl ?? entry.cardUrl;
    for (const swap of cardSwaps) {
      const btn = document.createElement("button");
      btn.className = `pill ${activeUrl === swap.url ? "active" : ""}`;
      btn.textContent = swap.label;
      btn.onclick = () => {
        foilCardOverrideUrl = swap.url;
        mountHeroModel();
      };
      heroControlsEl.appendChild(btn);
    }
    return;
  }

  const playBtn = document.createElement("button");
  playBtn.className = "pill active";
  playBtn.textContent = openAnim
    ? "Animating…"
    : openProgress >= 0.95
      ? "Replay Opening"
      : "Play Opening";
  playBtn.onclick = () => {
    playOpeningAnimation(0, 1);
  };
  heroControlsEl.appendChild(playBtn);

  const closeBtn = document.createElement("button");
  closeBtn.className = "pill";
  closeBtn.textContent = "Close";
  closeBtn.onclick = () => {
    playOpeningAnimation(openProgress, 0);
  };
  heroControlsEl.appendChild(closeBtn);

  const spinBtn = document.createElement("button");
  spinBtn.className = `pill ${autoSpin ? "active" : ""}`;
  spinBtn.textContent = autoSpin ? "Showcase Sway: On" : "Showcase Sway: Off";
  spinBtn.onclick = () => {
    autoSpin = !autoSpin;
    renderHeroControls();
  };
  heroControlsEl.appendChild(spinBtn);

  const resetBtn = document.createElement("button");
  resetBtn.className = "pill";
  resetBtn.textContent = "Reset View";
  resetBtn.onclick = () => {
    yaw = -0.28;
    pitch = startingPitch(active);
    spinPhase = 0;
  };
  heroControlsEl.appendChild(resetBtn);

  const wrap = document.createElement("label");
  wrap.className = "slider-pill";
  wrap.innerHTML = `<span>Open / Reveal: <strong id="open-pct">${Math.round(openProgress * 100)}%</strong></span>`;
  const input = document.createElement("input");
  input.id = "open-slider";
  input.type = "range";
  input.min = "0";
  input.max = "100";
  input.value = String(Math.round(openProgress * 100));
  input.oninput = () => {
    openAnim = null;
    setHeroOpenProgress(Number(input.value) / 100);
  };
  wrap.appendChild(input);
  heroControlsEl.appendChild(wrap);

  if (active.modelKind === "booster_box" && !active.variantId) {
    for (const count of [4, 12, 24, 30, 36, 60]) {
      const btn = document.createElement("button");
      btn.className = `pill ${selectedPackCount === count ? "active" : ""}`;
      btn.textContent = `${count} Packs`;
      btn.onclick = () => {
        selectedPackCount = count;
        mountHeroModel();
      };
      heroControlsEl.appendChild(btn);
    }
  }

  if (active.modelKind === "booster_pack" && !active.variantId) {
    for (const th of ["slim", "standard", "thick"] as const) {
      const btn = document.createElement("button");
      btn.className = `pill ${selectedPackThickness === th ? "active" : ""}`;
      btn.textContent = `Pouch: ${th}`;
      btn.onclick = () => {
        selectedPackThickness = th;
        mountHeroModel();
      };
      heroControlsEl.appendChild(btn);
    }
    for (const tier of ["play", "collector", "vintage"] as const) {
      const btn = document.createElement("button");
      btn.className = `pill ${selectedPackTier === tier ? "active" : ""}`;
      btn.textContent = `Era: ${tier}`;
      btn.onclick = () => {
        selectedPackTier = tier;
        selectedFinish =
          tier === "collector" ? "collector_foil" : tier === "vintage" ? "matte" : "satin";
        mountHeroModel();
      };
      heroControlsEl.appendChild(btn);
    }
  }
}

function animateHero() {
  if (active.kind !== "foil" && currentHeroModel) {
    if (openAnim) {
      const elapsed = performance.now() - openAnim.startMs;
      const t = Math.min(1, elapsed / Math.max(1, openAnim.durationMs));
      const eased = t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
      setHeroOpenProgress(openAnim.from + (openAnim.to - openAnim.from) * eased);
      if (t >= 1) {
        openAnim = null;
        renderHeroControls();
      }
    }
    if (autoSpin && !dragging) {
      spinPhase += 0.014;
      yaw = Math.sin(spinPhase) * 0.42;
    }
    currentHeroModel.group.rotation.y = yaw;
    currentHeroModel.group.rotation.x = pitch;
    heroRenderer.render(heroScene, heroCamera);
  }
  requestAnimationFrame(animateHero);
}

function drawBitmapToCanvas(canvas: HTMLCanvasElement, bitmap: ImageBitmap) {
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(bitmap, 0, 0);
  bitmap.close();
}

const cardRefs = new Map<string, HTMLElement>();

function highlightActiveCard() {
  for (const [key, el] of cardRefs) {
    let isMatch = false;
    if (active.kind === "foil") isMatch = key === `foil:${active.entryId}`;
    else if (active.variantId) isMatch = key === `variant:${active.variantId}`;
    else isMatch = key === `sealed:${active.modelKind}`;
    el.classList.toggle("selected", isMatch);
  }
}

// --- Section 1: All 23 Canonical Sealed Magic Product Models ---
const sealedGrid = document.getElementById("sealed-grid") as HTMLElement;
const sealedCanvases = new Map<SealedProductModelKind, HTMLCanvasElement>();

const ORDERED_SEALED_CATALOG = [
  ...SEALED_MODEL_CATALOG.filter((entry) => NEW_SEALED_KINDS.has(entry.kind)),
  ...SEALED_MODEL_CATALOG.filter((entry) => !NEW_SEALED_KINDS.has(entry.kind)),
];

for (const entry of ORDERED_SEALED_CATALOG) {
  const card = document.createElement("button");
  card.type = "button";
  card.className = "model-card";
  const canvas = document.createElement("canvas");
  canvas.className = "thumb";
  sealedCanvases.set(entry.kind, canvas);

  const isNew = NEW_SEALED_KINDS.has(entry.kind);
  const meta = document.createElement("div");
  meta.className = "card-meta";
  meta.innerHTML = `<div class="card-name">${entry.label}${isNew ? '<span class="new-tag">New</span>' : ""}</div><div class="card-sub">${entry.coversLines.map((l) => l.replace(/_/g, " ")).join(", ")}</div>`;

  card.appendChild(canvas);
  card.appendChild(meta);
  card.onclick = () => {
    active = { kind: "sealed", modelKind: entry.kind };
    pitch = startingPitch(active);
    openProgress = 0;
    mountHeroModel();
    window.scrollTo({ top: 0, behavior: "smooth" });
  };
  sealedGrid.appendChild(card);
  cardRefs.set(`sealed:${entry.kind}`, card);
}

let sealedGridOpen = 0;

async function refreshSealedThumbnails() {
  for (const entry of ORDERED_SEALED_CATALOG) {
    const canvas = sealedCanvases.get(entry.kind)!;
    const bmp = await renderSealedProductStill(
      entry.kind,
      currentSkin(),
      sealedGridOpen,
      280,
    );
    drawBitmapToCanvas(canvas, bmp);
  }
}

const sealedToolbar = document.getElementById("sealed-toolbar") as HTMLElement;
function renderSealedToolbar() {
  sealedToolbar.innerHTML = "";
  for (const preset of PALETTE_PRESETS) {
    const btn = document.createElement("button");
    btn.className = `pill ${selectedPreset.id === preset.id ? "active" : ""}`;
    btn.textContent = preset.label;
    btn.onclick = () => {
      selectedPreset = preset;
      renderSealedToolbar();
      void refreshSealedThumbnails();
      void refreshVariantThumbnails();
      if (active.kind === "sealed") mountHeroModel();
    };
    sealedToolbar.appendChild(btn);
  }

  const finishes: { label: string; value: SealedSurfaceFinish }[] = [
    { label: "Matte", value: "matte" },
    { label: "Satin", value: "satin" },
    { label: "Collector Foil", value: "collector_foil" },
  ];
  for (const fin of finishes) {
    const btn = document.createElement("button");
    btn.className = `pill ${selectedFinish === fin.value ? "active" : ""}`;
    btn.textContent = fin.label;
    btn.onclick = () => {
      selectedFinish = fin.value;
      renderSealedToolbar();
      void refreshSealedThumbnails();
      if (active.kind === "sealed") mountHeroModel();
    };
    sealedToolbar.appendChild(btn);
  }

  const stateBtn = document.createElement("button");
  stateBtn.className = `pill ${sealedGridOpen > 0.5 ? "active" : ""}`;
  stateBtn.textContent =
    sealedGridOpen > 0.5 ? "Grid State: Opened" : "Grid State: Semi-Open / Sealed";
  stateBtn.onclick = () => {
    sealedGridOpen = sealedGridOpen > 0.5 ? 0 : 0.88;
    openProgress = sealedGridOpen;
    renderSealedToolbar();
    void refreshSealedThumbnails();
    void refreshVariantThumbnails();
    if (active.kind === "sealed") {
      setHeroOpenProgress(openProgress);
      renderHeroControls();
    }
  };
  sealedToolbar.appendChild(stateBtn);
}

// --- Section 2: Variable Booster Box Sizing & Pouch Thicknesses ---
const variantsGrid = document.getElementById("variants-grid") as HTMLElement;
const variantCanvases = new Map<string, HTMLCanvasElement>();

for (const v of VARIANT_SHOWCASES) {
  const card = document.createElement("button");
  card.type = "button";
  card.className = "model-card";
  const canvas = document.createElement("canvas");
  canvas.className = "thumb";
  variantCanvases.set(v.id, canvas);

  const meta = document.createElement("div");
  meta.className = "card-meta";
  meta.innerHTML = `<div class="card-name">${v.label}<span class="new-tag">New</span></div><div class="card-sub">${v.sub}</div>`;

  card.appendChild(canvas);
  card.appendChild(meta);
  card.onclick = () => {
    active = { kind: "sealed", modelKind: v.modelKind, variantId: v.id };
    pitch = startingPitch(active);
    mountHeroModel();
    window.scrollTo({ top: 0, behavior: "smooth" });
  };
  variantsGrid.appendChild(card);
  cardRefs.set(`variant:${v.id}`, card);
}

async function refreshVariantThumbnails() {
  for (const v of VARIANT_SHOWCASES) {
    const canvas = variantCanvases.get(v.id)!;
    const bmp = await renderSealedProductStill(
      v.modelKind,
      currentSkin({
        ...(v.packCount ? { packCount: v.packCount } : {}),
        ...(v.packThickness ? { packThickness: v.packThickness } : {}),
        ...(v.packTier ? { packTier: v.packTier } : {}),
        ...(v.finish ? { finish: v.finish } : {}),
        retailBadgeOverride: v.badge,
        contentsLineOverride: v.contents,
      }),
      sealedGridOpen,
      260,
    );
    drawBitmapToCanvas(canvas, bmp);
  }
}

// --- Section 3: All 11 WebGL2 Card Foil Shaders + Borders + Square Corners ---
const foilGrid = document.getElementById("foil-grid") as HTMLElement;

for (const entry of FOIL_SHOWCASES) {
  const card = document.createElement("button");
  card.type = "button";
  card.className = "model-card";

  const wrap = document.createElement("div");
  wrap.className = `foil-thumb-wrap ${entry.squareCorners ? "square" : ""}`;
  if (entry.borderColor === "gold") {
    wrap.style.boxShadow = "inset 0 0 0 3px #c9a24b";
  }

  const img = document.createElement("img");
  img.className = "foil-thumb-img";
  img.src = entry.cardUrl;
  img.alt = entry.label;
  img.loading = "lazy";
  wrap.appendChild(img);

  const badge = document.createElement("span");
  badge.className = "foil-badge";
  badge.textContent = entry.finish.replaceAll("_", " ");
  wrap.appendChild(badge);

  if (entry.serialNumber) {
    const ser = document.createElement("span");
    ser.className = "serial-pill";
    ser.textContent = entry.serialNumber;
    wrap.appendChild(ser);
  }

  const meta = document.createElement("div");
  meta.className = "card-meta";
  meta.innerHTML = `<div class="card-name">${entry.label}${entry.isNew ? '<span class="new-tag">New</span>' : ""}</div><div class="card-sub">${entry.sub}</div>`;

  card.appendChild(wrap);
  card.appendChild(meta);
  card.onclick = () => {
    foilNeonColor = entry.neonColor ?? "pink";
    foilPatternKind = entry.patternKind ?? "mana_foil";
    foilBorderColor = entry.borderColor ?? "black";
    foilSquareCorners = Boolean(entry.squareCorners);
    foilSerialNumber = entry.serialNumber ?? null;
    foilCardOverrideUrl = null;
    active = { kind: "foil", entryId: entry.id };
    mountHeroModel();
    window.scrollTo({ top: 0, behavior: "smooth" });
  };
  foilGrid.appendChild(card);
  cardRefs.set(`foil:${entry.id}`, card);
}

// --- Boot ---
window.addEventListener("resize", resizeHero);
resizeHero();
renderSealedToolbar();
mountHeroModel();
requestAnimationFrame(animateHero);

void (async () => {
  await refreshSealedThumbnails();
  await refreshVariantThumbnails();
})();
