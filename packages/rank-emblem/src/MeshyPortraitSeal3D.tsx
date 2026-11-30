import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import type { PortraitSealId } from "./emblem-spec";
import { configureEmblemStudioLights } from "./emblem-studio";
import {
  buildMeshyGemOverlays,
  type DisposableGemAttachment,
} from "./meshy-gem-overlays";

export interface PortraitCropRect {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
}

export interface MeshyPortraitSeal3DProps {
  /** Canonical 27-seal identifier (default-unbadged, ranked-*, or patreon-*). */
  sealId: PortraitSealId;
  /** Base URL serving `<sealId>.glb` files (e.g. `/seals/glb` or CDN base). */
  glbBaseUrl: string;
  /** Optional Scryfall / player portrait art URL rendered inside the recessed circular aperture. */
  portraitUrl?: string | null | undefined;
  /** Optional normalized crop `{ x: 0..1, y: 0..1, scale >= 1 }` matching CroppedArt. */
  portraitCrop?: PortraitCropRect | null | undefined;
  /** Fallback 2D WebP URL shown while GLB loads or if WebGL is unavailable. */
  fallbackImageUrl?: string | null | undefined;
  /** Rendered square CSS pixel size (default 220). */
  size?: number | undefined;
  /** Enable pointer drag to inspect the seal in 3D (default true). */
  interactive?: boolean | undefined;
  /** Enable gentle showcase sway animation (default true, disabled under reduced motion). */
  sway?: boolean | undefined;
  className?: string | undefined;
  ariaLabel?: string | undefined;
}

const gltfLoader = new GLTFLoader();
const templateCache = new Map<string, Promise<THREE.Group>>();

function loadSealTemplate(url: string): Promise<THREE.Group> {
  const cached = templateCache.get(url);
  if (cached) return cached;
  const p = gltfLoader.loadAsync(url).then((gltf) => {
    const root = gltf.scene;
    root.traverse((obj) => {
      if ((obj as THREE.Mesh).isMesh) {
        const mesh = obj as THREE.Mesh;
        const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
        for (const m of mats) {
          if (m && "envMapIntensity" in m) {
            (m as THREE.MeshStandardMaterial).envMapIntensity = 1.45;
          }
        }
      }
    });
    return root;
  });
  templateCache.set(url, p);
  p.catch(() => {
    templateCache.delete(url);
  });
  return p;
}

function loadCroppedPortraitTexture(
  url: string,
  crop: PortraitCropRect | null | undefined,
): Promise<THREE.CanvasTexture | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      const size = 512;
      const canvas = document.createElement("canvas");
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext("2d");
      if (!ctx) {
        resolve(null);
        return;
      }
      ctx.fillStyle = "#161b26";
      ctx.fillRect(0, 0, size, size);

      const iw = Math.max(1, img.naturalWidth);
      const ih = Math.max(1, img.naturalHeight);
      const zoom = Math.max(1, crop?.scale ?? 1);
      const cx = crop?.x ?? 0.5;
      const cy = crop?.y ?? 0.5;

      // Cover-fit the image into the square aperture, then apply normalized crop & scale
      const baseScale = Math.max(size / iw, size / ih) * zoom;
      const drawW = iw * baseScale;
      const drawH = ih * baseScale;
      const dx = size * 0.5 - cx * drawW;
      const dy = size * 0.5 - cy * drawH;
      const clampedX = Math.min(0, Math.max(size - drawW, dx));
      const clampedY = Math.min(0, Math.max(size - drawH, dy));

      ctx.drawImage(img, clampedX, clampedY, drawW, drawH);

      // Subtle inner bezel vignette so the flat matte portrait seats naturally inside the recessed ring
      const vig = ctx.createRadialGradient(
        size * 0.5,
        size * 0.5,
        size * 0.36,
        size * 0.5,
        size * 0.5,
        size * 0.52,
      );
      vig.addColorStop(0, "rgba(0,0,0,0)");
      vig.addColorStop(1, "rgba(4,7,14,0.28)");
      ctx.fillStyle = vig;
      ctx.fillRect(0, 0, size, size);

      const tex = new THREE.CanvasTexture(canvas);
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.anisotropy = 4;
      tex.needsUpdate = true;
      resolve(tex);
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * Interactive 3D WebGL portrait seal powered by the locked Meshy GLBs and 5-layer sparkling
 * refractive gemstones. Lazy-load this component on Hero Profile & Badge Picker surfaces so
 * Three.js never bloats the main navigation or match HUD bundle.
 */
