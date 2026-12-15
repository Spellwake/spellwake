export { DeckBox } from "./DeckBox";
export type { DeckBoxProps } from "./DeckBox";
export { DeckBoxStill } from "./DeckBoxStill";
export type { DeckBoxStillProps } from "./DeckBoxStill";
export { CubeBox } from "./CubeBox";
export type { CubeBoxProps } from "./CubeBox";
export { CubeBoxStill } from "./CubeBoxStill";
export type { CubeBoxStillProps } from "./CubeBoxStill";
export { renderDeckBoxStill, renderCubeBoxStill } from "./box-still";
export type { CubeTrimMode, CubeArtPalette } from "./cube-art-palette";
export type { BoxAppearance, ManaColor } from "./box-appearance";
export { MANA_ORDER, DEFAULT_APPEARANCE } from "./box-appearance";
export type { BoxMotion } from "./box-motion";
export type { CubeBoxMotion } from "./cube-box-motion";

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

/** Keep Three.js lazy for consumers that only render the cube shelf trigger. */
export async function mountCubeBoxMotion(
  ...parameters: Parameters<typeof import("./cube-box-motion").mountCubeBoxMotion>
): ReturnType<typeof import("./cube-box-motion").mountCubeBoxMotion> {
  const renderer = await import("./cube-box-motion");
  return renderer.mountCubeBoxMotion(...parameters);
}

/** Preload the leather maps and crest used by the procedural Cube case. */
export async function preloadCubeBoxAssets(assetBaseUrl: string): Promise<void> {
  const renderer = await import("./cube-box-motion");
  await renderer.preloadCubeBoxAssets(assetBaseUrl);
}
export {
  readBoxView,
  DEFAULT_BOX_VIEW,
  collectionViewUrl,
  type BoxView,
} from "./box-view";
