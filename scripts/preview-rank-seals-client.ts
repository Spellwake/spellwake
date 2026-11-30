import * as THREE from "../packages/rank-emblem/node_modules/three";
import { GLTFLoader } from "../packages/rank-emblem/node_modules/three/examples/jsm/loaders/GLTFLoader.js";
import {
  PATREON_TIERS,
  PATREON_TIER_PALETTES,
  RANK_DIVISIONS,
  TIER_PALETTES,
  buildMeshyGemOverlays,
  configureEmblemStudioLights,
  formatDivisionRoman,
  formatRankLabel,
  supportsDivisionBand,
  type DisposableGemAttachment,
  type PatreonTier,
  type RankDivision,
  type RankTier,
} from "../packages/rank-emblem/src/index";

interface AvatarPreset {
  id: string;
  label: string;
  url: string | null;
}

const AVATAR_PRESETS: readonly AvatarPreset[] = [
  {
    id: "nivmizzet",
    label: "Niv-Mizzet",
    url: "https://cards.scryfall.io/art_crop/front/7/a/7a69a618-d588-4745-8ede-0ff0a9f356f1.jpg",
  },
  {
    id: "urdragon",
    label: "Ur-Dragon",
    url: "https://cards.scryfall.io/art_crop/front/1/0/10d42b35-844f-4a64-9981-c6118d45e826.jpg",
  },
  {
    id: "atraxa",
    label: "Atraxa",
    url: "https://cards.scryfall.io/art_crop/front/d/0/d0d33d52-3d28-4635-b985-51e126289259.jpg",
  },
  {
    id: "liliana",
    label: "Liliana",
    url: "https://cards.scryfall.io/art_crop/front/d/d/dd53c610-3c32-4361-a431-8b66c3be08d6.jpg",
  },
  {
    id: "none",
    label: "No Avatar",
    url: null,
  },
];

type HeroSelection =
  | { kind: "default" }
  | { kind: "ranked"; tier: RankTier; division: RankDivision | null }
  | { kind: "patreon"; tier: PatreonTier };

interface DisposableModel {
  group: THREE.Group;
  dispose: () => void;
}

const RANK_DESCRIPTIONS: Record<RankTier, string> = {
  bronze:
    "Sculpted burnished bronze bezel with stepped riveted lower armor guards and Row B Knight Chevron top caps.",
  silver:
    "Brushed steel bezel with 5 individually sculpted curved 3D steel feathers per side and Row B Knight Chevron top caps.",
  gold:
    "Lustrous 24k gold bezel with 7 overlapping curved 3D falcon feathers per side and Row B Knight Chevron top caps.",
  platinum:
    "Brushed silver bezel with layered silver & subtle sea-emerald sculpted blade wings and Row B Knight Chevron top caps.",
  diamond:
    "Faceted icy sapphire-crystal ring with crystal wing shards and calmed Row B crystal crowns.",
  mythic:
    "Royal Phoenix Obsidian: polished gunmetal-obsidian ring, mythic-gold filigree, crimson-and-gold phoenix feathers, sparkling hex-round amber-ruby gem at 6 o'clock, and sovereign crown + top gem at 12 o'clock.",
};

const DIVISION_NOTES: Record<RankDivision, string> = {
  4: "Downward Chevron Pip",
  3: "V-Chevron Brow",
  2: "Layered Brow Arch",
  1: "Horned Crown + Gem",
};

const PATREON_DESCRIPTIONS: Record<PatreonTier, string> = {
  initiate:
    "Obsidian & antique brass bezel, brass-trimmed lower cheek collars, brass diamond top finial, compact 8-point Compass Rose at 6 o'clock.",
  adept:
    "Glacial moonstone & silver bezel, moonlit silver feathers, domed teardrop pearl top finial, compact Crescent Moon & Star at 6 o'clock.",
  mage:
    "Stormglass indigo, champagne gold & cyan aura bezel, gold & cyan stormglass blade-wings, cyan diamond top finial, compact Arcane Star at 6 o'clock.",
  archmage:
    "Astral slate & platinum bezel, sculpted platinum feathers, faceted platinum kite diamond spire, compact 3D Orbital Astrolabe at 6 o'clock.",
  benefactor:
    "24k heirloom gold bezel, layered gold & crimson royal feathers, crimson ruby hexagon top finial, compact Royal Crown & Ruby at 6 o'clock.",
};