export function MeshyPortraitSeal3D({
  sealId,
  glbBaseUrl,
  portraitUrl = null,
  portraitCrop = null,
  fallbackImageUrl = null,
  size = 220,
  interactive = true,
  sway = true,
  className,
  ariaLabel,
}: MeshyPortraitSeal3DProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);

  const cropX = portraitCrop?.x ?? 0.5;
  const cropY = portraitCrop?.y ?? 0.5;
  const cropScale = portraitCrop?.scale ?? 1;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let disposed = false;
    setReady(false);
    setFailed(false);

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({
        antialias: true,
        alpha: true,
        powerPreference: "high-performance",
      });
    } catch {
      setFailed(true);
      return;
    }

    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setSize(size, size, false);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.12;
    renderer.domElement.style.width = "100%";
    renderer.domElement.style.height = "100%";
    renderer.domElement.style.display = "block";
    renderer.domElement.style.cursor = interactive ? "grab" : "default";
    renderer.domElement.style.touchAction = interactive ? "none" : "auto";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const envTex = configureEmblemStudioLights(scene, renderer);
    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 100);
    camera.position.set(0, 0, 3.88);
    camera.lookAt(0, 0, 0);

    const pivot = new THREE.Group();
    scene.add(pivot);

    const reducedMotion =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

    let rotY = 0;
    let rotX = 0.03;
    let dragging = false;
    let prevX = 0;
    let prevY = 0;

    const onDown = (e: PointerEvent) => {
      if (!interactive) return;
      dragging = true;
      prevX = e.clientX;
      prevY = e.clientY;
      renderer.domElement.style.cursor = "grabbing";
      renderer.domElement.setPointerCapture(e.pointerId);
    };
    const onMove = (e: PointerEvent) => {
      if (!dragging) return;
      rotY += (e.clientX - prevX) * 0.012;
      rotX = Math.max(-0.85, Math.min(0.85, rotX + (e.clientY - prevY) * 0.009));
      prevX = e.clientX;
      prevY = e.clientY;
    };
    const onUp = () => {
      dragging = false;
      if (interactive) renderer.domElement.style.cursor = "grab";
    };

    if (interactive) {
      renderer.domElement.addEventListener("pointerdown", onDown);
      renderer.domElement.addEventListener("pointermove", onMove);
      renderer.domElement.addEventListener("pointerup", onUp);
      renderer.domElement.addEventListener("pointercancel", onUp);
    }

    const ownedMats: THREE.Material[] = [];
    let ownedPortraitTex: THREE.CanvasTexture | null = null;
    let gemAttachment: DisposableGemAttachment | null = null;
    let rafId = 0;
    let t = 0;

    const normalizedBase = glbBaseUrl.replace(/\/+$/, "");
    const glbUrl = `${normalizedBase}/${sealId}.glb`;

    void Promise.all([
      loadSealTemplate(glbUrl),
      portraitUrl
        ? loadCroppedPortraitTexture(portraitUrl, { x: cropX, y: cropY, scale: cropScale })
        : Promise.resolve(null),
    ])
      .then(([template, avatarTex]) => {
        if (disposed) {
          avatarTex?.dispose();
          return;
        }
        ownedPortraitTex = avatarTex;
        const cloned = template.clone(true);
        cloned.traverse((obj) => {
          if ((obj as THREE.Mesh).isMesh) {
            const mesh = obj as THREE.Mesh;
            if (mesh.name === "PortraitAperture") {
              const pMat = new THREE.MeshStandardMaterial({
                color: avatarTex ? 0xffffff : 0x262d3a,
                map: avatarTex ?? null,
                metalness: 0.04,
                roughness: 0.62,
                side: THREE.DoubleSide,
              });
              mesh.material = pMat;
              ownedMats.push(pMat);
            }
          }
        });

        gemAttachment = buildMeshyGemOverlays(sealId);
        if (gemAttachment) {
          cloned.add(gemAttachment.group);
        }

        pivot.add(cloned);
        setReady(true);

        const renderFrame = () => {
          if (disposed) return;
          rafId = requestAnimationFrame(renderFrame);
          t += 0.016;
          const allowSway = sway && !reducedMotion && !dragging;
          const swayY = allowSway ? Math.sin(t * 0.72) * 0.24 : 0;
          const swayX = allowSway ? Math.sin(t * 0.45) * 0.05 : 0;
          pivot.rotation.y = rotY + swayY;
          pivot.rotation.x = rotX + swayX;
          if (!reducedMotion) {
            gemAttachment?.update(t);
          }
          renderer.render(scene, camera);
        };
        renderFrame();
      })
      .catch(() => {
        if (!disposed) setFailed(true);
      });

    return () => {
      disposed = true;
      cancelAnimationFrame(rafId);
      if (interactive) {
        renderer.domElement.removeEventListener("pointerdown", onDown);
        renderer.domElement.removeEventListener("pointermove", onMove);
        renderer.domElement.removeEventListener("pointerup", onUp);
        renderer.domElement.removeEventListener("pointercancel", onUp);
      }
      gemAttachment?.dispose();
      ownedPortraitTex?.dispose();
      for (const m of ownedMats) m.dispose();
      envTex?.dispose();
      renderer.dispose();
      if (renderer.domElement.parentElement === host) {
        host.removeChild(renderer.domElement);
      }
    };
  }, [sealId, glbBaseUrl, portraitUrl, cropX, cropY, cropScale, size, interactive, sway]);

  return (
    <div
      ref={hostRef}
      className={className}
      role="img"
      aria-label={ariaLabel}
      style={{
        width: size,
        height: size,
        position: "relative",
        display: "inline-block",
      }}
    >
      {(!ready || failed) && fallbackImageUrl ? (
        <img
          src={fallbackImageUrl}
          alt=""
          aria-hidden="true"
          style={{
            position: "absolute",
            inset: 0,
            width: "100%",
            height: "100%",
            objectFit: "contain",
            pointerEvents: "none",
          }}
        />
      ) : null}
    </div>
  );
}
