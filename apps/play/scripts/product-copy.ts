/** Shared by the landing page, play app, install manifest, and social preview. */
export const TAGLINE = "An unofficial open-source digital tabletop for MTG.";
const OPEN_PLAY = "In Open Play, play with friends and bots using any cards and decks you’d like.";
const COLLECTION_PLAY =
  "In Collection Play, build your collection and make decks from a limited card pool. Open packs and trade for cards with coins.";
export const DESCRIPTION = `For everyone. Free forever. Open source. ${OPEN_PLAY} ${COLLECTION_PLAY}`;
export const WEBSITE = "https://spellwake.com/";
export const PLAY = "https://app.spellwake.com/";
export const TITLE = "Spellwake – An unofficial digital tabletop for MTG";

const GAME_ABOUT = {
  "@type": "Game",
  name: "Magic: The Gathering",
  alternateName: "MTG",
} as const;

const SEO_KEYWORDS =
  "Spellwake, Magic: The Gathering, MTG, digital tabletop, free MTG online, open-source MTG, Commander, Draft, Sealed, Cube, Crucible";

export interface PublicRouteMeta {
  readonly slug: string;
  readonly path: string;
  readonly title: string;
  readonly description: string;
}

export const PUBLIC_PLAY_ROUTES: readonly PublicRouteMeta[] = [
  {
    slug: "crucible",
    path: "/crucible",
    title: "Crucible – Where worlds collide",
    description:
      "Explore Crucible, Spellwake’s rotating Constructed format for Magic: The Gathering (MTG) with curated set blocks, ban lists, and live deckbuilding.",
  },
  {
    slug: "agreement",
    path: "/agreement",
    title: "Community Agreement – Spellwake",
    description:
      "Read Spellwake’s Community Agreement: free forever, no real-money card or coin sales, open-source rules engine, and player-first guidelines.",
  },
  {
    slug: "privacy",
    path: "/privacy",
    title: "Privacy Policy – Spellwake",
    description:
      "Read how Spellwake handles account data, session security, and privacy across the web app and desktop clients.",
  },
  {
    slug: "terms",
    path: "/terms",
    title: "Terms & Conditions – Spellwake",
    description:
      "Read Spellwake’s Terms & Conditions for the unofficial open-source MTG digital tabletop.",
  },
];

function escapeAttr(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll('"', "&quot;");
}

// Static HTML so crawlers and link previews never need to start the renderer.
export function metadata(url: typeof WEBSITE | typeof PLAY, install = false): string {
  const image = `${url}og-image.png`;
  const title = TITLE;
  const description = DESCRIPTION;
  const imageAlt = `Spellwake – ${TAGLINE}`;
  const schema =
    url === WEBSITE
      ? {
          "@context": "https://schema.org",
          "@graph": [
            {
              "@type": "WebSite",
              name: "Spellwake",
              url,
              description,
              inLanguage: "en",
              about: GAME_ABOUT,
              keywords: SEO_KEYWORDS,
            },
            {
              "@type": "SoftwareApplication",
              name: "Spellwake",
              alternateName: "Spellwake Magic: The Gathering Tabletop",
              url,
              description,
              image,
              inLanguage: "en",
              about: GAME_ABOUT,
              keywords: SEO_KEYWORDS,
              applicationCategory: "GameApplication",
              applicationSubCategory: "Trading Card Game",
              operatingSystem: "Windows, macOS, Linux, Web, iOS, Android",
              isAccessibleForFree: true,
              offers: {
                "@type": "Offer",
                price: "0",
                priceCurrency: "USD",
              },
              codeRepository: "https://github.com/Spellwake/spellwake",
              sameAs: [
                "https://github.com/Spellwake/spellwake",
                "https://discord.gg/KBquKDGFuA",
                "https://patreon.spellwake.com/join",
              ],
            },
          ],
        }
      : {
          "@context": "https://schema.org",
          "@type": "WebApplication",
          name: "Spellwake",
          alternateName: "Spellwake Magic: The Gathering Tabletop",
          url,
          description,
          image,
          inLanguage: "en",
          about: GAME_ABOUT,
          keywords: SEO_KEYWORDS,
          applicationCategory: "GameApplication",
          applicationSubCategory: "Trading Card Game",
          operatingSystem: "Any",
          browserRequirements: "Requires WebGL2 and a modern browser",
          isAccessibleForFree: true,
          offers: {
            "@type": "Offer",
            price: "0",
            priceCurrency: "USD",
          },
        };
  return `<title>${install ? "Install Spellwake" : title}</title>
    <meta name="description" content="${escapeAttr(description)}" />
    <meta name="keywords" content="${escapeAttr(SEO_KEYWORDS)}" />
    <meta name="application-name" content="Spellwake" />
    <meta name="robots" content="${install ? "noindex, follow" : "index, follow, max-image-preview:large"}" />
    <link rel="canonical" href="${install ? `${url}install/` : url}" />
    <meta property="og:type" content="website" />
    <meta property="og:site_name" content="Spellwake" />
    <meta property="og:locale" content="en_US" />
    <meta property="og:url" content="${install ? `${url}install/` : url}" />
    <meta property="og:title" content="${escapeAttr(install ? "Install Spellwake" : title)}" />
    <meta property="og:description" content="${escapeAttr(description)}" />
    <meta property="og:image" content="${image}" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta property="og:image:type" content="image/png" />
    <meta property="og:image:alt" content="${escapeAttr(imageAlt)}" />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="${escapeAttr(install ? "Install Spellwake" : title)}" />
    <meta name="twitter:description" content="${escapeAttr(description)}" />
    <meta name="twitter:image" content="${image}" />
    <meta name="twitter:image:alt" content="${escapeAttr(imageAlt)}" />
    <script type="application/ld+json">${JSON.stringify(schema)}</script>`;
}

