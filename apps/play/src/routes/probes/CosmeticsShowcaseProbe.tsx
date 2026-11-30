import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import { DeckBox, type BoxAppearance, type ManaColor } from "@spellwake/deck-box";
import {
  SealedProduct3D,
  SEALED_MODEL_CATALOG,
  defaultFinishForProductLine,
  defaultPackThicknessForProductLine,
  type SealedCatalogIndexEntry,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "@spellwake/sealed-products";
import { inferPackTier } from "@spellwake/booster-pack";
import {
  ALL_PLAYMATS,
  paintPlaymatCanvas,
  type PlaymatGroup,
  type PlaymatSpec,
} from "spellwake-renderer-benchmark/playmats";
import {
  PLAYMAT_EFFECTS,
  type PlaymatEffectId,
} from "spellwake-renderer-benchmark/playmat-effects";
import {
  CARD_WEAR_TIERS,
  SLEEVE_WEAR_TIERS,
  paintCardWearPreview,
  paintSleeveWearPreview,
  type WearTierId,
} from "spellwake-renderer-benchmark/wear-effects";
import { APPROVED_COSMETIC_ITEMS } from "../../cosmetics/approved-catalog";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import {
  CLASSIC_SOLID_SLEEVE_COLORS,
  LOCKED_SLEEVE_AND_BACK_SPECS,
} from "../../cosmetics/sleeve-catalog";
import {
  FOIL_FINISH_SPECS,
  type CardBorderColor,
  type FoilFinishId,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import { paintCosmeticSleeve2D } from "@spellwake/game-scene";
import { useFullMtgSealedIndex } from "../../data/sealed-index";
import { FoilCardCanvas } from "../cards/FoilCardCanvas";
import {
  CosmeticSleeve3D,
  type CardBack3DStyle,
  type CosmeticSleeve3DSpec,
  type Sleeve3DCameraPreset,
} from "./CosmeticSleeve3D";

const BASE = import.meta.env.BASE_URL;

type SectionId = "v2-refresh" | "patreon" | "deck-box" | "foils" | "sealed" | "store";
type StoreTabId =
  | "free-defaults"
  | "store-sleeves"
  | "store-dice"
  | "store-playmats"
  | "store-wear"
  | "store-playmat-effects";

const LIVE_3D_COSMETIC_SPECS: readonly CosmeticSleeve3DSpec[] =
  LOCKED_SLEEVE_AND_BACK_SPECS;

const LIVE_3D_SPEC_BY_ID = new Map(LIVE_3D_COSMETIC_SPECS.map((s) => [s.id, s]));

function Sleeve2DThumb({
  spec,
  onClick,
}: {
  spec: CosmeticSleeve3DSpec;
  onClick: () => void;
}): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    return paintCosmeticSleeve2D(ctx, 160, 224, spec, {
      magicBackUrl: MAGIC_CARD_BACK_URL,
    });
  }, [spec]);
  return (
    <div
      onClick={onClick}
      style={{
        width: "100%",
        height: 170,
        borderRadius: 8,
        background: "radial-gradient(circle at 50% 42%, #181d2b, #0b0d14 85%)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        cursor: "pointer",
        padding: 8,
        boxSizing: "border-box",
      }}
    >
      <canvas
        ref={ref}
        width={160}
        height={224}
        style={{ height: "100%", width: "auto", display: "block" }}
      />
    </div>
  );
}

type PatreonTierSpec = {
  id: string;
  folder: string;
  tierRoman: string;
  name: string;
  tagline: string;
  badgeConcept: string;
  sleeveId: string;
  backId: string;
  diceId: string;
  playmatId: string;
};

const PATREON_TIERS: readonly PatreonTierSpec[] = [
  {
    id: "initiate",
    folder: "01-initiate",
    tierRoman: "Tier I",
    name: "Initiate",
    tagline: "Obsidian matte, warm amber-spark compass trim, grimoire seal & cartography mat",
    badgeConcept: "Amber-spark compass avatar ring",
    sleeveId: "patreon-01-initiate-sleeve",
    backId: "patreon-01-initiate-back",
    diceId: "patreon-01-initiate-dice",
    playmatId: "patreon-01-initiate-playmat",
  },
  {
    id: "adept",
    folder: "02-adept",
    tierRoman: "Tier II",
    name: "Adept",
    tagline: "Deep sapphire moonstone, embossed silver lunar runes & lunar astrolabe mat",
    badgeConcept: "Silver lunar-phase avatar frame",
    sleeveId: "patreon-02-adept-sleeve",
    backId: "patreon-02-adept-back",
    diceId: "patreon-02-adept-dice",
    playmatId: "patreon-02-adept-playmat",
  },
  {
    id: "mage",
    folder: "03-mage",
    tierRoman: "Tier III",
    name: "Mage",
    tagline: "Iridescent stormglass foil, arcane lightning filigree & suspended living-core dice",
    badgeConcept: "Stormglass arcane crest frame",
    sleeveId: "patreon-03-mage-sleeve",
    backId: "patreon-03-mage-back",
    diceId: "patreon-03-mage-dice",
    playmatId: "patreon-03-mage-playmat",
  },
  {
    id: "archmage",
    folder: "04-archmage",
    tierRoman: "Tier IV",
    name: "Archmage",
    tagline: "Platinum-amethyst celestial vault, hollow mechanical astrolabe cage dice & star-chart mat",
    badgeConcept: "Platinum astrolabe halo frame",
    sleeveId: "patreon-04-archmage-sleeve",
    backId: "patreon-04-archmage-back",
    diceId: "patreon-04-archmage-dice",
    playmatId: "patreon-04-archmage-playmat",
  },
  {
    id: "benefactor",
    folder: "05-benefactor",
    tierRoman: "Tier V",
    name: "Benefactor",
    tagline: "24k gold filigree & pigeon-blood ruby heirloom suite on crushed crimson velvet",
    badgeConcept: "24k gold & ruby heirloom crown frame",
    sleeveId: "patreon-05-benefactor-sleeve",
    backId: "patreon-05-benefactor-back",
    diceId: "patreon-05-benefactor-dice",
    playmatId: "patreon-05-benefactor-playmat",
  },
];

const FOIL_CARDS: readonly { label: string; set: string; url: string; artCrop: string }[] = [
  {
    label: "Lightning Bolt (2X2)",
    set: "2X2",
    url: "https://cards.scryfall.io/normal/front/f/2/f29ba16f-c8fb-42fe-aabf-87089cb214a7.jpg",
    artCrop: "https://cards.scryfall.io/art_crop/front/f/2/f29ba16f-c8fb-42fe-aabf-87089cb214a7.jpg",
  },
  {
    label: "Black Lotus (VMA)",
    set: "VMA",
    url: "https://cards.scryfall.io/normal/front/b/d/bd8fa327-dd41-4737-8f19-2cf5eb1f7cdd.jpg",
    artCrop: "https://cards.scryfall.io/art_crop/front/b/d/bd8fa327-dd41-4737-8f19-2cf5eb1f7cdd.jpg",
  },
  {
    label: "Serra Angel (DMR)",
    set: "DMR",
    url: "https://cards.scryfall.io/normal/front/9/0/9067f035-3437-4c5c-bae9-d3c9001a3411.jpg",
    artCrop: "https://cards.scryfall.io/art_crop/front/9/0/9067f035-3437-4c5c-bae9-d3c9001a3411.jpg",
  },
  {
    label: "Atraxa, Praetors' Voice (2XM)",
    set: "2XM",
    url: "https://cards.scryfall.io/normal/front/d/0/d0d33d52-3d28-4635-b985-51e126289259.jpg",
    artCrop: "https://cards.scryfall.io/art_crop/front/d/0/d0d33d52-3d28-4635-b985-51e126289259.jpg",
  },
];

const DECK_BOX_PRESETS: readonly { label: string; colors: readonly ManaColor[]; withArt: boolean }[] = [
  { label: "Mono White", colors: ["W"], withArt: true },
  { label: "Mono Blue", colors: ["U"], withArt: true },
  { label: "Mono Black", colors: ["B"], withArt: true },
  { label: "Mono Red", colors: ["R"], withArt: true },
  { label: "Mono Green", colors: ["G"], withArt: true },
  { label: "Izzet Split (U/R)", colors: ["U", "R"], withArt: true },
  { label: "Golgari Split (B/G)", colors: ["B", "G"], withArt: true },
  { label: "5-Color Gold", colors: ["W", "U", "B", "R", "G"], withArt: true },
  { label: "Colorless", colors: [], withArt: false },
];

