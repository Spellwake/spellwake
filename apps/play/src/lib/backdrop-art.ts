/** Artwork shown behind every screen. Any image works: nothing in the frame assumes its subject. */
export type BackdropArt = {
  url: string;
  /**
   * The part of the artwork that must stay in view on every screen shape,
   * as fractions from the top left. Wide windows and tall phones crop around it.
   */
  focus: { x: number; y: number };
  /** Illustrator credit shown quietly in the bottom-right corner when known. */
  artist?: string | null;
};

/**
 * Optional static backdrop override. When null, the shell picks a random
 * high-resolution nonbasic land from Scryfall on load.
 */
export const backdropArt: BackdropArt | null = null;