let activeAvatarIndex = 0;
let enableMeshyGems = true;
let heroSelection: HeroSelection = { kind: "default" };
let showcaseSway = true;

function sealIdFor(sel: HeroSelection): string {
  if (sel.kind === "default") return "default-unbadged";
  if (sel.kind === "patreon") return `patreon-${sel.tier}`;
  if (sel.tier === "mythic" || sel.division === null) return "ranked-mythic";
  return `ranked-${sel.tier}-${sel.division}`;
}

function baked2dUrlFor(sealId: string): string {
  return `/meshy-2d/${sealId}.webp`;
}

const gltfLoader = new GLTFLoader();
const glbCache = new Map<string, Promise<THREE.Group>>();
const avatarTextureCache = new Map<string, Promise<THREE.Texture | null>>();

function loadCircularAvatarTexture(url: string | null): Promise<THREE.Texture | null> {
  if (!url) return Promise.resolve(null);
  const existing = avatarTextureCache.get(url);
  if (existing) return existing;

  const p = new Promise<THREE.Texture | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      const size = 512;
      const canvas = document.createElement("canvas");
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext("2d")!;
      const minSide = Math.min(img.width, img.height);
      const sx = (img.width - minSide) * 0.5;
      const sy = (img.height - minSide) * 0.4;
      ctx.drawImage(img, sx, sy, minSide, minSide, 0, 0, size, size);
      const grad = ctx.createRadialGradient(
        size / 2,
        size / 2,
        size * 0.34,
        size / 2,
        size / 2,
        size * 0.5,
      );
      grad.addColorStop(0, "rgba(0,0,0,0)");
      grad.addColorStop(1, "rgba(4,6,12,0.42)");
      ctx.fillStyle = grad;
      ctx.fillRect(0, 0, size, size);

      const tex = new THREE.CanvasTexture(canvas);
      tex.flipY = false;
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.anisotropy = 4;
      tex.needsUpdate = true;
      resolve(tex);
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
  avatarTextureCache.set(url, p);
  return p;
}

function loadGlbTemplate(sealId: string): Promise<THREE.Group> {
  const existing = glbCache.get(sealId);
  if (existing) return existing;
  const p = gltfLoader.loadAsync(`/meshy-glb/${sealId}.glb?v=${Date.now()}`).then((gltf) => {
    const root = new THREE.Group();
    root.add(gltf.scene);
    return root;
  });
  glbCache.set(sealId, p);
  return p;
}

function cloneGlbWithPortrait(
  template: THREE.Group,
  avatarTex: THREE.Texture | null,
  sealId: string,
  attachGems: boolean,
): DisposableModel {
  const cloned = template.clone(true);
  const ownedMaterials: THREE.Material[] = [];

  cloned.traverse((obj) => {
    if ((obj as THREE.Mesh).isMesh) {
      const mesh = obj as THREE.Mesh;
      if (mesh.name === "PortraitAperture") {
        const portraitMat = new THREE.MeshStandardMaterial({
          color: avatarTex ? 0xffffff : 0x262d3a,
          map: avatarTex ?? null,
          metalness: 0.04,
          roughness: 0.62,
          side: THREE.DoubleSide,
        });
        mesh.material = portraitMat;
        ownedMaterials.push(portraitMat);
      }
    }
  });

  let gemAttachment: DisposableGemAttachment | null = null;
  if (attachGems) {
    gemAttachment = buildMeshyGemOverlays(sealId);
    if (gemAttachment) {
      cloned.add(gemAttachment.group);
      cloned.userData.updateGems = gemAttachment.update;
    }
  }

  return {
    group: cloned,
    dispose() {
      for (const m of ownedMaterials) m.dispose();
      gemAttachment?.dispose();
    },
  };
}

let offscreenGlbRenderer: THREE.WebGLRenderer | null = null;
let offscreenGlbScene: THREE.Scene | null = null;
let offscreenGlbCamera: THREE.PerspectiveCamera | null = null;

