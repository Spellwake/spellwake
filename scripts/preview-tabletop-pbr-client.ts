import * as THREE from "../packages/rank-emblem/node_modules/three";
import { OrbitControls } from "../packages/rank-emblem/node_modules/three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "../packages/rank-emblem/node_modules/three/examples/jsm/environments/RoomEnvironment.js";
import {
  CARD_THICKNESS_SCALE,
  createDeckLayerGeometry,
  createMappedFaceGeometry,
  createSoftSleeveGeometries,
} from "../benchmarks/browser-rendering/src/card-geometry";
import {
  createPlaymatThreeTexture,
  resolvePlaymat,
} from "../benchmarks/browser-rendering/src/playmats";
import { createTabletopMicroDetailSet } from "../packages/game-scene/src/micro-detail-maps";

type CameraPresetId = "overview" | "sleeve" | "deck" | "playmat" | "felt";
type CompareMode = "split" | "upgraded" | "original";

const CAMERA_PRESETS: Record<
  CameraPresetId,
  { pos: [number, number, number]; target: [number, number, number]; label: string; note: string }
> = {
  overview: {
    pos: [0.0, 6.2, 8.6],
    target: [0.0, 0.35, 0.0],
    label: "Full Table Split",
    note: "Left side = Original Flat materials. Right side = Upgraded Micro-Detail PBR (< 3 ms procedural normal/roughness + sheen).",
  },
  sleeve: {
    pos: [0.0, 2.35, 4.35],
    target: [0.0, 0.65, 1.35],
    label: "Matte TCG Sleeve Close-Up",
    note: "Near Mint sleeve backs under raking tabletop light: smooth plastic (left) vs. Dragon-Shield pebbled polymer normal + roughness map (right).",
  },
  deck: {
    pos: [0.0, 1.45, 3.45],
    target: [0.0, 0.62, -0.55],
    label: "60-Card Library Stack Close-Up",
    note: "Side walls of 60-card library stacks: smooth extruded slab (left) vs. horizontal card-edge strata normal map (right).",
  },
  playmat: {
    pos: [0.0, 1.15, 5.45],
    target: [0.0, 0.14, 2.15],
    label: "Neoprene Playmat Bevel",
    note: "Beveled black neoprene base: flat rubber edge (left) vs. stippled anti-slip rubber normal map (right). Playmat artwork top stays crisp and deep obsidian with zero milky wash.",
  },
  felt: {
    pos: [0.0, 1.85, 6.65],
    target: [0.0, 0.0, 3.65],
    label: "Woven Felt Tabletop Close-Up",
    note: "Procedural wool-baize felt fallback table: flat color gradient (left) vs. woven cloth warp/weft normal map (right).",
  },
};

function createFeltCanvasTexture(): THREE.CanvasTexture {
  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const gradient = ctx.createRadialGradient(
      size * 0.5,
      size * 0.42,
      size * 0.04,
      size * 0.5,
      size * 0.5,
      size * 0.72,
    );
    gradient.addColorStop(0, "#506149");
    gradient.addColorStop(0.52, "#42503e");
    gradient.addColorStop(1, "#303d31");
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, size, size);

    const image = ctx.getImageData(0, 0, size, size);
    const data = image.data;
    let seed = 7319;
    for (let i = 0; i < data.length; i += 4) {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      const noise = ((seed >>> 24) / 255 - 0.5) * 10;
      data[i] = Math.min(255, Math.max(0, (data[i] ?? 0) + noise));
      data[i + 1] = Math.min(255, Math.max(0, (data[i + 1] ?? 0) + noise));
      data[i + 2] = Math.min(255, Math.max(0, (data[i + 2] ?? 0) + noise));
    }
    ctx.putImageData(image, 0, 0);
  }
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.wrapS = THREE.RepeatWrapping;
  texture.wrapT = THREE.RepeatWrapping;
  texture.repeat.set(2, 2);
  return texture;
}

