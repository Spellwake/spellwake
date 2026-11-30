/** Artwork shown behind every screen. Any image works: nothing in the frame assumes its subject. */
export type BackdropArt = {
  url: string;
  /**
   * The part of the artwork that must stay in view on every screen shape,
   * as fractions from the top left. Wide windows and tall phones crop around it.
   */
  focus: { x: number; y: number };
};

/**
 * In local dev, serves the moonlit gothic hall backdrop from the dev-only
 * middleware so glassmorphism is verified directly on real screens without
 * bundling private artwork into production builds.
 */
export const backdropArt: BackdropArt | null = import.meta.env.DEV
  ? { url: "/__dev-refs/moonlit-hall-bg.jpg", focus: { x: 0.5, y: 0.5 } }
  : null;
