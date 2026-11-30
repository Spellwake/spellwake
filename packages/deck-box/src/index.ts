export { DeckBox } from "./DeckBox";
export type { DeckBoxProps } from "./DeckBox";
export type { BoxAppearance, ManaColor } from "./box-appearance";
export { MANA_ORDER, DEFAULT_APPEARANCE } from "./box-appearance";
export type { BoxMotion } from "./box-motion";

/** Keep Three.js lazy for consumers that only render the collection trigger. */
export async function mountBoxMotion(
  ...parameters: Parameters<typeof import("./box-motion").mountBoxMotion>
): ReturnType<typeof import("./box-motion").mountBoxMotion> {
  const renderer = await import("./box-motion");
  return renderer.mountBoxMotion(...parameters);
}

/** Eagerly downloads and prepares the shared 3D deck box model and leather PBR inputs. */
export async function preloadDeckBoxAssets(
  modelUrl: string,
  artworkUrl: string,
): Promise<void> {
  const renderer = await import("./box-motion");
  await renderer.preloadDeckBoxAssets(modelUrl, artworkUrl);
}
export {
  readBoxView,
  DEFAULT_BOX_VIEW,
  collectionViewUrl,
  type BoxView,
} from "./box-view";