function createOrnateSleeveBackTexture(): THREE.CanvasTexture {
  const w = 512;
  const h = 716;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const grad = ctx.createLinearGradient(0, 0, w, h);
    grad.addColorStop(0, "#1d2b45");
    grad.addColorStop(0.5, "#152035");
    grad.addColorStop(1, "#0d1525");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Subtle filigree border so both flat and pebbled surfaces read like an actual Spellwake sleeve
    ctx.strokeStyle = "rgba(218, 178, 92, 0.52)";
    ctx.lineWidth = 6;
    ctx.strokeRect(28, 28, w - 56, h - 56);
    ctx.strokeStyle = "rgba(218, 178, 92, 0.24)";
    ctx.lineWidth = 2;
    ctx.strokeRect(42, 42, w - 84, h - 84);

    // Center compass emblem
    ctx.save();
    ctx.translate(w / 2, h / 2);
    ctx.strokeStyle = "rgba(218, 178, 92, 0.36)";
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.arc(0, 0, 96, 0, Math.PI * 2);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(0, 0, 62, 0, Math.PI * 2);
    ctx.stroke();
    for (let i = 0; i < 8; i++) {
      const a = (i * Math.PI) / 4;
      const rOuter = i % 2 === 0 ? 124 : 84;
      ctx.beginPath();
      ctx.moveTo(Math.cos(a) * 28, Math.sin(a) * 28);
      ctx.lineTo(Math.cos(a) * rOuter, Math.sin(a) * rOuter);
      ctx.stroke();
    }
    ctx.restore();
  }
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

function buildPlaymatShape(unitW: number, unitH: number, cornerR: number): THREE.Shape {
  const s = new THREE.Shape();
  const hx = unitW / 2;
  const hy = unitH / 2;
  s.moveTo(-hx + cornerR, -hy);
  s.lineTo(hx - cornerR, -hy);
  s.quadraticCurveTo(hx, -hy, hx, -hy + cornerR);
  s.lineTo(hx, hy - cornerR);
  s.quadraticCurveTo(hx, hy, hx - cornerR, hy);
  s.lineTo(-hx + cornerR, hy);
  s.quadraticCurveTo(-hx, hy, -hx, hy - cornerR);
  s.lineTo(-hx, -hy + cornerR);
  s.quadraticCurveTo(-hx, -hy, -hx + cornerR, -hy);
  return s;
}

interface SideMaterials {
  felt: THREE.MeshStandardMaterial;
  playmatBase: THREE.MeshStandardMaterial;
  playmatTop: THREE.MeshPhysicalMaterial;
  sleeveBack: THREE.MeshPhysicalMaterial;
  sleeveStock: THREE.MeshStandardMaterial;
  deckEdge: THREE.MeshStandardMaterial;
}