function ensureGlbStillRenderer(size: number) {
  if (!offscreenGlbRenderer) {
    offscreenGlbRenderer = new THREE.WebGLRenderer({
      antialias: true,
      alpha: true,
      preserveDrawingBuffer: true,
    });
    offscreenGlbRenderer.setPixelRatio(1);
    offscreenGlbRenderer.outputColorSpace = THREE.SRGBColorSpace;
    offscreenGlbRenderer.toneMapping = THREE.ACESFilmicToneMapping;
    offscreenGlbRenderer.toneMappingExposure = 1.18;
    offscreenGlbScene = new THREE.Scene();
    configureEmblemStudioLights(offscreenGlbScene, offscreenGlbRenderer);
    offscreenGlbCamera = new THREE.PerspectiveCamera(32, 1, 0.1, 100);
    offscreenGlbCamera.position.set(0, 0, 4.18);
    offscreenGlbCamera.lookAt(0, 0, 0);
  }
  offscreenGlbRenderer.setSize(size, size, false);
  return {
    renderer: offscreenGlbRenderer,
    scene: offscreenGlbScene!,
    camera: offscreenGlbCamera!,
  };
}

async function renderGlbStillDataUrl(
  sealId: string,
  size: number,
  portraitUrl: string | null,
): Promise<string> {
  const [template, avatarTex] = await Promise.all([
    loadGlbTemplate(sealId),
    loadCircularAvatarTexture(portraitUrl),
  ]);
  const { renderer, scene, camera } = ensureGlbStillRenderer(size);
  const inst = cloneGlbWithPortrait(template, avatarTex, sealId, enableMeshyGems);
  scene.add(inst.group);
  renderer.render(scene, camera);
  const url = renderer.domElement.toDataURL("image/png");
  scene.remove(inst.group);
  inst.dispose();
  return url;
}

const heroHost = document.getElementById("hero-canvas-host") as HTMLDivElement;
const heroRenderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
heroRenderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
heroRenderer.outputColorSpace = THREE.SRGBColorSpace;
heroRenderer.toneMapping = THREE.ACESFilmicToneMapping;
heroRenderer.toneMappingExposure = 1.18;
heroHost.appendChild(heroRenderer.domElement);

const heroScene = new THREE.Scene();
configureEmblemStudioLights(heroScene, heroRenderer);
const heroCamera = new THREE.PerspectiveCamera(32, 1, 0.1, 100);
let cameraDistance = 4.1;
heroCamera.position.set(0, 0, cameraDistance);
heroCamera.lookAt(0, 0, 0);

function resizeHero() {
  const rect = heroHost.getBoundingClientRect();
  const w = Math.max(120, Math.round(rect.width));
  const h = Math.max(120, Math.round(rect.height));
  heroRenderer.setSize(w, h, false);
  heroCamera.aspect = w / h;
  heroCamera.updateProjectionMatrix();
}
new ResizeObserver(resizeHero).observe(heroHost);
resizeHero();

let isDragging = false;
let prevX = 0;
let prevY = 0;
let rotY = 0.08;
let rotX = -0.04;

heroRenderer.domElement.addEventListener("pointerdown", (e) => {
  isDragging = true;
  prevX = e.clientX;
  prevY = e.clientY;
  heroRenderer.domElement.setPointerCapture(e.pointerId);
});
heroRenderer.domElement.addEventListener("pointermove", (e) => {
  if (!isDragging) return;
  rotY += (e.clientX - prevX) * 0.011;
  rotX = Math.max(-1.0, Math.min(1.0, rotX + (e.clientY - prevY) * 0.011));
  prevX = e.clientX;
  prevY = e.clientY;
});
heroRenderer.domElement.addEventListener("pointerup", () => {
  isDragging = false;
});
heroRenderer.domElement.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    cameraDistance = Math.max(2.2, Math.min(5.6, cameraDistance + e.deltaY * 0.0022));
  },
  { passive: false },
);

let activeHeroModel: DisposableModel | null = null;
const heroPivot = new THREE.Group();
heroScene.add(heroPivot);

