import { useEffect, useRef, type ReactElement } from "react";
import * as THREE from "three";
import {
  DEFAULT_PRODUCT_SKIN,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";
import { buildSealedProductModel } from "./product-geometry";
import { configureProductStudioLights } from "./product-studio";

export interface SealedProduct3DProps {
  readonly kind: SealedProductModelKind;
  readonly skin?: SealedProductSkin;
  readonly openProgress?: number;
  readonly size?: number;
  readonly interactive?: boolean;
  readonly reducedMotion?: boolean;
  readonly className?: string;
}

/**
 * Interactive 3D renderer for any of Spellwake's 11 canonical sealed Magic product-line forms.
 */
export function SealedProduct3D({
  kind,
  skin = DEFAULT_PRODUCT_SKIN,
  openProgress = 0,
  size = 200,
  interactive = true,
  reducedMotion = false,
  className,
}: SealedProduct3DProps): ReactElement {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const modelRef = useRef<ReturnType<typeof buildSealedProductModel> | null>(null);
  const renderOnceRef = useRef<(() => void) | null>(null);
  const openProgressRef = useRef<number>(openProgress);
  openProgressRef.current = openProgress;

  const {
    setCode,
    title,
    primaryColor,
    accentColor,
    trimColor,
    finish,
    artUrl = null,
    secondaryArtUrl = null,
    commanderCardUrl = null,
    dropCardUrls,
    symbolUrl = null,
    packTier,
    packThickness,
    packCount,
    retailBadgeOverride = null,
    contentsLineOverride = null,
    legalityScope,
  } = skin;
  const dropCardUrlsKey = dropCardUrls?.filter(Boolean).join("|") ?? "";

  useEffect(() => {
    const container = hostRef.current;
    if (!container) return;

    const prefersReduced =
      reducedMotion ||
      (typeof window !== "undefined" &&
        window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true);

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      return;
    }

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    renderer.setPixelRatio(dpr);
    renderer.setSize(size, size, false);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.08;
    renderer.setClearColor(0x000000, 0);
    renderer.domElement.style.width = `${size}px`;
    renderer.domElement.style.height = `${size}px`;
    renderer.domElement.style.display = "block";
    container.replaceChildren(renderer.domElement);

    const scene = new THREE.Scene();
    const environment = configureProductStudioLights(scene, renderer);

    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 28);
    const isBoosterPack = kind === "booster_pack";
    camera.position.set(
      isBoosterPack ? 0.36 : 0.55,
      isBoosterPack ? 0.28 : 0.45,
      isBoosterPack ? 3.05 : 4.3,
    );
    camera.lookAt(0, 0, 0);

    const model = buildSealedProductModel(kind, {
      setCode,
      title,
      primaryColor,
      accentColor,
      trimColor,
      finish,
      artUrl,
      secondaryArtUrl,
      commanderCardUrl,
      ...(dropCardUrls && dropCardUrls.length > 0 ? { dropCardUrls } : {}),
      symbolUrl,
      ...(packTier ? { packTier } : {}),
      ...(packThickness ? { packThickness } : {}),
      ...(packCount !== undefined ? { packCount } : {}),
      retailBadgeOverride,
      contentsLineOverride,
      ...(legalityScope ? { legalityScope } : {}),
    });
    model.setOpenProgress(openProgressRef.current);
    modelRef.current = model;
    const pivot = new THREE.Group();
    pivot.add(model.group);
    scene.add(pivot);

    const recenterModel = () => {
      model.group.position.set(0, 0, 0);
      model.group.updateMatrixWorld(true);
      const box = new THREE.Box3().setFromObject(model.group);
      if (!box.isEmpty()) {
        const center = new THREE.Vector3();
        box.getCenter(center);
        model.group.position.set(-center.x, -center.y, -center.z);
      }
    };
    recenterModel();

    let targetRotX = 0.08;
    let targetRotY = -0.32;
    let rafId = 0;
    let disposed = false;

    const renderStatic = () => {
      if (disposed) return;
      pivot.rotation.set(0.08, -0.32, 0);
      renderer.render(scene, camera);
    };
    renderOnceRef.current = prefersReduced ? renderStatic : null;

    const onPointerMove = (event: PointerEvent) => {
      if (!interactive || prefersReduced) return;
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const nx = ((event.clientX - rect.left) / rect.width) * 2 - 1;
      const ny = ((event.clientY - rect.top) / rect.height) * 2 - 1;
      targetRotY = -0.32 + nx * 0.55;
      targetRotX = 0.08 + ny * 0.3;
    };

    const onPointerLeave = () => {
      targetRotX = 0.08;
      targetRotY = -0.32;
    };

    if (interactive) {
      container.addEventListener("pointermove", onPointerMove);
      container.addEventListener("pointerleave", onPointerLeave);
    }

    const startMs = performance.now();
    const renderFrame = (nowMs: number) => {
      if (disposed) return;
      if (prefersReduced) {
        renderStatic();
        return;
      }
      const elapsedSec = (nowMs - startMs) * 0.001;
      const idleYaw = Math.sin(elapsedSec * 0.7) * 0.12;
      pivot.rotation.x += (targetRotX - pivot.rotation.x) * 0.1;
      pivot.rotation.y += (targetRotY + idleYaw - pivot.rotation.y) * 0.1;
      renderer.render(scene, camera);
      rafId = requestAnimationFrame(renderFrame);
    };

    renderer.domElement.style.opacity = "0";
    renderer.domElement.style.transition = prefersReduced
      ? "none"
      : "opacity 160ms ease";

    void model.ready.then(() => {
      if (disposed) return;
      recenterModel();
      if (prefersReduced) {
        renderStatic();
      } else {
        renderer.render(scene, camera);
        rafId = requestAnimationFrame(renderFrame);
      }
      renderer.domElement.style.opacity = "1";
    });

    return () => {
      disposed = true;
      modelRef.current = null;
      renderOnceRef.current = null;
      if (rafId) cancelAnimationFrame(rafId);
      if (interactive) {
        container.removeEventListener("pointermove", onPointerMove);
        container.removeEventListener("pointerleave", onPointerLeave);
      }
      scene.remove(pivot);
      model.dispose();
      environment?.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      container.replaceChildren();
    };
  }, [
    kind,
    setCode,
    title,
    primaryColor,
    accentColor,
    trimColor,
    finish,
    artUrl,
    secondaryArtUrl,
    commanderCardUrl,
    dropCardUrlsKey,
    symbolUrl,
    packTier,
    packThickness,
    packCount,
    retailBadgeOverride,
    contentsLineOverride,
    legalityScope,
    size,
    interactive,
    reducedMotion,
  ]);

  // Articulate lid/slipcase open progress without recreating the WebGL context.
  useEffect(() => {
    modelRef.current?.setOpenProgress(openProgress);
    renderOnceRef.current?.();
  }, [openProgress]);

  return (
    <div
      ref={hostRef}
      role="img"
      aria-label={`${title} (${kind.replace(/_/g, " ")})`}
      className={className}
      style={{
        width: size,
        height: size,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        marginInline: "auto",
        flexShrink: 0,
      }}
    />
  );
}
