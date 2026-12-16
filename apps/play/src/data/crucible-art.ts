// Keep the browser's width descriptors and the release inventory in sync.
export const crucibleArtWidths = [1024, 1536, 2048, 3200, 4480] as const;

export function crucibleArtPath(width: (typeof crucibleArtWidths)[number]) {
  return `backgrounds/banishing-light-${width}.webp` as const;
}
