import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { SealedPreviewStage } from "../../components/stage/SealedPreviewStage";
import {
  CardZoomOverlay,
  StageZoomOverlay,
  computeCardZoomOrigin,
  computeZoomOrigin,
  resolveZoomCardRotation,
  type CardZoomCard,
} from "../cards/CardZoomOverlay";
import {
  applyZoomLiftedState,
  INITIAL_ORIGIN_ZOOM_STATE,
  originZoomReducer,
  resolveOriginRect,
  type OriginZoomState,
  type SealedZoomProduct,
} from "./event-card-inspection";

export interface UseOriginZoomOptions {
  /** Resets active & lifted zoom state whenever this identity key changes. */
  resetKey?: string | null;
  /** Optional fallback portal container when `sourceEl` is unavailable (e.g. enclosing `<dialog>`). */
  fallbackPortalTarget?: (() => Element | null) | undefined;
  /** Invoked when zoom is dismissed (e.g. to restore keyboard focus). */
  onClose?: (() => void) | undefined;
}

export interface OriginZoomController {
  state: OriginZoomState;
  isOpen: boolean;
  openCard: (
    card: CardZoomCard,
    sourceEl: HTMLElement | null,
    options?: { sourceKey?: string | null; portalTarget?: Element | null },
  ) => void;
  openSealed: (
    product: SealedZoomProduct,
    sourceEl: HTMLElement | null,
    options?: { sourceKey?: string | null; portalTarget?: Element | null },
  ) => void;
  close: () => void;
  completeExit: () => void;
  reset: () => void;
}

/**
 * Shared origin-tracked inspection lifecycle hook for Limited, Events, and
 * League surfaces. Captures the real clicked/selected element rect, hides the
 * originating element cleanly while lifted (avoiding duplicate card visibility),
 * and restores it deterministically on exit completion, subject switch, or unmount.
 */
export function useOriginZoom(
  options: UseOriginZoomOptions = {},
): OriginZoomController {
  const [state, setState] = useState<OriginZoomState>(INITIAL_ORIGIN_ZOOM_STATE);
  const onCloseRef = useRef(options.onClose);
  onCloseRef.current = options.onClose;
  const fallbackPortalRef = useRef(options.fallbackPortalTarget);
  fallbackPortalRef.current = options.fallbackPortalTarget;

  useEffect(() => {
    if (options.resetKey === undefined) return;
    setState((prev) => originZoomReducer(prev, { type: "reset" }));
  }, [options.resetKey]);

  // Deterministically hide the originating DOM element while zoomed/returning
  // and restore its exact inline style + attribute on exit, target switch, or unmount.
  useLayoutEffect(() => {
    const el = state.liftedEl;
    if (!el) return;
    return applyZoomLiftedState(el);
  }, [state.liftedEl]);

  const openCard = useCallback(
    (
      card: CardZoomCard,
      sourceEl: HTMLElement | null,
      openOptions?: { sourceKey?: string | null; portalTarget?: Element | null },
    ): void => {
      const sourceRect = resolveOriginRect(sourceEl);
      const rotation = resolveZoomCardRotation(card);
      const isSideways = rotation === 90 || rotation === 270;
      const origin = sourceRect
        ? computeCardZoomOrigin(sourceRect, { rotated: isSideways })
        : null;
      const portalTarget =
        openOptions?.portalTarget !== undefined
          ? openOptions.portalTarget
          : (sourceEl?.closest("dialog") ?? fallbackPortalRef.current?.() ?? null);
      setState((prev) =>
        originZoomReducer(prev, {
          type: "open_card",
          card,
          sourceEl,
          sourceKey: openOptions?.sourceKey ?? null,
          sourceRect,
          origin,
          portalTarget,
        }),
      );
    },
    [],
  );

  const openSealed = useCallback(
    (
      product: SealedZoomProduct,
      sourceEl: HTMLElement | null,
      openOptions?: { sourceKey?: string | null; portalTarget?: Element | null },
    ): void => {
      const sourceRect = resolveOriginRect(sourceEl);
      const origin = sourceRect
        ? computeZoomOrigin(sourceRect, { aspectRatio: 1, maxWidth: 500 })
        : null;
      const portalTarget =
        openOptions?.portalTarget !== undefined
          ? openOptions.portalTarget
          : (sourceEl?.closest("dialog") ?? fallbackPortalRef.current?.() ?? null);
      setState((prev) =>
        originZoomReducer(prev, {
          type: "open_sealed",
          product,
          sourceEl,
          sourceKey: openOptions?.sourceKey ?? null,
          origin,
          portalTarget,
        }),
      );
    },
    [],
  );

  const close = useCallback((): void => {
    setState((prev) => originZoomReducer(prev, { type: "close" }));
    onCloseRef.current?.();
  }, []);

  const completeExit = useCallback((): void => {
    setState((prev) => originZoomReducer(prev, { type: "exit_complete" }));
  }, []);

  const reset = useCallback((): void => {
    setState((prev) => originZoomReducer(prev, { type: "reset" }));
  }, []);

  return useMemo(
    () => ({
      state,
      isOpen: state.active !== null && !state.closing,
      openCard,
      openSealed,
      close,
      completeExit,
      reset,
    }),
    [state, openCard, openSealed, close, completeExit, reset],
  );
}

/**
 * Unified card + sealed-product inspection overlay driven by `useOriginZoom`.
 * Eliminates duplicated zoom state and overlay wiring across Draft, Limited
 * Deckbuilding, Tournament Decks, Host Table, Table Lobby, and League Events.
 */
export function EventMediaZoomOverlay({
  zoom,
  sealedSize = 460,
}: {
  zoom: OriginZoomController;
  sealedSize?: number;
}): ReactElement {
  const activeCard =
    zoom.state.active?.kind === "card" ? zoom.state.active : null;
  const activeSealed =
    zoom.state.active?.kind === "sealed" ? zoom.state.active : null;
  const closing = zoom.state.closing;

  return (
    <>
      <CardZoomOverlay
        card={activeCard?.card ?? null}
        closing={closing}
        sourceRect={activeCard?.sourceRect ?? null}
        origin={activeCard?.origin ?? null}
        portalTarget={activeCard?.portalTarget ?? null}
        onClose={zoom.close}
        onExitComplete={zoom.completeExit}
      />
      <StageZoomOverlay
        isOpen={activeSealed !== null && !closing}
        ariaLabel={activeSealed?.product.title ?? ""}
        origin={activeSealed?.origin ?? null}
        portalTarget={activeSealed?.portalTarget ?? null}
        onClose={zoom.close}
        onExitComplete={zoom.completeExit}
      >
        {activeSealed && (
          <SealedPreviewStage
            setCode={activeSealed.product.setCode}
            setName={activeSealed.product.setName}
            title={activeSealed.product.title}
            productLine={activeSealed.product.productLine}
            modelKind={activeSealed.product.modelKind}
            artUrl={activeSealed.product.artUrl ?? null}
            size={sealedSize}
            interactive
            zoomable={false}
            framed={false}
          />
        )}
      </StageZoomOverlay>
    </>
  );
}