function bootstrap() {
  const canvas = document.getElementById("stage-canvas") as HTMLCanvasElement;
  const statusEl = document.getElementById("scene-note") as HTMLElement;
  const genTimeEl = document.getElementById("gen-time") as HTMLElement;
  const leftTagEl = document.getElementById("left-tag") as HTMLElement;
  const rightTagEl = document.getElementById("right-tag") as HTMLElement;
  const sweepRange = document.getElementById("light-sweep") as HTMLInputElement;
  const autoSweepBtn = document.getElementById("auto-sweep-btn") as HTMLButtonElement;

  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: "high-performance" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.08;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFShadowMap;

  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x0b0f17);

  const pmrem = new THREE.PMREMGenerator(renderer);
  const envTex = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environment = envTex;

  const camera = new THREE.PerspectiveCamera(36, 16 / 9, 0.05, 120);
  camera.position.set(...CAMERA_PRESETS.overview.pos);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.07;
  controls.maxPolarAngle = Math.PI * 0.485;
  controls.minDistance = 1.3;
  controls.maxDistance = 18;
  controls.target.set(...CAMERA_PRESETS.overview.target);

  // Measure actual client-side generation time of our procedural micro-detail maps
  const t0 = performance.now();
  const microDetail = createTabletopMicroDetailSet();
  const genMs = performance.now() - t0;
  genTimeEl.textContent = `${genMs.toFixed(2)} ms`;

  // Tune felt normal tiling for this close-up table patch (mirrors 180x120 table density)
  microDetail.feltWeaveNormal.repeat.set(9.0, 9.0);

  const maxAniso = Math.min(8, renderer.capabilities.getMaxAnisotropy());
  for (const t of [
    microDetail.matteSleeveNormal,
    microDetail.matteSleeveRoughness,
    microDetail.deckStackEdgeNormal,
    microDetail.neopreneRubberNormal,
    microDetail.feltWeaveNormal,
  ]) {
    t.anisotropy = maxAniso;
  }

  // Lighting matching Spellwake tabletop warm key + cool fill + sweeping raking highlight lamp
  const hemi = new THREE.HemisphereLight(0xd9e6ff, 0x1b2029, 0.52);
  scene.add(hemi);

  const keyLight = new THREE.DirectionalLight(0xfff1dc, 2.35);
  keyLight.position.set(3.5, 5.2, 4.5);
  keyLight.castShadow = true;
  keyLight.shadow.mapSize.set(2048, 2048);
  keyLight.shadow.camera.near = 0.5;
  keyLight.shadow.camera.far = 25;
  keyLight.shadow.camera.left = -9;
  keyLight.shadow.camera.right = 9;
  keyLight.shadow.camera.top = 9;
  keyLight.shadow.camera.bottom = -9;
  keyLight.shadow.bias = -0.0004;
  scene.add(keyLight);

  const rakingRim = new THREE.DirectionalLight(0x9fc9ff, 1.35);
  rakingRim.position.set(-4.5, 2.4, -4.2);
  scene.add(rakingRim);

  const sweepLight = new THREE.PointLight(0xffeed6, 12.0, 18, 1.7);
  sweepLight.position.set(0, 2.4, 2.2);
  scene.add(sweepLight);

  // Shared textures
  const feltTex = createFeltCanvasTexture();
  feltTex.anisotropy = maxAniso;
  const sleeveArtTex = createOrnateSleeveBackTexture();
  sleeveArtTex.anisotropy = maxAniso;

  const playmatSpec = resolvePlaymat("obsidian-and-brass")!;
  const playmatHandle = createPlaymatThreeTexture(playmatSpec, {});
  playmatHandle.texture.anisotropy = maxAniso;

  // Shared Spellwake production geometries
  const sleeveGeos = createSoftSleeveGeometries();
  const deckLayerGeo = createDeckLayerGeometry();

  const PLAYMAT_UNIT_W = 24 / 14;
  const PLAYMAT_UNIT_H = 1;
  const PLAYMAT_CORNER_R = 0.036;
  const playmatShape = buildPlaymatShape(PLAYMAT_UNIT_W, PLAYMAT_UNIT_H, PLAYMAT_CORNER_R);
  const playmatTopGeo = createMappedFaceGeometry(playmatShape, PLAYMAT_UNIT_W, PLAYMAT_UNIT_H);
  const playmatBaseGeo = new THREE.ExtrudeGeometry(playmatShape, {
    depth: 0.06,
    bevelEnabled: true,
    bevelThickness: 0.012,
    bevelSize: 0.004,
    bevelSegments: 3,
    curveSegments: 12,
  });

  // Subtle brass divider line down X = 0 so Before vs After split is unmistakable
  const dividerGeo = new THREE.BoxGeometry(0.028, 0.012, 11.5);
  const dividerMat = new THREE.MeshStandardMaterial({
    color: 0xd8b15a,
    metalness: 0.85,
    roughness: 0.25,
  });
  const dividerMesh = new THREE.Mesh(dividerGeo, dividerMat);
  dividerMesh.position.set(0, 0.006, 0.6);
  scene.add(dividerMesh);

  function buildTableSide(sideSign: -1 | 1): { group: THREE.Group; mats: SideMaterials } {
    const group = new THREE.Group();
    const xCenter = sideSign * 2.55;

    // 1. Procedural felt tabletop half
    const feltMat = new THREE.MeshStandardMaterial({
      map: feltTex,
      roughness: 0.94,
      metalness: 0.0,
      normalScale: new THREE.Vector2(0.14, 0.14),
    });
    const feltMesh = new THREE.Mesh(new THREE.PlaneGeometry(5.1, 11.5), feltMat);
    feltMesh.rotation.x = -Math.PI / 2;
    feltMesh.position.set(xCenter, 0, 0.6);
    feltMesh.receiveShadow = true;
    group.add(feltMesh);

    // 2. Real 3D beveled neoprene playmat (exact ExtrudeGeometry + mapped top from live-match-scene.ts)
    const playmatBaseMat = new THREE.MeshStandardMaterial({
      color: 0x0e1116,
      roughness: 0.92,
      metalness: 0.02,
      normalScale: new THREE.Vector2(0.32, 0.32),
    });
    const playmatTopMat = new THREE.MeshPhysicalMaterial({
      map: playmatHandle.texture,
      roughness: 0.88,
      metalness: 0.0,
      sheen: 0.0,
      sheenRoughness: 0.84,
      sheenColor: new THREE.Color(0xdbe4f2),
    });

    const playmatScale = 2.42;
    const playmatGroup = new THREE.Group();
    playmatGroup.position.set(xCenter, 0.0, 0.55);
    playmatGroup.scale.set(playmatScale, 1, playmatScale * 1.48);

    const baseMesh = new THREE.Mesh(playmatBaseGeo, playmatBaseMat);
    baseMesh.rotation.x = -Math.PI / 2;
    baseMesh.position.y = 0.002;
    baseMesh.castShadow = true;
    baseMesh.receiveShadow = true;
    playmatGroup.add(baseMesh);

    const topMesh = new THREE.Mesh(playmatTopGeo, playmatTopMat);
    topMesh.rotation.x = -Math.PI / 2;
    topMesh.position.y = 0.076;
    topMesh.receiveShadow = true;
    playmatGroup.add(topMesh);
    group.add(playmatGroup);

    // 3. Near Mint Matte TCG Sleeve Back (propped at a gentle 24-deg inspection easel angle + flat partner)
    const sleeveStockMat = new THREE.MeshStandardMaterial({
      color: 0x182233,
      roughness: 0.68,
      normalScale: new THREE.Vector2(0.2, 0.2),
    });
    const sleeveBackMat = new THREE.MeshPhysicalMaterial({
      map: sleeveArtTex,
      color: 0xffffff,
      roughness: 0.64,
      normalScale: new THREE.Vector2(0.09, 0.09),
      clearcoat: 0.12,
      clearcoatRoughness: 0.45,
      specularIntensity: 0.3,
      envMapIntensity: 0.28,
    });

    // Build sleeve-up specimen (back face facing camera/light so pebble grain is front and center)
    const sleeveSpecimen = new THREE.Group();
    sleeveSpecimen.position.set(xCenter + sideSign * -0.58, 0.62, 1.38);
    sleeveSpecimen.rotation.set(-Math.PI * 0.34, sideSign * -0.18, 0);
    sleeveSpecimen.scale.setScalar(0.56);

    const stockMesh = new THREE.Mesh(sleeveGeos.stock, sleeveStockMat);
    stockMesh.castShadow = true;
    stockMesh.receiveShadow = true;
    sleeveSpecimen.add(stockMesh);

    const backMesh = new THREE.Mesh(sleeveGeos.backFace, sleeveBackMat);
    // Place face-up toward viewer (+Z of local group)
    backMesh.position.z = 0.0265 * CARD_THICKNESS_SCALE;
    backMesh.castShadow = true;
    backMesh.receiveShadow = true;
    sleeveSpecimen.add(backMesh);
    group.add(sleeveSpecimen);

    // 4. 60-Card Library Stack (exact instanced deckLayerGeo stack + top sleeve back)
    const deckEdgeMat = new THREE.MeshStandardMaterial({
      color: 0x263144,
      roughness: 0.72,
      normalScale: new THREE.Vector2(0.45, 0.45),
    });

    const stackGroup = new THREE.Group();
    stackGroup.position.set(xCenter + sideSign * 0.56, 0.082, -0.52);
    stackGroup.rotation.y = sideSign * 0.32;
    stackGroup.scale.setScalar(0.54);

    const plateCount = 26;
    const platePitch = 0.068;
    const inst = new THREE.InstancedMesh(deckLayerGeo, deckEdgeMat, plateCount);
    inst.castShadow = true;
    inst.receiveShadow = true;
    const dummy = new THREE.Object3D();
    for (let i = 0; i < plateCount; i++) {
      const jitterX = Math.sin(i * 19.7) * 0.012;
      const jitterZ = Math.cos(i * 13.3) * 0.012;
      const jitterRot = Math.sin(i * 7.1) * 0.008;
      dummy.position.set(jitterX, i * platePitch, jitterZ);
      dummy.rotation.set(-Math.PI / 2, 0, jitterRot);
      dummy.scale.set(1, 1, 1.0);
      dummy.updateMatrix();
      inst.setMatrixAt(i, dummy.matrix);
    }
    inst.instanceMatrix.needsUpdate = true;
    stackGroup.add(inst);

    // Top sleeve cap sitting flush on the 60-card stack
    const topCap = new THREE.Mesh(sleeveGeos.backFace, sleeveBackMat);
    topCap.rotation.x = -Math.PI / 2;
    topCap.position.y = plateCount * platePitch + 0.012;
    topCap.castShadow = true;
    topCap.receiveShadow = true;
    stackGroup.add(topCap);

    group.add(stackGroup);

    scene.add(group);
    return {
      group,
      mats: {
        felt: feltMat,
        playmatBase: playmatBaseMat,
        playmatTop: playmatTopMat,
        sleeveBack: sleeveBackMat,
        sleeveStock: sleeveStockMat,
        deckEdge: deckEdgeMat,
      },
    };
  }

  const leftSide = buildTableSide(-1);
  const rightSide = buildTableSide(1);

  function applyMicroDetail(mats: SideMaterials, enabled: boolean) {
    mats.felt.normalMap = enabled ? microDetail.feltWeaveNormal : null;
    mats.playmatBase.normalMap = enabled ? microDetail.neopreneRubberNormal : null;
    mats.playmatTop.sheen = 0.0;
    mats.sleeveBack.normalMap = enabled ? microDetail.matteSleeveNormal : null;
    mats.sleeveBack.roughnessMap = enabled ? microDetail.matteSleeveRoughness : null;
    mats.sleeveStock.normalMap = enabled ? microDetail.matteSleeveNormal : null;
    mats.deckEdge.normalMap = enabled ? microDetail.deckStackEdgeNormal : null;

    mats.felt.needsUpdate = true;
    mats.playmatBase.needsUpdate = true;
    mats.playmatTop.needsUpdate = true;
    mats.sleeveBack.needsUpdate = true;
    mats.sleeveStock.needsUpdate = true;
    mats.deckEdge.needsUpdate = true;
  }

  let compareMode: CompareMode = "split";
  function setCompareMode(mode: CompareMode) {
    compareMode = mode;
    if (mode === "split") {
      applyMicroDetail(leftSide.mats, false);
      applyMicroDetail(rightSide.mats, true);
      leftTagEl.textContent = "LEFT: ORIGINAL FLAT";
      rightTagEl.textContent = "RIGHT: UPGRADED MICRO-DETAIL PBR";
      leftTagEl.className = "side-badge flat";
      rightTagEl.className = "side-badge upgraded";
    } else if (mode === "upgraded") {
      applyMicroDetail(leftSide.mats, true);
      applyMicroDetail(rightSide.mats, true);
      leftTagEl.textContent = "BOTH SIDES: UPGRADED MICRO-DETAIL PBR";
      rightTagEl.textContent = "BOTH SIDES: UPGRADED MICRO-DETAIL PBR";
      leftTagEl.className = "side-badge upgraded";
      rightTagEl.className = "side-badge upgraded";
    } else {
      applyMicroDetail(leftSide.mats, false);
      applyMicroDetail(rightSide.mats, false);
      leftTagEl.textContent = "BOTH SIDES: ORIGINAL FLAT";
      rightTagEl.textContent = "BOTH SIDES: ORIGINAL FLAT";
      leftTagEl.className = "side-badge flat";
      rightTagEl.className = "side-badge flat";
    }
    document.querySelectorAll<HTMLButtonElement>("[data-mode]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.mode === mode);
    });
  }

  // Smooth camera transitions between presets
  let animTargetPos: THREE.Vector3 | null = null;
  let animTargetLook: THREE.Vector3 | null = null;

  function selectPreset(id: CameraPresetId) {
    const p = CAMERA_PRESETS[id];
    animTargetPos = new THREE.Vector3(...p.pos);
    animTargetLook = new THREE.Vector3(...p.target);
    statusEl.textContent = p.note;
    document.querySelectorAll<HTMLButtonElement>("[data-preset]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.preset === id);
    });
  }

  // Cancel preset lerp when user drags camera manually
  controls.addEventListener("start", () => {
    animTargetPos = null;
    animTargetLook = null;
  });

  // Wire controls
  document.querySelectorAll<HTMLButtonElement>("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.preset as CameraPresetId;
      if (CAMERA_PRESETS[id]) selectPreset(id);
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.dataset.mode as CompareMode;
      setCompareMode(mode);
    });
  });

  let autoSweep = true;
  let sweepPhase = 0;

  autoSweepBtn.addEventListener("click", () => {
    autoSweep = !autoSweep;
    autoSweepBtn.classList.toggle("active", autoSweep);
    autoSweepBtn.textContent = autoSweep ? "Auto-Sweep Light: ON" : "Auto-Sweep Light: OFF";
  });

  sweepRange.addEventListener("input", () => {
    autoSweep = false;
    autoSweepBtn.classList.remove("active");
    autoSweepBtn.textContent = "Auto-Sweep Light: OFF";
    const angle = (Number(sweepRange.value) / 100) * Math.PI * 2;
    sweepPhase = angle;
  });

  setCompareMode("split");
  selectPreset("overview");

  function handleResize() {
    const parent = canvas.parentElement!;
    const w = parent.clientWidth;
    const h = parent.clientHeight;
    renderer.setSize(w, h, false);
    camera.aspect = w / Math.max(1, h);
    camera.updateProjectionMatrix();
  }
  window.addEventListener("resize", handleResize);
  handleResize();

  let lastTs = performance.now();
  function tick(now: number) {
    requestAnimationFrame(tick);
    const dt = Math.min(0.05, (now - lastTs) / 1000);
    lastTs = now;

    if (autoSweep) {
      sweepPhase += dt * 0.72;
      sweepRange.value = String(Math.round(((sweepPhase % (Math.PI * 2)) / (Math.PI * 2)) * 100));
    }

    // Sweep the raking tabletop lamp across both sides symmetrically so specular/normal grain dances
    const lx = Math.sin(sweepPhase) * 4.4;
    const lz = 1.6 + Math.cos(sweepPhase) * 2.6;
    sweepLight.position.set(lx, 2.15, lz);

    if (animTargetPos && animTargetLook) {
      camera.position.lerp(animTargetPos, 0.1);
      controls.target.lerp(animTargetLook, 0.1);
      if (
        camera.position.distanceTo(animTargetPos) < 0.015 &&
        controls.target.distanceTo(animTargetLook) < 0.015
      ) {
        camera.position.copy(animTargetPos);
        controls.target.copy(animTargetLook);
        animTargetPos = null;
        animTargetLook = null;
      }
    }

    controls.update();
    renderer.render(scene, camera);
  }
  requestAnimationFrame(tick);

  // Expose tiny verification hook for automated inspection
  (window as unknown as Record<string, unknown>).__tabletopStudio = {
    selectPreset,
    setCompareMode,
    getCompareMode: () => compareMode,
  };
}

bootstrap();
