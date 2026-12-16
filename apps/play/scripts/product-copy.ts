/** Shared by the landing page, play app, install manifest, and social preview. */
export const TAGLINE = "An unofficial open-source digital tabletop for MTG.";
const OPEN_PLAY = "In Open Play, play with friends and bots using any cards and decks you’d like.";
const COLLECTION_PLAY =
  "In Collection Play, build your collection and make decks from a limited card pool. Open packs and trade for cards with coins.";
export const DESCRIPTION = `For everyone. Free forever. Open source. ${OPEN_PLAY} ${COLLECTION_PLAY}`;
export const WEBSITE = "https://spellwake.com/";
export const PLAY = "https://app.spellwake.com/";

// Static HTML so crawlers and link previews never need to start the renderer.
export function metadata(url: typeof WEBSITE | typeof PLAY, install = false): string {
  const image = `${url}og-image.png`;
  const title = "Spellwake – An unofficial digital tabletop for MTG";
  const imageAlt = `Spellwake – ${TAGLINE}`;
  const schema = {
    "@context": "https://schema.org",
    "@type": url === WEBSITE ? "WebSite" : "WebApplication",
    name: "Spellwake",
    url,
    description: DESCRIPTION,
    image,
    inLanguage: "en",
    ...(url === PLAY && { applicationCategory: "GameApplication" }),
  };
  return `<title>${install ? "Install Spellwake" : title}</title>
    <meta name="description" content="${DESCRIPTION}" />
    <meta name="application-name" content="Spellwake" />
    <meta name="robots" content="${install ? "noindex, follow" : "index, follow, max-image-preview:large"}" />
    <link rel="canonical" href="${url}" />
    <meta property="og:type" content="website" />
    <meta property="og:site_name" content="Spellwake" />
    <meta property="og:locale" content="en_US" />
    <meta property="og:url" content="${url}" />
    <meta property="og:title" content="${title}" />
    <meta property="og:description" content="${DESCRIPTION}" />
    <meta property="og:image" content="${image}" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta property="og:image:type" content="image/png" />
    <meta property="og:image:alt" content="${imageAlt}" />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="${title}" />
    <meta name="twitter:description" content="${DESCRIPTION}" />
    <meta name="twitter:image" content="${image}" />
    <meta name="twitter:image:alt" content="${imageAlt}" />
    <script type="application/ld+json">${JSON.stringify(schema)}</script>`;
}

export function crawlFiles(url: typeof WEBSITE | typeof PLAY) {
  return {
    "robots.txt": `User-agent: *\nAllow: /\nSitemap: ${url}sitemap.xml\n`,
    "sitemap.xml": `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>${url}</loc></url>
</urlset>\n`,
  };
}

export function renderProductCopy(html: string): string {
  return html
    .replaceAll("@spellwakeTagline", TAGLINE)
    .replaceAll("@spellwakeOpenPlay", OPEN_PLAY.replace("Open Play", "<strong>Open Play</strong>"))
    .replaceAll(
      "@spellwakeCollectionPlay",
      COLLECTION_PLAY.replace("Collection Play", "<strong>Collection Play</strong>"),
    );
}
