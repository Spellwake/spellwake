import { useEffect, useRef, type ReactElement } from "react";
import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  DEFAULT_PRODUCT_SKIN,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";
import { buildSealedProductModel } from "./product-geometry";
import {
  configureProductStudioLights,
  getProductStudioEnvironment,
} from "./product-studio";

export interface SealedProduct3DProps {
  readonly kind: SealedProductModelKind;
  readonly skin?: SealedProductSkin;
  readonly openProgress?: number;
  readonly size?: number;
  readonly interactive?: boolean;
  /** Pause the live WebGL render loop (e.g. while hidden behind a zoomed copy). */
  readonly paused?: boolean;
  readonly reducedMotion?: boolean;
  readonly className?: string;
  /** Called once the 3D model finishes loading and its first frame is blitted. */
  readonly onReady?: () => void;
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
  paused = false,
  reducedMotion = false,
  className,
  onReady,
}: SealedProduct3DProps): ReactElement {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const modelRef = useRef<ReturnType<typeof buildSealedProductModel> | null>(null);
  const applyOpenProgressRef = useRef<((progress: number) => void) | null>(null);
  const renderOnceRef = useRef<(() => void) | null>(null);
  const openProgressRef = useRef<number>(openProgress);
  openProgressRef.current = openProgress;
  const pausedRef = useRef<boolean>(paused);
  pausedRef.current = paused;
  const onReadyRef = useRef<(() => void) | undefined>(onReady);
  onReadyRef.current = onReady;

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
    hideInnerBoosterPacks = false,
    diceId = null,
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

    const sharedRenderer = sharedWebGLStudio.getRenderer();
    if (!sharedRenderer) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const displayCanvas = document.createElement("canvas");
    displayCanvas.style.width = "100%";
    displayCanvas.style.height = "100%";
    displayCanvas.style.maxWidth = "100%";
    displayCanvas.style.maxHeight = "100%";
    displayCanvas.style.objectFit = "contain";
    displayCanvas.style.display = "block";
    // Keep any previous rendered canvas visible while a skin update loads
    // its new textures, preventing a blank blink between placeholder & pulled art.
    const hadPreviousCanvas = container.childElementCount > 0;
    if (!hadPreviousCanvas) {
      container.replaceChildren(displayCanvas);
    }

    const scene = new THREE.Scene();
    configureProductStudioLights(scene, sharedRenderer);

    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 28);
    const isBoosterPack = kind === "booster_pack";
    const closedCamPos = new THREE.Vector3(
      isBoosterPack ? 0.34 : 0.55,
      isBoosterPack ? 0.24 : 0.45,
      isBoosterPack ? 3.32 : 4.3,
    );
    const closedLookAt = new THREE.Vector3(0, 0, 0);
    // Tall top-opening boxes (e.g. vintage tuck boxes, commander precons, starter kits)
    // lift their lid and reveal cards above the closed silhouette; pull back and crane
    // up gently as openProgress approaches 1 so cards and lids never clip at the top.
    const openCamOffset =
      kind === "vintage_deck_box" ||
      kind === "commander_precon_box" ||
      kind === "planeswalker_window_box" ||
      kind === "theme_booster" ||
      kind === "scene_box" ||
      kind === "starter_kit_box"
        ? { pos: new THREE.Vector3(0.08, 0.44, 1.68), lookY: 0.28 }
        : kind === "secret_lair_sleeve" || kind === "spellbook_vault"
          ? { pos: new THREE.Vector3(0.04, 0.26, 1.15), lookY: 0.18 }
          : kind === "multiplayer_board_box" ||
              kind === "booster_box" ||
              kind === "collector_display_box" ||
              kind === "bundle_box" ||
              kind === "prerelease_pack" ||
              kind === "collector_vault_box" ||
              kind === "master_carton"
            ? { pos: new THREE.Vector3(0.05, 0.32, 0.85), lookY: 0.22 }
            : { pos: new THREE.Vector3(0, 0, 0), lookY: 0 };

    const updateCameraForProgress = (progress: number) => {
      const p = Number.isFinite(progress) ? Math.max(0, Math.min(1, progress)) : 0;
      camera.position.set(
        closedCamPos.x + openCamOffset.pos.x * p,
        closedCamPos.y + openCamOffset.pos.y * p,
        closedCamPos.z + openCamOffset.pos.z * p,
      );
      camera.lookAt(closedLookAt.x, closedLookAt.y + openCamOffset.lookY * p, closedLookAt.z);
    };
    updateCameraForProgress(openProgressRef.current);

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
      ...(hideInnerBoosterPacks ? { hideInnerBoosterPacks: true } : {}),
      ...(diceId ? { diceId } : {}),
      ...(legalityScope ? { legalityScope } : {}),
    });
    model.setOpenProgress(openProgressRef.current);
    modelRef.current = model;
    applyOpenProgressRef.current = (progress: number) => {
      model.setOpenProgress(progress);
      updateCameraForProgress(progress);
    };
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

    const restRotX = 0.08;
    const restRotY = -0.32;
    let targetRotX = restRotX;
    let targetRotY = restRotY;
    pivot.rotation.set(restRotX, restRotY, 0);
    let settling = false;
    let disposed = false;

    const onPointerMove = (event: PointerEvent) => {
      if (!interactive || prefersReduced) return;
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const nx = ((event.clientX - rect.left) / rect.width) * 2 - 1;
      const ny = ((event.clientY - rect.top) / rect.height) * 2 - 1;
      settling = true;
      targetRotY = restRotY + nx * 0.55;
      targetRotX = restRotX + ny * 0.3;
      sharedWebGLStudio.wake();
    };

    const onPointerLeave = () => {
      targetRotX = restRotX;
      targetRotY = restRotY;
      settling = true;
      sharedWebGLStudio.wake();
    };

    if (interactive) {
      container.addEventListener("pointermove", onPointerMove);
      container.addEventListener("pointerleave", onPointerLeave);
    }

    let ready = false;
    const blitOnce = () => {
      if (disposed || !ready || pausedRef.current) return;
      sharedWebGLStudio.renderAndBlit(
        scene,
        camera,
        displayCanvas,
        size,
        size,
        dpr,
        1.08,
      );
    };
    renderOnceRef.current = blitOnce;

    const onContextRestored = () => {
      if (disposed) return;
      const renderer = sharedWebGLStudio.getRenderer();
      if (!renderer) return;
      scene.environment = getProductStudioEnvironment(renderer);
      if (ready) blitOnce();
    };
    sharedRenderer.domElement.addEventListener(
      "webglcontextrestored",
      onContextRestored,
    );

    const unregisterLive = sharedWebGLStudio.registerLive({
      id: `sealed-product:${kind}:${Math.random().toString(36).slice(2)}`,
      isActive: () =>
        !disposed &&
        ready &&
        !prefersReduced &&
        !pausedRef.current &&
        settling,
      render: (_renderer, _nowMs, dtSec) => {
        if (disposed) return;
        const damp = 1 - Math.exp(-7.5 * dtSec);
        pivot.rotation.x += (targetRotX - pivot.rotation.x) * damp;
        pivot.rotation.y += (targetRotY - pivot.rotation.y) * damp;
        if (
          Math.abs(targetRotX - pivot.rotation.x) < 0.0015 &&
          Math.abs(targetRotY - pivot.rotation.y) < 0.0015
        ) {
          pivot.rotation.x = targetRotX;
          pivot.rotation.y = targetRotY;
          settling = false;
        }
        blitOnce();
      },
    });

    displayCanvas.style.opacity = hadPreviousCanvas ? "1" : "0";
    displayCanvas.style.transition = prefersReduced
      ? "none"
      : "opacity 160ms ease";

    void model.ready.then(() => {
      if (disposed) return;
      recenterModel();
      applyOpenProgressRef.current?.(openProgressRef.current);
      ready = true;
      blitOnce();
      if (hadPreviousCanvas && displayCanvas.parentElement !== container) {
        container.replaceChildren(displayCanvas);
      }
      if (!prefersReduced && settling) sharedWebGLStudio.wake();
      displayCanvas.style.opacity = "1";
      onReadyRef.current?.();
    });

    return () => {
      disposed = true;
      modelRef.current = null;
      applyOpenProgressRef.current = null;
      renderOnceRef.current = null;
      unregisterLive();
      sharedRenderer.domElement.removeEventListener(
        "webglcontextrestored",
        onContextRestored,
      );
      if (interactive) {
        container.removeEventListener("pointermove", onPointerMove);
        container.removeEventListener("pointerleave", onPointerLeave);
      }
      scene.remove(pivot);
      model.dispose();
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
    hideInnerBoosterPacks,
    diceId,
    legalityScope,
    size,
    interactive,
    reducedMotion,
  ]);

  // Wake the shared studio loop and repaint any missed frame when resuming from pause.
  useEffect(() => {
    if (!paused) {
      renderOnceRef.current?.();
      sharedWebGLStudio.wake();
    }
  }, [paused]);

  // Articulate lid/slipcase open progress without recreating the WebGL context.
  useEffect(() => {
    applyOpenProgressRef.current?.(openProgress);
    renderOnceRef.current?.();
  }, [openProgress]);

  return (
    <div
      ref={hostRef}
      role="img"
      aria-label={`${title} (${kind.replace(/_/g, " ")})`}
      className={className}
      style={{
        height: "100%",
        width: "auto",
        maxWidth: "100%",
        maxHeight: "100%",
        aspectRatio: "1 / 1",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        cursor: interactive ? "grab" : undefined,
      }}
    />
  );
}