function currentAvatarUrl(): string | null {
  return AVATAR_PRESETS[activeAvatarIndex]?.url ?? null;
}

function getSelectedCardKey(): string {
  if (heroSelection.kind === "default") return "default:unbadged";
  if (heroSelection.kind === "ranked") {
    return `ranked:${heroSelection.tier}:${heroSelection.division ?? "apex"}`;
  }
  return `patreon:${heroSelection.tier}`;
}

function syncCardSelection() {
  const key = getSelectedCardKey();
  document.querySelectorAll<HTMLElement>(".card").forEach((el) => {
    el.classList.toggle("selected", el.dataset.key === key);
  });
}

let heroLoadSeq = 0;

function rebuildHero() {
  const seq = ++heroLoadSeq;
  if (activeHeroModel) {
    heroPivot.remove(activeHeroModel.group);
    activeHeroModel.dispose();
    activeHeroModel = null;
  }

  const portraitUrl = currentAvatarUrl();
  const sealId = sealIdFor(heroSelection);
  const conceptImg = document.getElementById("hero-concept-img") as HTMLImageElement;
  conceptImg.src = baked2dUrlFor(sealId);

  const tagEl = document.getElementById("hero-tag")!;
  const titleEl = document.getElementById("hero-title")!;
  const descEl = document.getElementById("hero-desc")!;
  const divBar = document.getElementById("hero-division-bar")!;
  divBar.innerHTML = "";

  const sourceLabel = enableMeshyGems
    ? "Locked 3D GLB + Refractive Gems"
    : "Locked 3D GLB (Stock)";

  if (heroSelection.kind === "default") {
    tagEl.textContent = `Default Unbadged Frame · ${sourceLabel}`;
    titleEl.textContent = "Default · Weathered Pewter Ring";
    descEl.textContent =
      "Slim hand-forged weathered pewter and dark gunmetal iron ring with 4 flush foundry rivets. Shown by default when no badge is set or when unranked in a competitive format.";
  } else if (heroSelection.kind === "ranked") {
    const { tier, division } = heroSelection;
    tagEl.textContent =
      tier === "mythic"
        ? `Mythic Apex Portrait Seal · ${sourceLabel}`
        : `Ranked Portrait Seal · Row B Knight Chevron · ${sourceLabel}`;
    titleEl.textContent = formatRankLabel(tier, division);
    descEl.textContent =
      RANK_DESCRIPTIONS[tier] +
      (supportsDivisionBand(tier) && division
        ? ` Active subdivision: Div ${formatDivisionRoman(division)} (${DIVISION_NOTES[division]}).`
        : "");

    if (supportsDivisionBand(tier)) {
      for (const d of RANK_DIVISIONS) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = `pill ${division === d ? "active" : ""}`;
        btn.textContent = `Div ${formatDivisionRoman(d)}`;
        btn.onclick = () => {
          heroSelection = { kind: "ranked", tier, division: d };
          rebuildHero();
          syncCardSelection();
        };
        divBar.appendChild(btn);
      }
    }
  } else {
    const { tier } = heroSelection;
    tagEl.textContent = `Official Patreon Supporter Seal · ${sourceLabel}`;
    titleEl.textContent = `${PATREON_TIER_PALETTES[tier].label} Supporter Seal`;
    descEl.textContent = PATREON_DESCRIPTIONS[tier];
  }

  void Promise.all([loadGlbTemplate(sealId), loadCircularAvatarTexture(portraitUrl)]).then(
    ([template, avatarTex]) => {
      if (seq !== heroLoadSeq) return;
      const inst = cloneGlbWithPortrait(template, avatarTex, sealId, enableMeshyGems);
      activeHeroModel = inst;
      heroPivot.add(inst.group);
    },
  );
}

