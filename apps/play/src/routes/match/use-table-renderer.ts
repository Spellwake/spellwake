import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  mountLiveMatchScene,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type LiveMatchSceneOptions,
} from "@spellwake/game-scene";
import {
  buildSealGemOverlays,
  type PortraitSealId,
} from "@spellwake/rank-emblem";
import { sealGlbBaseUrl } from "../../account/seal-assets";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import { useActiveWearEffects } from "../../cosmetics/use-wear-effects";
import * as s from "./match-table.css";

type Events = Pick<
  LiveMatchSceneOptions,
  | "onLoadProgress" | "onProject" | "onMetrics" | "onPlaymatsReady"
  | "onDiceRoll" | "onPetInteract"
>;
export type TableRenderer = {
  canvas: HTMLCanvasElement;
  readonly playmatsReady: boolean;
  scene: LiveMatchSceneHandle;
  events: Events;
  load: LiveMatchSceneHandle["setRoom"];
};

/** A reservation and its live game share one WebGL context, room and camera.
 * Only the creator owns disposal. The live table takes over projection events. */
export function useTableRenderer(
  appearance: LiveMatchCosmeticsUpdate,
  onFailure: (error: unknown) => void,
  events: Events,
  prepared?: TableRenderer,
) {
  const host = useRef<HTMLDivElement>(null);
  const { cardEffect, sleeveEffect } = useActiveWearEffects();
  const initial = useRef({ appearance, onFailure, cardEffect, sleeveEffect });
  initial.current = { appearance, onFailure, cardEffect, sleeveEffect };
  const [owned, setOwned] = useState<TableRenderer>();
  const renderer = prepared ?? owned;
  useEffect(() => {
    if (prepared) return;
    const controller = new AbortController();
    let scene: LiveMatchSceneHandle | undefined;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        const canvas = document.createElement("canvas");
        // Give WebGL the stage size before it allocates a drawing buffer.
        // Resizing the default 300 × 150 buffer during the loader can stall it.
        const stage = host.current;
        if (stage && stage.clientWidth && stage.clientHeight) {
          canvas.width = stage.clientWidth;
          canvas.height = stage.clientHeight;
        }
        canvas.className = s.canvas;
        canvas.setAttribute("aria-hidden", "true");
        const listeners: Events = {};
        let playmatsReady = false;
        const options = initial.current;
        try {
          scene = mountLiveMatchScene(canvas, {
            ...options.appearance,
            waitForRoom: true,
            backSpec: options.appearance.backSpec ?? null,
            magicBackUrl: MAGIC_CARD_BACK_URL,
            cardEffect: options.cardEffect,
            sleeveEffect: options.sleeveEffect,
            playmatAssetBaseUrl: import.meta.env.BASE_URL,
            sealGlbBaseUrl: sealGlbBaseUrl(),
            buildSealGems: (sealId) =>
              buildSealGemOverlays(sealId as PortraitSealId, {
                fastTabletop: true,
              }),
            onProject: (rects) => listeners.onProject?.(rects),
            onPlaymatsReady: () => {
              playmatsReady = true;
              listeners.onPlaymatsReady?.();
            },
            onLoadProgress: (progress) => listeners.onLoadProgress?.(progress),
            onMetrics: (metrics) => listeners.onMetrics?.(metrics),
            onDiceRoll: (roll) => listeners.onDiceRoll?.(roll),
            onPetInteract: (pet) => listeners.onPetInteract?.(pet),
            signal: controller.signal,
          });
          const handle = scene;
          let room:
            | { url: string; loading: ReturnType<typeof handle.setRoom> }
            | undefined;
          setOwned({
            get playmatsReady() { return playmatsReady; },
            scene,
            canvas,
            events: listeners,
            // Admission can finish while the room is still linking shaders.
            // Both subscribers must observe the same load, never cancel it.
            load(request) {
              if (room?.url !== request.manifestUrl) {
                room = {
                  url: request.manifestUrl,
                  loading: handle.setRoom(request),
                };
              }
              return room.loading;
            },
          });
        } catch (error) {
          options.onFailure(error);
        }
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      controller.abort();
      scene?.dispose();
      setOwned(undefined);
    };
  }, [
    prepared,
    cardEffect.tier,
    cardEffect.seed,
    sleeveEffect.tier,
    sleeveEffect.seed,
  ]);

  useLayoutEffect(() => {
    if (!renderer || !host.current) return;
    host.current.appendChild(renderer.canvas);
    return () => renderer.canvas.remove();
  }, [renderer]);
  useLayoutEffect(() => {
    if (!renderer || !host.current) return;
    Object.assign(renderer.events, events);
    return () => {
      for (const key of Object.keys(events) as (keyof Events)[])
        delete renderer.events[key];
    };
  });
  return { renderer, host };
}