const NEON_COLORS: readonly NeonInkColor[] = [
  "pink",
  "blue",
  "green",
  "yellow",
  "red",
  "purple",
  "multicolor",
  "rainbow",
];

const PATTERN_KINDS: readonly { id: PatternFoilKind; label: string }[] = [
  { id: "step_and_compleat", label: "Step-and-Compleat" },
  { id: "mana_foil", label: "Mana Foil" },
  { id: "dragonscale", label: "Dragonscale" },
  { id: "chocobo_track", label: "Chocobo Track" },
  { id: "singularity", label: "Singularity" },
  { id: "vault", label: "Vault Lattice" },
];

function WearCanvasCard({
  target,
  tier,
  label,
  seed,
  price,
  badgeText,
}: {
  target: "card" | "sleeve";
  tier: WearTierId;
  label: string;
  seed: number;
  price: string;
  badgeText?: string;
}): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    if (target === "card") {
      paintCardWearPreview(ctx, 180, 252, tier, seed);
    } else {
      paintSleeveWearPreview(ctx, 180, 252, tier, seed);
    }
  }, [target, tier, seed]);

  return (
    <div style={styles.cardBox}>
      <canvas
        ref={ref}
        width={180}
        height={252}
        style={{ width: "100%", height: "auto", borderRadius: 8, display: "block" }}
      />
      <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
        <strong style={{ fontSize: 13, color: "#f3ead9" }}>{label}</strong>
        <span style={{ fontSize: 12, color: price === "Free" ? "#7aeac6" : "#e2bc6b", fontWeight: 700 }}>
          {price}
        </span>
      </div>
      <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 3 }}>
        {badgeText ? `${badgeText} · ` : ""}
        {tier === "nm" ? "Zero overhead bypass" : `Live shader · Seed #${seed}`}
      </div>
    </div>
  );
}

function PlaymatCanvasView({
  spec,
  width,
  height,
  effectId,
  effectSeed,
}: {
  spec: PlaymatSpec;
  width: number;
  height: number;
  effectId?: PlaymatEffectId;
  effectSeed?: number;
}): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    return paintPlaymatCanvas(ctx, width, height, spec, {
      assetBaseUrl: BASE,
      ...(effectId ? { effect: { id: effectId, seed: effectSeed ?? 0 } } : {}),
    });
  }, [spec, width, height, effectId, effectSeed]);

  return (
    <canvas
      ref={ref}
      width={width}
      height={height}
      style={{ width: "100%", height: "auto", borderRadius: 8, display: "block" }}
    />
  );
}

const styles: Record<string, CSSProperties> = {
  page: {
    minHeight: "100vh",
    background: "radial-gradient(circle at top, #181a24 0%, #0d0f15 62%, #090a0e 100%)",
    color: "#ece4d6",
    fontFamily: "'Albert Sans', system-ui, sans-serif",
    padding: "24px 28px 80px",
    boxSizing: "border-box",
  },
  header: {
    maxWidth: 1440,
    margin: "0 auto 24px",
    borderBottom: "1px solid rgba(212, 179, 106, 0.22)",
    paddingBottom: 18,
  },
  h1: {
    fontFamily: "'Lora', Georgia, serif",
    fontSize: 30,
    fontWeight: 600,
    margin: "0 0 6px",
    color: "#f7eedb",
    letterSpacing: "0.01em",
  },
  lead: {
    margin: 0,
    fontSize: 14,
    color: "#b7afa1",
    maxWidth: 1020,
    lineHeight: 1.55,
  },
  nav: {
    display: "flex",
    flexWrap: "wrap",
    gap: 8,
    marginTop: 16,
  },
  tab: {
    padding: "8px 14px",
    borderRadius: 999,
    border: "1px solid rgba(212, 179, 106, 0.26)",
    background: "rgba(255, 255, 255, 0.03)",
    color: "#d4cbbd",
    fontSize: 13,
    fontWeight: 600,
    cursor: "pointer",
  },
  tabActive: {
    padding: "8px 14px",
    borderRadius: 999,
    border: "1px solid #d4b36a",
    background: "rgba(212, 179, 106, 0.18)",
    color: "#fff5df",
    fontSize: 13,
    fontWeight: 600,
    cursor: "pointer",
  },
  main: {
    maxWidth: 1440,
    margin: "0 auto",
    display: "flex",
    flexDirection: "column",
    gap: 32,
  },
  section: {
    background: "rgba(18, 20, 29, 0.86)",
    border: "1px solid rgba(212, 179, 106, 0.18)",
    borderRadius: 16,
    padding: 22,
  },
  sectionTitle: {
    fontFamily: "'Lora', Georgia, serif",
    fontSize: 22,
    margin: "0 0 6px",
    color: "#f5ebd6",
  },
  sectionSub: {
    fontSize: 13,
    color: "#a79f90",
    margin: "0 0 18px",
    lineHeight: 1.5,
  },
  cardBox: {
    background: "rgba(11, 13, 20, 0.9)",
    border: "1px solid rgba(255, 255, 255, 0.08)",
    borderRadius: 12,
    padding: 12,
  },
  chip: {
    padding: "6px 11px",
    borderRadius: 8,
    border: "1px solid rgba(255, 255, 255, 0.14)",
    background: "rgba(255, 255, 255, 0.04)",
    color: "#ddd4c4",
    fontSize: 12,
    fontWeight: 600,
    cursor: "pointer",
  },
  chipActive: {
    padding: "6px 11px",
    borderRadius: 8,
    border: "1px solid #e2bc6b",
    background: "rgba(226, 188, 107, 0.22)",
    color: "#fff6e1",
    fontSize: 12,
    fontWeight: 600,
    cursor: "pointer",
  },
  pill: {
    display: "inline-block",
    padding: "2px 8px",
    borderRadius: 999,
    fontSize: 11,
    fontWeight: 600,
    background: "rgba(92, 224, 184, 0.14)",
    color: "#7aeac6",
    border: "1px solid rgba(92, 224, 184, 0.3)",
  },
  pillWarn: {
    display: "inline-block",
    padding: "2px 8px",
    borderRadius: 999,
    fontSize: 11,
    fontWeight: 600,
    background: "rgba(242, 198, 90, 0.14)",
    color: "#f4cd74",
    border: "1px solid rgba(242, 198, 90, 0.3)",
  },
  searchInput: {
    width: "100%",
    padding: "9px 12px",
    borderRadius: 8,
    border: "1px solid rgba(212, 179, 106, 0.3)",
    background: "rgba(9, 11, 17, 0.9)",
    color: "#f5ebd6",
    fontSize: 13,
    boxSizing: "border-box",
  },
};