function makeCompareCard(
  key: string,
  title: string,
  badge: string,
  subtitle: string,
  baked2dSrc: string,
  render3dSrc: string,
  onSelect: () => void,
): HTMLDivElement {
  const card = document.createElement("div");
  card.className = "card";
  card.dataset.key = key;
  card.innerHTML = `
    <div class="compare-pair">
      <div class="thumb-pane pane-concept">
        <span class="pane-tag">2D WebP</span>
        <img src="${baked2dSrc}" alt="${title} 2D badge" loading="lazy" />
      </div>
      <div class="thumb-pane pane-3d">
        <span class="pane-tag">3D Model</span>
        <img src="${render3dSrc}" alt="${title} 3D model" />
      </div>
    </div>
    <div class="card-title"><span>${title}</span><span class="card-badge">${badge}</span></div>
    ${subtitle ? `<div class="card-sub">${subtitle}</div>` : ""}
  `;
  card.onclick = onSelect;
  return card;
}

let renderEpoch = 0;

async function renderDefaultSlot(epoch: number) {
  const slot = document.getElementById("default-slot");
  if (!slot) return;
  const portraitUrl = currentAvatarUrl();
  const dataUrl = await renderGlbStillDataUrl("default-unbadged", 400, portraitUrl);
  if (epoch !== renderEpoch) return;
  const card = makeCompareCard(
    "default:unbadged",
    "Default · Weathered Pewter Ring",
    "No Badge",
    "Slim weathered pewter bezel with 4 flush iron rivets. Default frame when no badge is set or unranked in a competitive format.",
    baked2dUrlFor("default-unbadged"),
    dataUrl,
    () => {
      heroSelection = { kind: "default" };
      rebuildHero();
      syncCardSelection();
    },
  );
  slot.replaceChildren(card);
  syncCardSelection();
}

async function renderTierMatrix(
  hostId: string,
  tiers: readonly RankTier[],
  epoch: number,
) {
  const host = document.getElementById(hostId)!;
  const portraitUrl = currentAvatarUrl();
  const rows: HTMLElement[] = [];

  for (const tier of tiers) {
    const row = document.createElement("div");
    row.className = "matrix-row";
    const label = document.createElement("div");
    label.className = "row-label";
    label.textContent = TIER_PALETTES[tier].label;
    row.appendChild(label);

    for (const division of RANK_DIVISIONS) {
      const sealId = `ranked-${tier}-${division}`;
      const dataUrl = await renderGlbStillDataUrl(sealId, 340, portraitUrl);
      if (epoch !== renderEpoch) return;
      const card = makeCompareCard(
        `ranked:${tier}:${division}`,
        formatRankLabel(tier, division),
        DIVISION_NOTES[division],
        "",
        baked2dUrlFor(sealId),
        dataUrl,
        () => {
          heroSelection = { kind: "ranked", tier, division };
          rebuildHero();
          syncCardSelection();
        },
      );
      row.appendChild(card);
    }
    rows.push(row);
  }
  host.replaceChildren(...rows);
  syncCardSelection();
}

async function renderMythicSlot(epoch: number) {
  const slot = document.getElementById("mythic-slot")!;
  const portraitUrl = currentAvatarUrl();
  const dataUrl = await renderGlbStillDataUrl("ranked-mythic", 400, portraitUrl);
  if (epoch !== renderEpoch) return;
  const card = makeCompareCard(
    "ranked:mythic:apex",
    "Mythic · Royal Phoenix Obsidian",
    "Apex · No Div",
    RANK_DESCRIPTIONS.mythic,
    baked2dUrlFor("ranked-mythic"),
    dataUrl,
    () => {
      heroSelection = { kind: "ranked", tier: "mythic", division: null };
      rebuildHero();
      syncCardSelection();
    },
  );
  slot.replaceChildren(card);
  syncCardSelection();
}

async function renderPatreonGrid(epoch: number) {
  const grid = document.getElementById("patreon-grid")!;
  const portraitUrl = currentAvatarUrl();
  const cards: HTMLDivElement[] = [];

  const tierNums: Record<PatreonTier, string> = {
    initiate: "Tier I",
    adept: "Tier II",
    mage: "Tier III",
    archmage: "Tier IV",
    benefactor: "Tier V",
  };

  for (const tier of PATREON_TIERS) {
    const palette = PATREON_TIER_PALETTES[tier];
    const sealId = `patreon-${tier}`;
    const dataUrl = await renderGlbStillDataUrl(sealId, 360, portraitUrl);
    if (epoch !== renderEpoch) return;
    cards.push(
      makeCompareCard(
        `patreon:${tier}`,
        palette.label,
        tierNums[tier],
        PATREON_DESCRIPTIONS[tier],
        baked2dUrlFor(sealId),
        dataUrl,
        () => {
          heroSelection = { kind: "patreon", tier };
          rebuildHero();
          syncCardSelection();
        },
      ),
    );
  }
  grid.replaceChildren(...cards);
  syncCardSelection();
}

