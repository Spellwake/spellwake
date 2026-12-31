import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  buildCroppedPortraitTexture,
  configureEmblemStudioLights,
  createPortraitSealModel,
  loadSealTemplate,
} from "@spellwake/rank-emblem";
import { rankPortraits } from "../rank-portraits";
import { handExtent, prepareHand } from "./hand-materials";
import { SLEEVE_WIDTH } from "spellwake-renderer-benchmark/card-geometry";

export interface CardDrag {
  button: HTMLButtonElement;
  startX: number;
  startY: number;
  x: number;
  y: number;
}

export interface ModelPose {
  w: number;
  h: number;
  time: number;
  px: number;
  py: number;
  reduced: boolean;
  portrait: boolean;
  open: boolean;
  bind: number;
  cards: boolean;
  ranks: boolean;
  flight: number;
  depart: number;
  tucked: number;
  gather: number;
  appear: number;
  leave: number;
}

// Blit a single perspective scene per group. The canvas tracks the group center
// in screen space, leaving depth, occlusion and every rotation to the meshes.
function studio(selector: string, extent: number) {
  const canvas = document.querySelector<HTMLCanvasElement>(selector)!;
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(27, 1, 0.5, 80);
  function setLens(fov: number) {
    if (camera.fov === fov && camera.position.z) return;
    camera.fov = fov;
    camera.position.z = extent / (2 * Math.tan(THREE.MathUtils.degToRad(fov / 2)));
    camera.updateProjectionMatrix();
    camera.updateMatrixWorld();
  }
  setLens(27);
  return {
    scene,
    camera,
    setLens,
    canvas,
    compiling: false,
    needsCompile: true,
    draw(size: number, x: number, y: number, minDpr = 1, viewport?: ModelPose) {
      // Never force synchronous WebGL shader compilation during scroll; wait for compileAsync.
      if (this.compiling || this.needsCompile) return;
      const width = viewport?.w ?? Math.round(size);
      const height = viewport?.h ?? Math.round(size);
      canvas.style.left = (viewport ? width / 2 : x) + "px";
      canvas.style.top = (viewport ? height / 2 : y) + "px";
      canvas.style.width = width + "px";
      canvas.style.height = height + "px";
      // Extend the same camera to the full viewport only while a card is out of the fan.
      if (viewport) {
        camera.zoom = size / height;
        camera.setViewOffset(width, height, width / 2 - x, height / 2 - y, width, height);
      }
      const dpr = Math.min(Math.max(window.devicePixelRatio || 1, minDpr), 2, 1440 / Math.round(size));
      sharedWebGLStudio.renderAndBlit(scene, camera, canvas, width, height, dpr, 1.12);
      if (viewport) {
        camera.aspect = camera.zoom = 1;
        camera.clearViewOffset();
      }
    },
  };
}

