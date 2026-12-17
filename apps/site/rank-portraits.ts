// Display order is left, center, right. Keep the artist and portfolio with the exact printing.
export const rankPortraits = [
  {
    rank: "Bronze IV",
    seal: "ranked-bronze-4",
    card: "Grenzo, Dungeon Warden",
    printing: "48f98efa-be00-493b-94d0-b7d4968a6399",
    artist: "Lucas Graciano",
    artistUrl: "https://www.lucasgraciano.com/",
    crop: { x: 0.36, y: 0.415, scale: 1.38 },
  },
  {
    rank: "Diamond I",
    seal: "ranked-diamond-1",
    card: "Jace, the Mind Sculptor",
    printing: "0e606072-a3aa-4300-ba90-ec92a721fa76",
    artist: "Jason Chan",
    artistUrl: "https://www.jasonchanart.com/",
    crop: { x: 0.469, y: 0.244, scale: 2.05 },
  },
  {
    rank: "Gold II",
    seal: "ranked-gold-2",
    card: "Channel",
    printing: "ce54c7c1-3401-4414-8da0-5846cb0ae1b4",
    artist: "Rebecca Guay",
    artistUrl: "https://www.rebeccaguay.com/",
    crop: { x: 0.327, y: 0.24, scale: 2.1 },
  },
] as const;