async function renderAll27() {
  const epoch = ++renderEpoch;
  await renderDefaultSlot(epoch);
  await renderTierMatrix("bsg-matrix", ["bronze", "silver", "gold"], epoch);
  await renderTierMatrix("pdm-matrix", ["platinum", "diamond"], epoch);
  await renderMythicSlot(epoch);
  await renderPatreonGrid(epoch);
}

function buildToolbars() {
  const gemStrip = document.getElementById("gem-mode-strip")!;
  gemStrip.querySelectorAll<HTMLButtonElement>("button[data-gems]").forEach((btn) => {
    btn.onclick = () => {
      enableMeshyGems = btn.dataset.gems !== "off";
      gemStrip
        .querySelectorAll("button[data-gems]")
        .forEach((el) => el.classList.toggle("active", el === btn));
      rebuildHero();
      void renderAll27();
    };
  });

  const modeStrip = document.getElementById("view-mode-strip")!;
  modeStrip.querySelectorAll<HTMLButtonElement>("button[data-mode]").forEach((btn) => {
    btn.onclick = () => {
      const mode = btn.dataset.mode || "both";
      document.body.className = `mode-${mode}`;
      modeStrip
        .querySelectorAll("button[data-mode]")
        .forEach((el) => el.classList.toggle("active", el === btn));
    };
  });

  const avatarStrip = document.getElementById("avatar-strip")!;
  AVATAR_PRESETS.forEach((preset, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `pill ${idx === activeAvatarIndex ? "active" : ""}`;
    btn.textContent = preset.label;
    btn.onclick = () => {
      activeAvatarIndex = idx;
      avatarStrip
        .querySelectorAll(".pill")
        .forEach((el, i) => el.classList.toggle("active", i === idx));
      rebuildHero();
      void renderAll27();
    };
    avatarStrip.appendChild(btn);
  });

  const btnSway = document.getElementById("btn-sway")!;
  btnSway.onclick = () => {
    showcaseSway = !showcaseSway;
    btnSway.classList.toggle("active", showcaseSway);
    btnSway.textContent = `Showcase Sway: ${showcaseSway ? "On" : "Off"}`;
  };
  document.getElementById("btn-front")!.onclick = () => {
    showcaseSway = false;
    btnSway.classList.remove("active");
    btnSway.textContent = "Showcase Sway: Off";
    rotY = 0;
    rotX = 0.03;
    cameraDistance = 4.05;
  };
  document.getElementById("btn-three-quarter")!.onclick = () => {
    showcaseSway = false;
    btnSway.classList.remove("active");
    btnSway.textContent = "Showcase Sway: Off";
    rotY = 0.54;
    rotX = -0.14;
    cameraDistance = 3.98;
  };
  document.getElementById("btn-side")!.onclick = () => {
    showcaseSway = false;
    btnSway.classList.remove("active");
    btnSway.textContent = "Showcase Sway: Off";
    rotY = 1.15;
    rotX = 0.02;
    cameraDistance = 4.05;
  };
}

let t = 0;
function animate() {
  requestAnimationFrame(animate);
  t += 0.016;
  const swayY = showcaseSway && !isDragging ? Math.sin(t * 0.72) * 0.28 : 0;
  const swayX = showcaseSway && !isDragging ? Math.sin(t * 0.45) * 0.06 : 0;
  heroPivot.rotation.y = rotY + swayY;
  heroPivot.rotation.x = rotX + swayX;
  activeHeroModel?.group.userData?.updateGems?.(t);
  heroCamera.position.set(0, 0, cameraDistance);
  heroCamera.lookAt(0, 0, 0);
  heroRenderer.render(heroScene, heroCamera);
}

buildToolbars();
rebuildHero();
animate();
void renderAll27();