export function prepareModels(
  cards: HTMLButtonElement[],
  portraits: HTMLImageElement[],
  signal: AbortSignal,
  redraw: () => void,
) {
  const renderer = sharedWebGLStudio.getRenderer();
  if (!renderer || signal.aborted) return;
  const hand = studio("#fan canvas", handExtent);
  const ranks = studio("#ranks canvas", 2.43 * 1.85);
  const env = configureEmblemStudioLights(ranks.scene, renderer);
  hand.scene.environment = env;
  const key = new THREE.DirectionalLight(0xfff7eb, 1.75);
  key.position.set(-2, 3, 5);
  const edge = new THREE.DirectionalLight(0xe5edff, 2.4);
  edge.position.set(-4, -2, 1);
  const bounce = new THREE.DirectionalLight(0xffebd4, 1.15);
  bounce.position.set(3, -4, -1);
  hand.scene.add(key, edge, bounce, new THREE.HemisphereLight(0xffffff, 0xe3e5ff, 1.25));
  signal.addEventListener("abort", () => env?.dispose(), { once: true });

  // Coalesce arrivals, precompile every shader variant asynchronously (including
  // initially hidden meshes like the instanced sleeve stack and card etching), and
  // only render/blit after compileAsync completes so scrolling never stalls on D3D11/ANGLE.
  const pending = new Set<ReturnType<typeof studio>>();
  const scratch = document.createElement("canvas");
  function flushWarm(stage: ReturnType<typeof studio>) {
    if (signal.aborted || !renderer || stage.compiling) return;
    stage.compiling = true;
    stage.needsCompile = false;
    const hidden: THREE.Object3D[] = [];
    stage.scene.traverse((obj) => {
      if (!obj.visible) {
        hidden.push(obj);
        obj.visible = true;
      }
    });
    let compilation: Promise<THREE.Object3D>;
    try {
      compilation = renderer.compileAsync(stage.scene, stage.camera);
    } finally {
      for (const obj of hidden) obj.visible = false;
    }
    void compilation
      .then(() => {
        stage.compiling = false;
        if (signal.aborted) return;
        if (stage.needsCompile) {
          flushWarm(stage);
          return;
        }
        if (!stage.canvas.style.width) {
          sharedWebGLStudio.renderAndBlit(stage.scene, stage.camera, scratch, 32, 32, 1, 1.12);
        }
        redraw();
      })
      .catch(() => {
        stage.compiling = false;
        stage.needsCompile = false;
        if (!signal.aborted) redraw();
      });
  }
  function warm(stage: ReturnType<typeof studio>) {
    if (signal.aborted) return;
    stage.needsCompile = true;
    if (pending.has(stage) || stage.compiling) return;
    pending.add(stage);
    requestAnimationFrame(() => {
      pending.delete(stage);
      flushWarm(stage);
    });
  }
  const layoutHand = prepareHand(cards, hand.scene, hand.camera, signal, () => warm(hand));
  warm(hand);
  const seals: THREE.Group[] = [];
  const credits = document.querySelectorAll<HTMLAnchorElement>(".portrait-credits a");
  portraits.forEach(async (image, i) => {
    const spec = rankPortraits[i];
    try {
      const template = await loadSealTemplate(image.dataset.model!);
      if (signal.aborted) return;
      const { model, aperture, gems } = createPortraitSealModel(template, spec.seal, null);
      seals[i] = model;
      ranks.scene.add(model);
      signal.addEventListener(
        "abort",
        () => {
          aperture.map?.dispose();
          aperture.dispose();
          gems?.dispose();
        },
        { once: true },
      );
      warm(ranks);
      if (!image.src) return;
      await image.decode();
      if (signal.aborted) return;
      const portrait = buildCroppedPortraitTexture(image, spec.crop);
      if (!portrait) return;
      aperture.map = portrait;
      aperture.color.setHex(0xffffff);
      aperture.needsUpdate = true;
      credits[i].hidden = false;
      warm(ranks);
    } catch (error) {
      if (!signal.aborted && !seals[i]) console.warn("Could not load rank", spec.rank, error);
    }
  });
  return (pose: ModelPose, drag: CardDrag | null) => {
    const { w, h, time, portrait, reduced, bind, px, py, flight, depart, tucked, appear, leave } = pose;
    const motion = reduced ? 0 : 1;
    if (pose.cards) {
      const width = portrait
        ? Math.min(0.33 * w, (0.184 - 0.018 * bind) * h)
        : Math.min(0.182 * w, 0.33 * h);
      const x = w * (portrait ? 0.5 : 0.676 - 0.386 * bind);
      const y =
        h *
          ((portrait ? 0.32 - bind * 0.03 : 0.5) +
            flight * (portrait ? 0.17 : 0.36) -
            tucked * 0.065 -
            depart * 0.81) +
        motion * (Math.sin(time * 0.79) * h * 0.008 + py * 8);
      const size = (width * handExtent) / SLEEVE_WIDTH;
      // A longer lens keeps the front and back sleeves aligned as the stack deepens.
      hand.setLens(THREE.MathUtils.lerp(27, 13, bind));
      const carrying = layoutHand(pose, size, x, y, drag);
      hand.canvas.parentElement!.toggleAttribute("data-carrying", carrying);
      // Supersample fine sleeve edges when the hand stacks at low pixel densities.
      hand.draw(size, x, y, bind > 0.6 ? 1.6 : 1, carrying ? pose : undefined);
    }
    if (pose.ranks) {
      const width = portrait ? Math.min(0.58 * w, 0.32 * h) : Math.min(0.3 * w, 0.5 * h);
      const x = w * (portrait ? 0.5 : 0.718);
      const y = h * ((portrait ? 0.331 : 0.5) + (1 - appear) * 0.48 - leave * 0.5);
      seals.forEach((model, i) => {
        const sign = i - 1;
        const behind = sign !== 0;
        model.scale.setScalar(behind ? 0.59 : 1);
        model.position.set(
          sign * 1.35 * (1 - leave) * appear,
          (behind ? -0.38 : 0) + motion * 0.05 * Math.sin(0.9 * time + i),
          behind ? -0.58 : 0,
        );
        model.rotation.set(
          0.03 + motion * (py * 0.45 + 0.075 * Math.sin(0.7 * time + i)),
          motion *
            (-sign * 0.41 +
              px * 0.83 +
              0.135 * Math.sin(0.8 * time + i) +
              (1 - appear) * 1.96 -
              leave * 2.01),
          0,
        );
      });
      ranks.draw(width * 1.85, x, y);
    }
  };
}