export function CosmeticsShowcaseProbe(): ReactElement {
  const [activeTab, setActiveTab] = useState<SectionId | "all">("all");
  const [selected3DSpecId, setSelected3DSpecId] = useState<string>("preview-sleeve-classic");
  const [sleeve3DCamera, setSleeve3DCamera] = useState<Sleeve3DCameraPreset>("back");
  const [sleeve3DAutoRotate, setSleeve3DAutoRotate] = useState<boolean>(false);
  const [sleeve3DCardIdx, setSleeve3DCardIdx] = useState<number>(0);
  const [sleeve3DBackStyle, setSleeve3DBackStyle] = useState<CardBack3DStyle>("spellwake-gilded-store");
  const [solidFinishMode, setSolidFinishMode] = useState<"matte" | "gloss">("matte");
  const [lightboxImage, setLightboxImage] = useState<{ src: string; title: string; subtitle: string } | null>(null);

  const active3DSpec: CosmeticSleeve3DSpec = useMemo(
    () => LIVE_3D_SPEC_BY_ID.get(selected3DSpecId) ?? LIVE_3D_COSMETIC_SPECS[0]!,
    [selected3DSpecId],
  );

  const inspectIn3D = (specId: string): void => {
    setSelected3DSpecId(specId);
    setSleeve3DCamera("back");
    window.scrollTo({ top: 0, behavior: "smooth" });
  };

  // Deck Box interactive state
  const [deckPresetIdx, setDeckPresetIdx] = useState(1);
  const [deckArtIdx, setDeckArtIdx] = useState(0);
  const deckPreset = DECK_BOX_PRESETS[deckPresetIdx] ?? DECK_BOX_PRESETS[0]!;
  const deckAppearance: BoxAppearance = useMemo(
    () => ({
      colors: deckPreset.colors,
      faceArt: deckPreset.withArt ? (FOIL_CARDS[deckArtIdx]?.artCrop ?? null) : null,
    }),
    [deckPreset, deckArtIdx],
  );

  // Foil interactive state
  const [foilId, setFoilId] = useState<FoilFinishId>("traditional");
  const [foilCardIdx, setFoilCardIdx] = useState(0);
  const [neonColor, setNeonColor] = useState<NeonInkColor>("pink");
  const [patternKind, setPatternKind] = useState<PatternFoilKind>("mana_foil");
  const [borderColor, setBorderColor] = useState<CardBorderColor>("black");
  const [squareCorners, setSquareCorners] = useState(false);

  // Sealed 3D interactive state (full 4,367-SKU index + 11 physical forms)
  const fullSealedQuery = useFullMtgSealedIndex(true);
  const fullProducts = fullSealedQuery.data?.products ?? [];
  const [sealedMode, setSealedMode] = useState<"full-index" | "forms">("full-index");
  const [sealedSearch, setSealedSearch] = useState("");
  const [sealedFormFilter, setSealedFormFilter] = useState<SealedProductModelKind | "all">("all");
  const [selectedSkuKey, setSelectedSkuKey] = useState<string | null>(null);
  const [selectedForm, setSelectedForm] = useState<SealedProductModelKind>("booster_pack");
  const [openProgress, setOpenProgress] = useState(0);

  // Unified Store & Defaults state
  const [storeTab, setStoreTab] = useState<StoreTabId>("free-defaults");
  const [wearSeedOffset, setWearSeedOffset] = useState(0);
  const [selectedPlaymatSlug, setSelectedPlaymatSlug] = useState(ALL_PLAYMATS[0]!.slug);
  const [playmatGroupFilter, setPlaymatGroupFilter] = useState<PlaymatGroup | "all">("all");
  const [selectedPlaymatEffect, setSelectedPlaymatEffect] = useState<PlaymatEffectId>("drink_spill");
  const [playmatEffectSeed, setPlaymatEffectSeed] = useState(418);

  const activePlaymat = useMemo(
    () => ALL_PLAYMATS.find((m) => m.slug === selectedPlaymatSlug) ?? ALL_PLAYMATS[0]!,
    [selectedPlaymatSlug],
  );

  const filteredPlaymats = useMemo(
    () =>
      playmatGroupFilter === "all"
        ? ALL_PLAYMATS
        : ALL_PLAYMATS.filter((m) => m.group === playmatGroupFilter),
    [playmatGroupFilter],
  );

  const filteredSealedProducts = useMemo(() => {
    const q = sealedSearch.trim().toLowerCase();
    return fullProducts.filter((entry) => {
      if (sealedFormFilter !== "all" && entry.physicalModelKind !== sealedFormFilter) {
        return false;
      }
      if (!q) return true;
      return (
        entry.title.toLowerCase().includes(q) ||
        entry.setName.toLowerCase().includes(q) ||
        entry.setCode.toLowerCase().includes(q) ||
        String(entry.releaseYear).includes(q) ||
        entry.productLine.toLowerCase().includes(q)
      );
    });
  }, [fullProducts, sealedSearch, sealedFormFilter]);

  const selectedIndexEntry: SealedCatalogIndexEntry | null = useMemo(() => {
    if (selectedSkuKey) {
      const found = filteredSealedProducts.find((p) => p.skuKey === selectedSkuKey);
      if (found) return found;
    }
    return filteredSealedProducts[0] ?? null;
  }, [filteredSealedProducts, selectedSkuKey]);

  const activeSealed = useMemo((): {
    kind: SealedProductModelKind;
    skin: SealedProductSkin;
    title: string;
    subtitle: string;
  } => {
    if (sealedMode === "full-index" && selectedIndexEntry) {
      const entry = selectedIndexEntry;
      const packTier = entry.releaseYear <= 1998 ? "vintage" : inferPackTier(entry.title);
      const thickness =
        entry.physicalModelKind === "booster_pack"
          ? defaultPackThicknessForProductLine(entry.productLine)
          : undefined;
      return {
        kind: entry.physicalModelKind,
        title: entry.title,
        subtitle: `${entry.setName} (${entry.setCode}, ${entry.releaseYear}) · Form: ${entry.physicalModelKind.replaceAll("_", " ")} · Line: ${entry.productLine.replaceAll("_", " ")} · MSRP $${(entry.msrpUsdCents / 100).toFixed(2)}`,
        skin: {
          setCode: entry.setCode,
          title: entry.setName,
          primaryColor: 0x162442,
          accentColor: 0xe3b14d,
          trimColor: 0x0b101d,
          finish: defaultFinishForProductLine(entry.productLine),
          artUrl: FOIL_CARDS[0]!.artCrop,
          symbolUrl: `https://svgs.scryfall.io/sets/${entry.setCode.toLowerCase()}.svg`,
          packTier,
          ...(thickness ? { packThickness: thickness } : {}),
          ...(entry.packCount ? { packCount: entry.packCount } : {}),
          retailBadgeOverride: entry.productLine.replaceAll("_", " ").toUpperCase(),
          contentsLineOverride: entry.packCount
            ? `${entry.packCount} PACKS · ${entry.releaseYear}`
            : `${entry.cardCount ?? 15} CARDS · ${entry.releaseYear}`,
          legalityScope: entry.legalityScope,
        },
      };
    }
    const meta =
      SEALED_MODEL_CATALOG.find((m) => m.kind === selectedForm) ??
      SEALED_MODEL_CATALOG[0]!;
    const isVintage = selectedForm === "vintage_deck_box";
    const isCollector = selectedForm === "collector_vault_box" || selectedForm === "secret_lair_sleeve";
    return {
      kind: selectedForm,
      title: meta.label,
      subtitle: `${meta.contentsLine} · Covers product lines: ${meta.coversLines.join(", ")}`,
      skin: {
        setCode: isVintage ? "LEA" : isCollector ? "2X2" : "FDN",
        title: isVintage ? "Alpha Edition" : isCollector ? "Double Masters" : "Foundations",
        primaryColor: isVintage ? 0x1e202c : isCollector ? 0x261838 : 0x142646,
        accentColor: isCollector ? 0xe3b14d : 0x7cb6f5,
        trimColor: 0x0b0f18,
        finish: isCollector ? "collector_foil" : isVintage ? "matte" : "satin",
        artUrl: FOIL_CARDS[isVintage ? 1 : isCollector ? 3 : 0]!.artCrop,
        symbolUrl: `https://svgs.scryfall.io/sets/${isVintage ? "lea" : isCollector ? "2x2" : "fdn"}.svg`,
        packTier: isVintage ? "vintage" : isCollector ? "collector" : "play",
        packThickness: "standard",
        packCount: selectedForm === "booster_box" ? 36 : selectedForm === "bundle_box" ? 9 : 1,
        retailBadgeOverride: meta.retailBadge,
        contentsLineOverride: meta.contentsLine,
      },
    };
  }, [sealedMode, selectedIndexEntry, selectedForm]);

  const show = (id: SectionId): boolean => activeTab === "all" || activeTab === id;

  const patreonById = useMemo(
    () => new Map(APPROVED_COSMETIC_ITEMS.map((item) => [item.id, item])),
    [],
  );

  const freeDefaultCatalogItems = useMemo(
    () => APPROVED_COSMETIC_ITEMS.filter((i) => i.badge === "Free Default"),
    [],
  );
  const storeSleeveItems = useMemo(
    () =>
      APPROVED_COSMETIC_ITEMS.filter(
        (i) => i.isSold && (i.kind === "sleeve" || i.kind === "back"),
      ),
    [],
  );
  const storeDiceItems = useMemo(
    () => APPROVED_COSMETIC_ITEMS.filter((i) => i.badge === "Store" && i.kind === "dice"),
    [],
  );
  const storeFeaturedPlaymats = useMemo(
    () => APPROVED_COSMETIC_ITEMS.filter((i) => i.badge === "Store" && i.kind === "playmat"),
    [],
  );

  return (
    <div style={styles.page}>
      <header style={styles.header}>
        <h1 style={styles.h1}>Spellwake Live Cosmetics, Patreon, Foils, Sealed &amp; Store Showcase</h1>
        <p style={styles.lead}>
          Locked production visual systems in one place: all 5 Patreon Collector Suites (with profile badge/frame slot; old supporter SVGs retired),
          the single unified 3D Leather Deck Box, all 11 live WebGL2 Card Foil shaders, all {fullSealedQuery.data?.totalProducts ?? 4367} real Magic
          sealed products (1993 Alpha to 2027) across 11 3D forms, and the consolidated Free Defaults &amp; Paid Store Catalog (sleeves, dice, 55 playmats,
          card/sleeve wear effects, and playmat surface effects).
        </p>
        <div style={styles.nav}>
          {(
            [
              ["all", "Show Everything"],
              ["v2-refresh", "Live 3D Sleeves & Card Backs (37 Models)"],
              ["patreon", "Patreon 5-Tier Suites"],
              ["deck-box", "Unified 3D Deck Box"],
              ["foils", "11 Live Foil Shaders"],
              ["sealed", `All ${fullSealedQuery.data?.totalProducts ?? 4367} Sealed Products`],
              ["store", "Consolidated Free Defaults & Store Catalog"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              style={activeTab === id ? styles.tabActive : styles.tab}
              onClick={() => setActiveTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
      </header>

      <main style={styles.main}>
        {/* 0. LIVE INTERACTIVE 3D SLEEVES & CARD BACKS (REAL PRODUCTION 3D GEOMETRY, ZERO DIVOT) */}
        {show("v2-refresh") && (
          <section
            style={{
              ...styles.section,
              border: "1px solid rgba(226, 188, 107, 0.52)",
              boxShadow: "0 0 40px rgba(212, 179, 106, 0.1)",
            }}
          >
            <h2 style={styles.sectionTitle}>
              Live Interactive 3D Sleeves &amp; Card Backs (Real 3D Models · Straight Top Edge · Zero Divot)
            </h2>
            <p style={styles.sectionSub}>
              Drag freely to spin 360° or scroll to zoom on the exact Three.js 3D pressed-seam sleeve and rigid toploader geometry used in Spellwake.
              The clean gilded Spellwake v2 back is now promoted to the Store (<strong>Spellwake Gilded Obsidian Back</strong>), while the Free Default
              Spellwake Card Back shares the exact same understated look as the Free Default <strong>Spellwake Midnight Matte</strong> sleeve.
            </p>

            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(320px, 1fr))",
                gap: 24,
                alignItems: "start",
              }}
            >
              {/* LEFT: LIVE 3D MODEL STAGE */}
              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                <div
                  style={{
                    ...styles.cardBox,
                    padding: 10,
                    border: "1px solid rgba(226, 188, 107, 0.3)",
                  }}
                >
                  <CosmeticSleeve3D
                    spec={active3DSpec}
                    cardFaceUrl={FOIL_CARDS[sleeve3DCardIdx]!.url}
                    cardBackStyle={sleeve3DBackStyle}
                    magicBackUrl={MAGIC_CARD_BACK_URL}
                    cameraPreset={sleeve3DCamera}
                    autoRotate={sleeve3DAutoRotate}
                    height={480}
                  />
                  <div
                    style={{
                      marginTop: 10,
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      gap: 10,
                      flexWrap: "wrap",
                    }}
                  >
                    <div>
                      <span
                        style={
                          active3DSpec.price === "Free" ? styles.pill : styles.pillWarn
                        }
                      >
                        {active3DSpec.category} · {active3DSpec.price}
                      </span>
                      <div style={{ fontSize: 17, fontWeight: 700, color: "#fbf2df", marginTop: 4 }}>
                        {active3DSpec.name}
                      </div>
                    </div>
                  </div>
                  <div style={{ fontSize: 12, color: "#b7afa1", marginTop: 6, lineHeight: 1.45 }}>
                    {active3DSpec.notes}
                  </div>
                </div>

                {/* CAMERA ANGLE CONTROLS */}
                <div style={styles.cardBox}>
                  <div style={{ fontSize: 11, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    3D Camera Angle (or drag canvas freely)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 7 }}>
                    {(
                      [
                        ["back", "Back (3/4 Hero)"],
                        ["front", "Front (Card Inside)"],
                        ["top-edge", "Straight Top Opening (Zero Divot)"],
                        ["side", "Side Welded Seam"],
                      ] as const
                    ).map(([preset, label]) => (
                      <button
                        key={preset}
                        type="button"
                        style={sleeve3DCamera === preset ? styles.chipActive : styles.chip}
                        onClick={() => setSleeve3DCamera(preset)}
                      >
                        {label}
                      </button>
                    ))}
                    <button
                      type="button"
                      style={sleeve3DAutoRotate ? styles.chipActive : styles.chip}
                      onClick={() => setSleeve3DAutoRotate((v) => !v)}
                    >
                      {sleeve3DAutoRotate ? "Auto-Spin: ON" : "Auto-Spin: OFF"}
                    </button>
                  </div>
                </div>
              </div>

              {/* RIGHT: INTERACTIVE 3D MODEL SELECTOR */}
              <div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#7aeac6", marginBottom: 8 }}>
                    1. Free Defaults (4 Sleeves: Midnight Matte/Gloss &amp; Charcoal Matte/Gloss · 2 Flat Card Backs)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(210px, 1fr))", gap: 8 }}>
                    {LIVE_3D_COSMETIC_SPECS.filter(
                      (s) => s.category === "Free Default" || s.category === "Free Default Back",
                    ).map((spec) => (
                      <button
                        key={spec.id}
                        type="button"
                        onClick={() => {
                          setSelected3DSpecId(spec.id);
                          setSleeve3DCamera("back");
                        }}
                        style={{
                          ...(selected3DSpecId === spec.id ? styles.chipActive : styles.chip),
                          textAlign: "left",
                          padding: "10px 12px",
                          display: "flex",
                          flexDirection: "column",
                          gap: 3,
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", gap: 6 }}>
                          <strong>{spec.name}</strong>
                          <span style={{ color: "#7aeac6" }}>Free</span>
                        </div>
                        <span style={{ fontSize: 11, opacity: 0.78 }}>{spec.category}</span>
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#e2bc6b", marginBottom: 8 }}>
                    2. NEW Store Card Back (Promoted from v2 Spellwake Gilded Obsidian)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))", gap: 8 }}>
                    {LIVE_3D_COSMETIC_SPECS.filter((s) => s.category === "Store Card Back").map(
                      (spec) => (
                        <button
                          key={spec.id}
                          type="button"
                          onClick={() => {
                            setSelected3DSpecId(spec.id);
                            setSleeve3DBackStyle("spellwake-gilded-store");
                            setSleeve3DCamera("back");
                          }}
                          style={{
                            ...(selected3DSpecId === spec.id ? styles.chipActive : styles.chip),
                            textAlign: "left",
                            padding: "10px 12px",
                            display: "flex",
                            flexDirection: "column",
                            gap: 3,
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", gap: 6 }}>
                            <strong>{spec.name}</strong>
                            <span style={{ color: "#e2bc6b" }}>{spec.price}</span>
                          </div>
                          <span style={{ fontSize: 11, opacity: 0.8 }}>
                            24k gold chamfered frame + twin-flame (metallic 3D foil mask)
                          </span>
                        </button>
                      ),
                    )}
                  </div>
                </div>

                <div>
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      flexWrap: "wrap",
                      gap: 8,
                      marginBottom: 8,
                    }}
                  >
                    <div style={{ fontSize: 12, fontWeight: 700, color: "#e2bc6b" }}>
                      3. Classic Color Collection ($0.49 each · 12 Colors × Matte &amp; Gloss = 24 Sleeves)
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
                      {(["matte", "gloss"] as const).map((finish) => (
                        <button
                          key={finish}
                          type="button"
                          style={solidFinishMode === finish ? styles.chipActive : styles.chip}
                          onClick={() => {
                            setSolidFinishMode(finish);
                            const currentSolid = CLASSIC_SOLID_SLEEVE_COLORS.find((c) =>
                              selected3DSpecId.startsWith(`store-solid-${c.slug}-`),
                            );
                            if (currentSolid) {
                              setSelected3DSpecId(`store-solid-${currentSolid.slug}-${finish}`);
                            }
                          }}
                        >
                          {finish === "matte" ? "Matte ($0.49)" : "Gloss ($0.49)"}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(145px, 1fr))", gap: 7 }}>
                    {CLASSIC_SOLID_SLEEVE_COLORS.map((color) => {
                      const targetId = `store-solid-${color.slug}-${solidFinishMode}`;
                      const isSelected = selected3DSpecId === targetId;
                      return (
                        <button
                          key={color.slug}
                          type="button"
                          onClick={() => {
                            setSelected3DSpecId(targetId);
                            setSleeve3DCamera("back");
                          }}
                          style={{
                            ...(isSelected ? styles.chipActive : styles.chip),
                            display: "flex",
                            alignItems: "center",
                            gap: 8,
                            padding: "8px 10px",
                            textAlign: "left",
                          }}
                        >
                          <span
                            style={{
                              width: 16,
                              height: 16,
                              borderRadius: 4,
                              background: color.css,
                              border: "1px solid rgba(255,255,255,0.32)",
                              flexShrink: 0,
                            }}
                          />
                          <span style={{ fontSize: 12, fontWeight: 600, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                            {color.name}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#e2bc6b", marginBottom: 8 }}>
                    4. Specialty Store Sleeves ($1.49 to $3.49 · Real 3D Pinched Sleeve &amp; Radiused Toploader Models)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(210px, 1fr))", gap: 8 }}>
                    {LIVE_3D_COSMETIC_SPECS.filter((s) => s.category === "Store Sleeve").map(
                      (spec) => (
                        <button
                          key={spec.id}
                          type="button"
                          onClick={() => {
                            setSelected3DSpecId(spec.id);
                            setSleeve3DCamera("back");
                          }}
                          style={{
                            ...(selected3DSpecId === spec.id ? styles.chipActive : styles.chip),
                            textAlign: "left",
                            padding: "10px 12px",
                            display: "flex",
                            flexDirection: "column",
                            gap: 3,
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", gap: 6 }}>
                            <strong>{spec.name}</strong>
                            <span style={{ color: "#e2bc6b" }}>{spec.price}</span>
                          </div>
                          <span style={{ fontSize: 11, opacity: 0.78 }}>
                            {spec.finishKind === "clear-rigid-toploader"
                              ? "Radiused 4-corner polycarbonate case"
                              : spec.finishKind === "emerald-dual-matte"
                                ? "Dual Matte (flip Front for pitch-black inner face)"
                                : spec.finishKind === "prismatic-holo"
                                  ? "World-light dynamic rainbow diffraction"
                                  : spec.finishKind === "gilded-foil-obsidian"
                                    ? "Pebbled obsidian + sparkling 24k gold"
                                    : spec.finishKind === "gunmetal-brass"
                                      ? "Brushed gunmetal + sparkling brass"
                                      : "Mirror-lacquer faceted ruby clearcoat"}
                          </span>
                        </button>
                      ),
                    )}
                  </div>
                </div>

                <div style={styles.cardBox}>
                  <div style={{ fontSize: 11, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    Card Inside Sleeve (Live Scryfall Card) &amp; Equipped Card Back (Visible Bare or Inside Clear Toploader)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginBottom: 10 }}>
                    {FOIL_CARDS.map((card, idx) => (
                      <button
                        key={card.label}
                        type="button"
                        style={sleeve3DCardIdx === idx ? styles.chipActive : styles.chip}
                        onClick={() => setSleeve3DCardIdx(idx)}
                      >
                        {card.label}
                      </button>
                    ))}
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                    {(
                      [
                        ["spellwake-midnight-default", "Back: Free Spellwake Midnight Matte"],
                        ["spellwake-gilded-store", "Back: Store Spellwake Gilded Obsidian ($1.99)"],
                        ["classic-magic", "Back: Free Classic Magic"],
                      ] as const
                    ).map(([backId, label]) => (
                      <button
                        key={backId}
                        type="button"
                        style={sleeve3DBackStyle === backId ? styles.chipActive : styles.chip}
                        onClick={() => setSleeve3DBackStyle(backId)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </div>
          </section>
        )}

        {/* 1. PATREON 5-TIER FULL COLLECTOR SUITES */}
        {show("patreon") && (
          <section style={styles.section}>
            <h2 style={styles.sectionTitle}>1. Patreon 5-Tier Collector Suites (Exclusive to Patreon)</h2>
            <p style={styles.sectionSub}>
              Each tier unlocks a complete collector suite: Sleeve, Card Back, Full Polyhedral Dice Set (d4-d20 + d2 Coin), Playmat,
              plus the Profile Picture Badge/Frame currently in design (showcase your Patreon badge or rank in Open/Casual; Competitive lobbies and loading screens always display your current competitive rank).
              Old supporter SVGs have been removed from this view and marked for deletion.
            </p>
            <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
              {PATREON_TIERS.map((tier) => {
                const pieces = [
                  { label: "Sleeve", item: patreonById.get(tier.sleeveId) },
                  { label: "Card Back", item: patreonById.get(tier.backId) },
                  { label: "Dice Set (d4-d20 + Coin)", item: patreonById.get(tier.diceId) },
                  { label: "Playmat", item: patreonById.get(tier.playmatId) },
                ];
                return (
                  <div
                    key={tier.id}
                    style={{
                      background: "rgba(10, 12, 18, 0.92)",
                      border: "1px solid rgba(212, 179, 106, 0.24)",
                      borderRadius: 14,
                      padding: 16,
                    }}
                  >
                    <div
                      style={{
                        display: "flex",
                        flexWrap: "wrap",
                        justifyContent: "space-between",
                        alignItems: "baseline",
                        gap: 10,
                        marginBottom: 12,
                      }}
                    >
                      <div>
                        <span style={styles.pill}>{tier.tierRoman}</span>{" "}
                        <strong style={{ fontSize: 18, color: "#fbf2df", marginLeft: 6 }}>
                          {tier.name} Collector Suite
                        </strong>
                        <div style={{ fontSize: 12, color: "#a9a091", marginTop: 4 }}>{tier.tagline}</div>
                      </div>
                      <span style={styles.pill}>Patreon Exclusive · Never Sold in Store</span>
                    </div>

                    <div
                      style={{
                        display: "grid",
                        gridTemplateColumns: "minmax(250px, 1.3fr) repeat(4, minmax(140px, 1fr)) minmax(165px, 0.95fr)",
                        gap: 12,
                        alignItems: "stretch",
                      }}
                    >
                      <div style={styles.cardBox}>
                        <img
                          src={`${BASE}cosmetics/patreon/${tier.folder}/overview.png`}
                          alt={`${tier.name} suite overview`}
                          style={{ width: "100%", height: 170, objectFit: "cover", borderRadius: 8, display: "block" }}
                        />
                        <div style={{ fontSize: 11, fontWeight: 600, color: "#e8decb", marginTop: 8 }}>
                          Full Suite Overview
                        </div>
                      </div>

                      {pieces.map(({ label, item }) => (
                        <div key={label} style={styles.cardBox}>
                          {item?.look && "imageUrl" in item.look && (
                            <img
                              src={item.look.imageUrl}
                              alt={item.name}
                              style={{ width: "100%", height: 140, objectFit: "cover", borderRadius: 8, display: "block" }}
                            />
                          )}
                          <div style={{ fontSize: 11, color: "#d4b36a", fontWeight: 700, marginTop: 8 }}>
                            {label}
                          </div>
                          <div style={{ fontSize: 12, fontWeight: 600, color: "#f3ead9", marginTop: 2 }}>
                            {item?.name ?? label}
                          </div>
                        </div>
                      ))}

                      <div
                        style={{
                          ...styles.cardBox,
                          border: "1px dashed rgba(212, 179, 106, 0.45)",
                          display: "flex",
                          flexDirection: "column",
                          justifyContent: "center",
                          alignItems: "center",
                          textAlign: "center",
                          gap: 8,
                        }}
                      >
                        <div
                          style={{
                            width: 72,
                            height: 72,
                            borderRadius: "50%",
                            border: "3px solid #d4b36a",
                            boxShadow: "0 0 18px rgba(212, 179, 106, 0.25)",
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "center",
                            fontSize: 11,
                            color: "#f4cd74",
                            fontWeight: 700,
                          }}
                        >
                          {tier.tierRoman}
                        </div>
                        <div style={{ fontSize: 11, color: "#f4cd74", fontWeight: 700 }}>
                          Profile Badge / Frame
                        </div>
                        <div style={{ fontSize: 11, color: "#a9a091", lineHeight: 1.4 }}>
                          {tier.badgeConcept} · In progress (optional vs Rank outside Competitive)
                        </div>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        )}

        {/* 2. LIVE 3D UNIFIED LEATHER DECK BOX */}
        {show("deck-box") && (
          <section style={styles.section}>
            <h2 style={styles.sectionTitle}>2. Live Unified 3D Leather Deck Box (Locked In)</h2>
            <p style={styles.sectionSub}>
              The one unified 3D leather deck box for every deck. Uses ONLY <code>models/deck-box-leather.glb</code> +
              3 JPG PBR maps (<code>leather-color.jpg</code>, <code>leather-normal.jpg</code>, <code>leather-roughness.jpg</code>) +
              procedural canvas wear. Hover the box to flip open the magnetic lid.
            </p>
            <div style={{ display: "grid", gridTemplateColumns: "340px 1fr", gap: 24, alignItems: "center" }}>
              <div
                style={{
                  ...styles.cardBox,
                  height: 360,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  position: "relative",
                }}
              >
                <DeckBox
                  name={deckPreset.label}
                  appearance={deckAppearance}
                  modelUrl={`${BASE}models/deck-box-leather.glb`}
                  artworkUrl={BASE}
                  onInspect={() => undefined}
                  className="deck-box-showcase-btn"
                  stageClassName="deck-box-showcase-stage"
                  statusClassName="deck-box-showcase-status"
                />
                <style>{`
                  .deck-box-showcase-btn {
                    width: 310px;
                    height: 330px;
                    border: none;
                    background: transparent;
                    padding: 0;
                    cursor: pointer;
                    position: relative;
                    display: block;
                  }
                  .deck-box-showcase-stage {
                    position: absolute;
                    inset: 0;
                    display: block;
                  }
                  .deck-box-showcase-status {
                    position: absolute;
                    inset: auto 0 10px 0;
                    text-align: center;
                    font-size: 12px;
                    color: #b7afa1;
                  }
                `}</style>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    Deck Color Identity (Live Shader Recoloring + Debossed Mana Symbols)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {DECK_BOX_PRESETS.map((p, idx) => (
                      <button
                        key={p.label}
                        type="button"
                        style={deckPresetIdx === idx ? styles.chipActive : styles.chip}
                        onClick={() => setDeckPresetIdx(idx)}
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    Cover Card Artwork (Live Scryfall Art Crop)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {FOIL_CARDS.map((card, idx) => (
                      <button
                        key={card.label}
                        type="button"
                        style={deckArtIdx === idx ? styles.chipActive : styles.chip}
                        onClick={() => setDeckArtIdx(idx)}
                      >
                        {card.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </div>
          </section>
        )}

        {/* 3. LIVE 11-TREATMENT CARD FOIL SHADERS */}
        {show("foils") && (
          <section style={styles.section}>
            <h2 style={styles.sectionTitle}>3. Live 11-Treatment Card Foil Shaders (Locked In)</h2>
            <p style={styles.sectionSub}>
              Move your mouse over the card to tilt it in WebGL2. Applies dynamically to any Magic card (zero static foil PNGs needed).
            </p>
            <div style={{ display: "grid", gridTemplateColumns: "320px 1fr", gap: 24, alignItems: "start" }}>
              <div
                style={{
                  ...styles.cardBox,
                  width: 300,
                  height: 418,
                  position: "relative",
                  overflow: "hidden",
                  padding: 10,
                }}
              >
                <div style={{ position: "relative", width: "100%", height: "100%" }}>
                  <FoilCardCanvas
                    url={FOIL_CARDS[foilCardIdx]!.url}
                    finish={foilId}
                    neonColor={neonColor}
                    patternKind={patternKind}
                    serialNumber={foilId === "double_rainbow" ? "042 / 500" : null}
                    borderColor={borderColor}
                    squareCorners={squareCorners}
                  />
                </div>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    All 11 WebGL2 Foil Treatments ({FOIL_FINISH_SPECS[foilId].label}: {FOIL_FINISH_SPECS[foilId].subtitle})
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {(Object.keys(FOIL_FINISH_SPECS) as FoilFinishId[]).map((id) => (
                      <button
                        key={id}
                        type="button"
                        style={foilId === id ? styles.chipActive : styles.chip}
                        onClick={() => setFoilId(id)}
                      >
                        {FOIL_FINISH_SPECS[id].label}
                      </button>
                    ))}
                  </div>
                </div>

                {foilId === "neon_ink" && (
                  <div>
                    <div style={{ fontSize: 12, fontWeight: 700, color: "#ff7ad9", marginBottom: 8 }}>
                      Neon Ink Palette (8 Live Shader Variants)
                    </div>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                      {NEON_COLORS.map((c) => (
                        <button
                          key={c}
                          type="button"
                          style={neonColor === c ? styles.chipActive : styles.chip}
                          onClick={() => setNeonColor(c)}
                        >
                          {c}
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                {foilId === "pattern_foil" && (
                  <div>
                    <div style={{ fontSize: 12, fontWeight: 700, color: "#6fe2ff", marginBottom: 8 }}>
                      Pattern Foil Lattice (6 Procedural Lattices)
                    </div>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                      {PATTERN_KINDS.map((p) => (
                        <button
                          key={p.id}
                          type="button"
                          style={patternKind === p.id ? styles.chipActive : styles.chip}
                          onClick={() => setPatternKind(p.id)}
                        >
                          {p.label}
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    Test Card (Live Scryfall Artwork)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {FOIL_CARDS.map((card, idx) => (
                      <button
                        key={card.label}
                        type="button"
                        style={foilCardIdx === idx ? styles.chipActive : styles.chip}
                        onClick={() => setFoilCardIdx(idx)}
                      >
                        {card.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a", marginBottom: 8 }}>
                    Border &amp; Corner Treatment
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {(["black", "white", "gold", "silver", "borderless"] as CardBorderColor[]).map((b) => (
                      <button
                        key={b}
                        type="button"
                        style={borderColor === b ? styles.chipActive : styles.chip}
                        onClick={() => setBorderColor(b)}
                      >
                        Border: {b}
                      </button>
                    ))}
                    <button
                      type="button"
                      style={squareCorners ? styles.chipActive : styles.chip}
                      onClick={() => setSquareCorners((v) => !v)}
                    >
                      {squareCorners ? "Square Corners (Collector's Ed)" : "Standard Rounded Corners"}
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </section>
        )}

        {/* 4. LIVE 3D SEALED MAGIC PRODUCTS (ALL 4,367 SKUS FROM 1993 TO 2027) */}
        {show("sealed") && (
          <section style={styles.section}>
            <h2 style={styles.sectionTitle}>
              4. Every Magic Sealed Product Ever Made ({fullSealedQuery.data?.totalProducts ?? 4367} Real SKUs · 1993 Alpha to 2027)
            </h2>
            <p style={styles.sectionSub}>
              Every one of the {fullSealedQuery.data?.totalProducts ?? 4367} MTGJSON v5 sealed products across{" "}
              {fullSealedQuery.data?.setsWithSealedProducts ?? 353}+ sets maps onto our 11 physical 3D forms using live
              Scryfall set symbols and artwork. Search ANY set, year, or product below (try &quot;Alpha&quot;, &quot;Secret Lair&quot;,
              &quot;Collector Booster&quot;, &quot;Commander&quot;, &quot;Fat Pack&quot;, or &quot;Case&quot;) and scrub the Open slider!
            </p>
            <div style={{ display: "grid", gridTemplateColumns: "340px 1fr", gap: 24, alignItems: "start" }}>
              <div style={{ ...styles.cardBox, display: "flex", flexDirection: "column", alignItems: "center", padding: 16 }}>
                <SealedProduct3D
                  kind={activeSealed.kind}
                  skin={activeSealed.skin}
                  openProgress={openProgress}
                  size={300}
                  interactive
                />
                <div style={{ width: "100%", marginTop: 12 }}>
                  <label style={{ fontSize: 12, color: "#c9c0b0", display: "block", marginBottom: 6 }}>
                    Open / Unwrap Progress: {Math.round(openProgress * 100)}%
                  </label>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.01}
                    value={openProgress}
                    onChange={(e) => setOpenProgress(Number(e.target.value))}
                    style={{ width: "100%" }}
                  />
                </div>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
                <div>
                  <strong style={{ fontSize: 18, color: "#f7eedb" }}>{activeSealed.title}</strong>
                  <div style={{ fontSize: 12, color: "#a8a091", marginTop: 4 }}>{activeSealed.subtitle}</div>
                </div>

                <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                  <button
                    type="button"
                    style={sealedMode === "full-index" ? styles.chipActive : styles.chip}
                    onClick={() => setSealedMode("full-index")}
                  >
                    Search All {fullProducts.length || 4367} Real MTG SKUs (1993-2027)
                  </button>
                  <button
                    type="button"
                    style={sealedMode === "forms" ? styles.chipActive : styles.chip}
                    onClick={() => setSealedMode("forms")}
                  >
                    Inspect All 11 Physical 3D Forms
                  </button>
                </div>

                {sealedMode === "full-index" ? (
                  <>
                    <input
                      type="search"
                      value={sealedSearch}
                      onChange={(e) => setSealedSearch(e.target.value)}
                      placeholder="Search 4,367 Magic sealed products by set, year, or name (e.g. Alpha, Foundations, Secret Lair, 1994, Collector)..."
                      style={styles.searchInput}
                    />
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                      <button
                        type="button"
                        style={sealedFormFilter === "all" ? styles.chipActive : styles.chip}
                        onClick={() => setSealedFormFilter("all")}
                      >
                        All Forms ({fullProducts.length})
                      </button>
                      {SEALED_MODEL_CATALOG.map((meta) => {
                        const count = fullProducts.filter((p) => p.physicalModelKind === meta.kind).length;
                        return (
                          <button
                            key={meta.kind}
                            type="button"
                            style={sealedFormFilter === meta.kind ? styles.chipActive : styles.chip}
                            onClick={() => setSealedFormFilter(meta.kind)}
                          >
                            {meta.label} ({count})
                          </button>
                        );
                      })}
                    </div>
                    <div style={{ fontSize: 12, color: "#9c9385" }}>
                      Showing first {Math.min(60, filteredSealedProducts.length)} of{" "}
                      <strong>{filteredSealedProducts.length}</strong> matching SKUs:
                    </div>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 6, maxHeight: 220, overflowY: "auto" }}>
                      {filteredSealedProducts.slice(0, 60).map((entry) => (
                        <button
                          key={entry.skuKey}
                          type="button"
                          style={selectedIndexEntry?.skuKey === entry.skuKey ? styles.chipActive : styles.chip}
                          onClick={() => setSelectedSkuKey(entry.skuKey)}
                        >
                          {entry.releaseYear} · {entry.setCode} · {entry.title}
                        </button>
                      ))}
                    </div>
                  </>
                ) : (
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {SEALED_MODEL_CATALOG.map((meta) => (
                      <button
                        key={meta.kind}
                        type="button"
                        style={selectedForm === meta.kind ? styles.chipActive : styles.chip}
                        onClick={() => setSelectedForm(meta.kind)}
                      >
                        {meta.label}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </section>
        )}

        {/* 5. CONSOLIDATED FREE DEFAULTS & PAID STORE CATALOG */}
        {show("store") && (
          <section style={styles.section}>
            <h2 style={styles.sectionTitle}>5. Consolidated Free Defaults &amp; Paid Store Catalog</h2>
            <p style={styles.sectionSub}>
              Everything players get for free vs everything sold in the Store, unified in one catalog: Free Defaults (including
              Near Mint &amp; Lightly Played wear + Clean playmat), Store Sleeves, Store Dice Sets, all 55 Store Playmats,
              Paid Card &amp; Sleeve Wear Effects, and Paid Playmat Surface Effects.
            </p>

            <div style={{ display: "flex", flexWrap: "wrap", gap: 8, marginBottom: 20 }}>
              {(
                [
                  ["free-defaults", "Free Defaults (Dice, Backs, Sleeves + Free Wear/Clean)"],
                  ["store-sleeves", `Store Sleeves & Backs (${storeSleeveItems.length})`],
                  ["store-dice", `Store Dice Sets (${storeDiceItems.length})`],
                  ["store-playmats", `Store Playmats (${ALL_PLAYMATS.length + storeFeaturedPlaymats.length})`],
                  ["store-wear", "Store Card & Sleeve Wear Effects (8 Paid)"],
                  ["store-playmat-effects", "Store Playmat Surface Effects (7 Paid)"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  style={storeTab === id ? styles.tabActive : styles.tab}
                  onClick={() => setStoreTab(id)}
                >
                  {label}
                </button>
              ))}
            </div>

            {storeTab === "free-defaults" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
                <div>
                  <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a", marginBottom: 10 }}>
                    Free Starter Dice, Card Backs &amp; Sleeves (Included Free on Every Account)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: 14 }}>
                    {freeDefaultCatalogItems.map((item) => {
                      const spec3d = LIVE_3D_SPEC_BY_ID.get(item.id);
                      const imgSrc =
                        item.look && "imageUrl" in item.look ? item.look.imageUrl : "";
                      return (
                        <div key={item.id} style={styles.cardBox}>
                          {spec3d ? (
                            <Sleeve2DThumb
                              spec={spec3d}
                              onClick={() => inspectIn3D(spec3d.id)}
                            />
                          ) : imgSrc ? (
                            <img
                              src={imgSrc}
                              alt={item.name}
                              onClick={() => {
                                setLightboxImage({
                                  src: imgSrc,
                                  title: item.name,
                                  subtitle: item.subtitle ?? "",
                                });
                              }}
                              style={{
                                width: "100%",
                                height: 170,
                                objectFit: "cover",
                                borderRadius: 8,
                                background: "#12151f",
                                display: "block",
                                cursor: "pointer",
                              }}
                            />
                          ) : null}
                          <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between", gap: 6 }}>
                            <strong style={{ fontSize: 13, color: "#f6ecd8" }}>{spec3d?.name ?? item.name}</strong>
                            <span style={{ fontSize: 12, color: "#7aeac6", fontWeight: 700 }}>Free</span>
                          </div>
                          <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 4, lineHeight: 1.4 }}>
                            {spec3d?.notes ?? item.subtitle}
                          </div>
                          <div style={{ marginTop: 8, display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                            {spec3d ? (
                              <button
                                type="button"
                                style={styles.chipActive}
                                onClick={() => inspectIn3D(spec3d.id)}
                              >
                                Inspect Live 3D Model
                              </button>
                            ) : (
                              <span style={styles.pill}>Locked In · Free Default</span>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>

                <div>
                  <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a", marginBottom: 10 }}>
                    Free Default Condition &amp; Surface Effects (Near Mint, Lightly Played, Clean Playmat)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(185px, 1fr))", gap: 12 }}>
                    {CARD_WEAR_TIERS.filter((t) => t.id === "nm" || t.id === "lp").map((spec) => (
                      <WearCanvasCard
                        key={`free-card-${spec.id}`}
                        target="card"
                        tier={spec.id}
                        label={`Card: ${spec.label}`}
                        seed={spec.defaultSeed}
                        price="Free"
                        badgeText="Default"
                      />
                    ))}
                    {SLEEVE_WEAR_TIERS.filter((t) => t.id === "nm" || t.id === "lp").map((spec) => (
                      <WearCanvasCard
                        key={`free-sleeve-${spec.id}`}
                        target="sleeve"
                        tier={spec.id}
                        label={`Sleeve: ${spec.label}`}
                        seed={spec.defaultSeed}
                        price="Free"
                        badgeText="Default"
                      />
                    ))}
                    <div style={{ ...styles.cardBox, gridColumn: "span 2" }}>
                      <PlaymatCanvasView spec={ALL_PLAYMATS[0]!} width={360} height={212} effectId="clean" effectSeed={0} />
                      <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between" }}>
                        <strong style={{ fontSize: 13, color: "#f3ead9" }}>Playmat Effect: Clean</strong>
                        <span style={{ fontSize: 12, color: "#7aeac6", fontWeight: 700 }}>Free</span>
                      </div>
                      <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 3 }}>
                        Fresh out of the tube with zero wear, stains, or creases.
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            )}

            {storeTab === "store-sleeves" && (
              <div>
                <div style={{ fontSize: 12, color: "#7aeac6", marginBottom: 12 }}>
                  Click any Store Sleeve or the promoted Store Card Back to inspect its real interactive 3D model above (straight flat top edge, zero divot).
                </div>
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: 14 }}>
                  {LIVE_3D_COSMETIC_SPECS.filter(
                    (s) =>
                      s.category === "Store Sleeve" ||
                      s.category === "Store Card Back" ||
                      s.category === "Classic Color Sleeve",
                  ).map((spec) => (
                    <div key={spec.id} style={styles.cardBox}>
                      <Sleeve2DThumb
                        spec={spec}
                        onClick={() => inspectIn3D(spec.id)}
                      />
                      <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between", gap: 6 }}>
                        <strong style={{ fontSize: 13, color: "#f6ecd8" }}>{spec.name}</strong>
                        <span style={{ fontSize: 12, color: "#e2bc6b", fontWeight: 700 }}>{spec.price}</span>
                      </div>
                      <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 4 }}>{spec.notes}</div>
                      <div style={{ marginTop: 8 }}>
                        <button
                          type="button"
                          style={styles.chipActive}
                          onClick={() => inspectIn3D(spec.id)}
                        >
                          Inspect Live 3D Model
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}

            {storeTab === "store-dice" && (
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: 14 }}>
                {storeDiceItems.map((item) => (
                  <div key={item.id} style={styles.cardBox}>
                    {item.look && "imageUrl" in item.look && (
                      <img
                        src={item.look.imageUrl}
                        alt={item.name}
                        style={{ width: "100%", height: 170, objectFit: "cover", borderRadius: 8, display: "block" }}
                      />
                    )}
                    <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between", gap: 6 }}>
                      <strong style={{ fontSize: 13, color: "#f6ecd8" }}>{item.name}</strong>
                      <span style={{ fontSize: 12, color: "#e2bc6b", fontWeight: 700 }}>{item.price}</span>
                    </div>
                    <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 4 }}>{item.subtitle}</div>
                    <div style={{ marginTop: 8 }}>
                      <span style={styles.pill}>Locked In · Full Polyhedral Set + d2 Coin</span>
                    </div>
                  </div>
                ))}
              </div>
            )}

            {storeTab === "store-playmats" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 20 }}>
                <div>
                  <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a", marginBottom: 10 }}>
                    Featured Store Playmats with Baked Cloth Weave PBR Maps (2)
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(280px, 1fr))", gap: 14 }}>
                    {storeFeaturedPlaymats.map((item) => (
                      <div key={item.id} style={styles.cardBox}>
                        {item.look && "imageUrl" in item.look && (
                          <img
                            src={item.look.imageUrl}
                            alt={item.name}
                            style={{ width: "100%", height: 165, objectFit: "cover", borderRadius: 8, display: "block" }}
                          />
                        )}
                        <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between" }}>
                          <strong style={{ fontSize: 13, color: "#f6ecd8" }}>{item.name}</strong>
                          <span style={{ fontSize: 12, color: "#e2bc6b", fontWeight: 700 }}>{item.price}</span>
                        </div>
                        <div style={{ fontSize: 11, color: "#a49b8d", marginTop: 4 }}>{item.subtitle}</div>
                      </div>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a", marginBottom: 10 }}>
                    All 53 Procedural &amp; Museum-Art Store Playmats ($0.99 to $3.99)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8, marginBottom: 14 }}>
                    {(
                      [
                        ["all", `All (${ALL_PLAYMATS.length})`],
                        ["brand", `Brand & Ornamental (${ALL_PLAYMATS.filter((m) => m.group === "brand").length})`],
                        ["material", `Tactile Materials (${ALL_PLAYMATS.filter((m) => m.group === "material").length})`],
                        ["art", `Locked Artwork (${ALL_PLAYMATS.filter((m) => m.group === "art").length})`],
                      ] as const
                    ).map(([g, label]) => (
                      <button
                        key={g}
                        type="button"
                        style={playmatGroupFilter === g ? styles.chipActive : styles.chip}
                        onClick={() => setPlaymatGroupFilter(g)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(210px, 1fr))", gap: 12 }}>
                    {filteredPlaymats.map((mat) => (
                      <button
                        key={mat.slug}
                        type="button"
                        onClick={() => {
                          setSelectedPlaymatSlug(mat.slug);
                          setStoreTab("store-playmat-effects");
                        }}
                        style={{
                          ...styles.cardBox,
                          textAlign: "left",
                          cursor: "pointer",
                          borderColor: mat.slug === selectedPlaymatSlug ? "#e2bc6b" : "rgba(255,255,255,0.08)",
                        }}
                      >
                        <PlaymatCanvasView spec={mat} width={220} height={130} />
                        <div style={{ marginTop: 8, display: "flex", justifyContent: "space-between", gap: 6 }}>
                          <strong style={{ fontSize: 12, color: "#f3ead9" }}>{mat.name}</strong>
                          <span style={{ fontSize: 11, color: "#e2bc6b", fontWeight: 700 }}>{mat.priceLabel}</span>
                        </div>
                        <div style={{ fontSize: 11, color: "#9c9385", marginTop: 2 }}>
                          {mat.rarity} · {mat.edge.label}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}

            {storeTab === "store-wear" && (
              <div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 10 }}>
                  <div style={{ fontSize: 13, color: "#b7afa1" }}>
                    Paid Card &amp; Sleeve Condition Effects ($2.99 each). Near Mint &amp; Lightly Played are listed under Free Defaults.
                  </div>
                  <button
                    type="button"
                    style={styles.tabActive}
                    onClick={() => setWearSeedOffset((v) => (v + 137) % 800)}
                  >
                    Randomize Wear Pattern Seeds
                  </button>
                </div>

                <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a" }}>Paid Card Wear Effects (4)</div>
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(190px, 1fr))", gap: 12 }}>
                  {CARD_WEAR_TIERS.filter((t) => t.id !== "nm" && t.id !== "lp").map((spec) => (
                    <WearCanvasCard
                      key={`paid-card-${spec.id}`}
                      target="card"
                      tier={spec.id}
                      label={spec.label}
                      seed={100 + ((spec.defaultSeed + wearSeedOffset) % 899)}
                      price="$2.99"
                    />
                  ))}
                </div>

                <div style={{ fontSize: 13, fontWeight: 700, color: "#d4b36a" }}>Paid Sleeve Wear Effects (4)</div>
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(190px, 1fr))", gap: 12 }}>
                  {SLEEVE_WEAR_TIERS.filter((t) => t.id !== "nm" && t.id !== "lp").map((spec) => (
                    <WearCanvasCard
                      key={`paid-sleeve-${spec.id}`}
                      target="sleeve"
                      tier={spec.id}
                      label={spec.label}
                      seed={100 + ((spec.defaultSeed + wearSeedOffset) % 899)}
                      price="$2.99"
                    />
                  ))}
                </div>
              </div>
            )}

            {storeTab === "store-playmat-effects" && (
              <div style={{ display: "grid", gridTemplateColumns: "minmax(340px, 560px) 1fr", gap: 22, alignItems: "start" }}>
                <div style={styles.cardBox}>
                  <PlaymatCanvasView
                    spec={activePlaymat}
                    width={560}
                    height={330}
                    effectId={selectedPlaymatEffect}
                    effectSeed={playmatEffectSeed}
                  />
                  <div style={{ marginTop: 10, display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                      <strong style={{ color: "#f6ecd8" }}>{activePlaymat.name}</strong>
                      <span style={{ color: "#a49b8d", fontSize: 12, marginLeft: 8 }}>Base Playmat</span>
                    </div>
                    <span style={styles.pill}>
                      {PLAYMAT_EFFECTS.find((e) => e.id === selectedPlaymatEffect)?.name}
                    </span>
                  </div>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "#d4b36a" }}>
                    7 Paid Playmat Surface Effects ($0.49 to $1.49 · Clean is in Free Defaults)
                  </div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
                    {PLAYMAT_EFFECTS.filter((e) => !e.isFree).map((eff) => (
                      <button
                        key={eff.id}
                        type="button"
                        style={selectedPlaymatEffect === eff.id ? styles.chipActive : styles.chip}
                        onClick={() => {
                          setSelectedPlaymatEffect(eff.id);
                          setPlaymatEffectSeed(eff.defaultSeed || 418);
                        }}
                      >
                        {eff.name} ({eff.priceLabel})
                      </button>
                    ))}
                  </div>
                  <div style={{ fontSize: 12, color: "#b7afa1" }}>
                    {PLAYMAT_EFFECTS.find((e) => e.id === selectedPlaymatEffect)?.description}
                  </div>
                  <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                    <button
                      type="button"
                      style={styles.tabActive}
                      onClick={() => setPlaymatEffectSeed((s) => 100 + ((s + 173) % 899))}
                    >
                      Randomize Effect Seed (#{playmatEffectSeed})
                    </button>
                    <button
                      type="button"
                      style={styles.chip}
                      onClick={() => setStoreTab("store-playmats")}
                    >
                      Pick Different Base Playmat (53 options)
                    </button>
                  </div>
                </div>
              </div>
            )}
          </section>
        )}
      </main>

      {lightboxImage && (
        <div
          role="dialog"
          aria-modal="true"
          onClick={() => setLightboxImage(null)}
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(5, 7, 12, 0.88)",
            backdropFilter: "blur(6px)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            padding: 28,
            zIndex: 1000,
            cursor: "zoom-out",
          }}
        >
          <div
            onClick={(e) => e.stopPropagation()}
            style={{
              maxWidth: 780,
              width: "100%",
              background: "#12151f",
              border: "1px solid rgba(226, 188, 107, 0.45)",
              borderRadius: 16,
              padding: 18,
              cursor: "default",
            }}
          >
            <img
              src={lightboxImage.src}
              alt={lightboxImage.title}
              style={{
                width: "100%",
                maxHeight: "72vh",
                objectFit: "contain",
                borderRadius: 10,
                background: "#0a0c12",
                display: "block",
              }}
            />
            <div style={{ marginTop: 14, display: "flex", justifyContent: "space-between", alignItems: "center", gap: 12 }}>
              <div>
                <strong style={{ fontSize: 16, color: "#fbf2df" }}>{lightboxImage.title}</strong>
                <div style={{ fontSize: 12, color: "#b7afa1", marginTop: 4 }}>{lightboxImage.subtitle}</div>
              </div>
              <button
                type="button"
                style={styles.tabActive}
                onClick={() => setLightboxImage(null)}
              >
                Close
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