/** Static per-route metadata for crawlable public subpages on `app.spellwake.com`. */
export function pageMetadata(origin: typeof PLAY, route: PublicRouteMeta): string {
  const canonical = `${origin.replace(/\/$/, "")}${route.path}`;
  const image = `${origin}og-image.png`;
  const imageAlt = `Spellwake – ${TAGLINE}`;
  const schema = {
    "@context": "https://schema.org",
    "@type": "WebPage",
    name: route.title,
    url: canonical,
    description: route.description,
    inLanguage: "en",
    about: GAME_ABOUT,
    isPartOf: {
      "@type": "WebApplication",
      name: "Spellwake",
      url: origin,
    },
  };
  return `<title>${escapeAttr(route.title)}</title>
    <meta name="description" content="${escapeAttr(route.description)}" />
    <meta name="keywords" content="${escapeAttr(SEO_KEYWORDS)}" />
    <meta name="application-name" content="Spellwake" />
    <meta name="robots" content="index, follow, max-image-preview:large" />
    <link rel="canonical" href="${canonical}" />
    <meta property="og:type" content="website" />
    <meta property="og:site_name" content="Spellwake" />
    <meta property="og:locale" content="en_US" />
    <meta property="og:url" content="${canonical}" />
    <meta property="og:title" content="${escapeAttr(route.title)}" />
    <meta property="og:description" content="${escapeAttr(route.description)}" />
    <meta property="og:image" content="${image}" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta property="og:image:type" content="image/png" />
    <meta property="og:image:alt" content="${escapeAttr(imageAlt)}" />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="${escapeAttr(route.title)}" />
    <meta name="twitter:description" content="${escapeAttr(route.description)}" />
    <meta name="twitter:image" content="${image}" />
    <meta name="twitter:image:alt" content="${escapeAttr(imageAlt)}" />
    <script type="application/ld+json">${JSON.stringify(schema)}</script>`;
}

export function crawlFiles(url: typeof WEBSITE | typeof PLAY) {
  if (url === PLAY) {
    const base = url.replace(/\/$/, "");
    const urls = [url, ...PUBLIC_PLAY_ROUTES.map((route) => `${base}${route.path}`)];
    const disallow = [
      "/sign-in",
      "/sign-up",
      "/onboarding",
      "/username",
      "/match/",
      "/spectate/",
      "/decks/",
      "/cubes/",
      "/events/",
      "/open-play/",
      "/collection/",
      "/market/",
      "/league/",
      "/moderation",
    ]
      .map((path) => `Disallow: ${path}`)
      .join("\n");
    return {
      "robots.txt": `User-agent: *\nAllow: /\n${disallow}\nSitemap: ${url}sitemap.xml\n`,
      "sitemap.xml": `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls.map((loc) => `  <url><loc>${loc}</loc></url>`).join("\n")}
</urlset>\n`,
    };
  }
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
