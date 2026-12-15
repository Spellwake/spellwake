const widths = [1024, 1536, 2048, 3200, 4096] as const;

// Match each layer's cover crop, including the extra height in portrait.
// Dense phone screens can sample the background at the long edge of the display.
function painting(slug: string, sizes: string) {
  return {
    original: `backgrounds/${slug}.jpg`,
    sources: widths.map((width) => ({ width, file: `backgrounds/${slug}-${width}.webp` })),
    sizes: `(max-width: 600px) and (orientation: portrait) and (min-resolution: 3dppx) 100vh, ${sizes}`,
  };
}

export const chapterArt = {
  everyone: {
    ...painting("the-prismatic-bridge", "(max-aspect-ratio: 1/1) 172vh, max(124vw, 134vh)"),
    artist: "Johannes Voss",
    artistUrl: "https://www.artstation.com/algenpfleger",
  },
  free: {
    ...painting("promise-of-tomorrow", "max(100vw, 137vh)"),
    artist: "Seb McKinnon",
    artistUrl: "https://www.sebmckinnon.com/illustration",
  },
  open: {
    ...painting("master-transmuter", "(max-aspect-ratio: 1/1) 143vh, max(108vw, 128vh)"),
    artist: "Chippy",
    artistUrl: "https://www.chippyworks.com/",
  },
} as const;

// Stage the illustrations with the release inputs, outside the playable client bundle.
export const siteBackgrounds = Object.values(chapterArt).flatMap(({ sources }) =>
  sources.map(({ file }) => file),
);
