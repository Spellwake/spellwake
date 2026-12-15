export const chapterArt = {
  everyone: {
    file: "backgrounds/the-prismatic-bridge.jpg",
    artist: "Johannes Voss",
    artistUrl: "https://www.artstation.com/algenpfleger",
  },
  free: {
    file: "backgrounds/promise-of-tomorrow.jpg",
    artist: "Seb McKinnon",
    artistUrl: "https://www.sebmckinnon.com/illustration",
  },
  open: {
    file: "backgrounds/master-transmuter.jpg",
    artist: "Chippy",
    artistUrl: "https://www.chippyworks.com/",
  },
} as const;

// Stage the illustrations with the release inputs, outside the playable client bundle.
export const siteBackgrounds = Object.values(chapterArt).map(({ file }) => file);
