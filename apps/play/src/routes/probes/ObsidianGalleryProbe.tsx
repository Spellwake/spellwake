import {
  useState,
  type ReactElement,
} from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ChevronDown,
  CircleUserRound,
  Handshake,
  LogOut,
  MessageCircle,
  MessageSquare,
  MoreHorizontal,
  Palette,
  Play,
  Plus,
  Search,
  Settings,
  Shield,
  Sparkles,
  Swords,
  Trash2,
  Upload,
} from "lucide-react";
import {
  ActionButton,
  ActionMenu,
  AttentionBadge,
  BorderlessZoneFan,
  CardsIcon,
  ChatComposer,
  ChatMessage,
  Checkbox,
  CoinAmount,
  ConfirmationDialog,
  DecksIcon,
  Dialog,
  EmailCodeEntry,
  EmptyState,
  FeedbackMessages,
  FilterChip,
  FloatingManaPool,
  ListingRow,
  ListingsIcon,
  LoadingShape,
  LoadingState,
  MatchActions,
  ObsidianButton,
  ObsidianInput,
  ObsidianPopoverCard,
  ObsidianSelect,
  PacksIcon,
  PanelTabs,
  PlayerAvatar,
  PlayerIdentity,
  QuantityControl,
  RadioGroup,
  RangeSlider,
  RankIdentity,
  RankProgress,
  SeatPill,
  SeatRail,
  SectionNavigation,
  SelectMenu,
  SettingSwitch,
  TextField,
  Tooltip,
  TradeClosedNotice,
  TradeReadinessBadge,
  TradeStatusLine,
  TurnPhaseDisplay,
  TurnPhaseDock,
  designPixels,
  manaSymbolDataUrl,
  obsidianBrassTheme,
  type FeedbackItem,
  type ManaOrbCode,
  type MatchPhase,
  type ObsidianPhase,
  type ZoneFanCard,
} from "@spellwake/ui";
import { DeckBox, type ManaColor } from "@spellwake/deck-box";
import { destinations, type Destination } from "../navigation";
import { motionLanguage as m } from "../../lib/motion";
import * as shellStyles from "../../components/shell/shell.css";
import * as shelfStyles from "../collection/deck-shelf.css";
import * as s from "./obsidian-gallery.css";

const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;
const DECK_BOX_MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?bend=1`;

const APPROVED_REFS = [
  {
    id: "collection",
    name: "Collection (Nov 2026 Approved)",
    tag: "Frosted glass over hall art",
    src: "/__dev-refs/collection.png",
  },
  {
    id: "open-play",
    name: "Open Play Lobby (Nov 2026 Approved)",
    tag: "Translucent panels & brass tabs",
    src: "/__dev-refs/open-play.png",
  },
  {
    id: "format-menu",
    name: "Format Menu & Popover (Nov 2026 Approved)",
    tag: "Floating frosted dropdown",
    src: "/__dev-refs/format-menu.png",
  },
] as const;

const COLLECTION_DECKS: readonly {
  id: string;
  name: string;
  format: string;
  formatKey: string;
  colors: readonly ManaColor[];
  faceArt: string;
}[] = [
  {
    id: "goblins",
    name: "Goblins",
    format: "Standard",
    formatKey: "standard",
    colors: ["R"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/8/2/824b2d73-2151-4e5e-9f05-8f63e2bdcaa9.jpg?1783909065",
  },
  {
    id: "blue-control",
    name: "Blue Control",
    format: "Modern",
    formatKey: "modern",
    colors: ["U"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/9/2/92879924-7e74-4811-9c1b-e9e176ecf9bc.jpg?1793111872",
  },
  {
    id: "elves",
    name: "Elves",
    format: "Commander",
    formatKey: "commander",
    colors: ["G"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/0/0/006ff5a3-355b-4a7d-b402-bb3c8d32a585.jpg?1785497593",
  },
  {
    id: "angels",
    name: "Angels",
    format: "Standard",
    formatKey: "standard",
    colors: ["W"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/b/8/b8c5e74c-96e7-4a1f-93b7-14d776fe4b2d.jpg?1787563091",
  },
  {
    id: "graveyard",
    name: "Graveyard",
    format: "Modern",
    formatKey: "modern",
    colors: ["B"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/3/b/3b4faa6e-5013-4c59-80f5-662a386672eb.jpg?1783904558",
  },
  {
    id: "dragons",
    name: "Dragons",
    format: "Commander",
    formatKey: "commander",
    colors: ["R"],
    faceArt:
      "https://cards.scryfall.io/art_crop/front/9/0/904ff94a-4db4-44a6-8593-89c32905b3fc.jpg?1783911813",
  },
];

const SAMPLE_CARDS: readonly ZoneFanCard[] = [
  {
    id: "bolt",
    name: "Lightning Bolt",
    artUrl:
      "https://cards.scryfall.io/normal/front/7/7/77c6fa74-5543-42ac-9ead-0e890b188e99.jpg",
    playable: true,
  },
  {
    id: "guide",
    name: "Goblin Guide",
    artUrl:
      "https://cards.scryfall.io/normal/front/3/c/3c0f5411-1940-410f-96ce-6f92513f753a.jpg",
    playable: true,
  },
  {
    id: "cryptic",
    name: "Cryptic Command",
    artUrl:
      "https://cards.scryfall.io/normal/front/3/0/30f6fca9-003b-4f6b-9d6e-1e88adda4155.jpg",
    playable: true,
  },
  {
    id: "vial",
    name: "Aether Vial",
    artUrl:
      "https://cards.scryfall.io/normal/front/1/1/11e8d2fd-b132-4807-9410-8edeffa519ed.jpg",
  },
  {
    id: "shock",
    name: "Shock",
    artUrl:
      "https://cards.scryfall.io/normal/front/2/9/298747bb-eb40-4b58-bb22-4ac2bc1d795c.jpg",
    playable: true,
  },
];

const SEATS = [
  { id: "you", name: "You", life: 20, active: true },
  { id: "alex", name: "Alex", life: 17, active: false },
  { id: "morgan", name: "Morgan", life: 20, active: false },
  { id: "sam", name: "Sam", life: 14, active: false },
  { id: "riley", name: "Riley", life: 20, active: false },
  { id: "jordan", name: "Jordan", life: 19, active: false },
] as const;

const PHASE_ORDER: readonly {
  id: ObsidianPhase;
  legacyId: MatchPhase;
  label: string;
}[] = [
  { id: "beginning", legacyId: "beginning", label: "Beginning" },
  { id: "main1", legacyId: "first-main", label: "First main" },
  { id: "combat", legacyId: "combat", label: "Combat" },
  { id: "main2", legacyId: "second-main", label: "Second main" },
  { id: "ending", legacyId: "end", label: "End" },
];

const FORMAT_OPTIONS = [
  { value: "all", label: "All formats" },
  { value: "commander", label: "Commander" },
  { value: "standard", label: "Standard" },
  { value: "modern", label: "Modern" },
  { value: "legacy", label: "Legacy" },
] as const;

const JUMP_SECTIONS = [
  ["#type", "Type & Glass"],
  ["#buttons", "Buttons"],
  ["#inputs", "Fields & Filters"],
  ["#prefs", "Prefs & Amounts"],
  ["#nav", "Nav, Identity & Rank"],
  ["#overlays", "Overlays & Feedback"],
  ["#match", "Match HUD & Mana"],
  ["#social", "Social, Market & Trade"],
] as const;

type ViewMode = "collection" | "library" | "refs";

/**
 * Exact gliding gold line + diamond destination nav from AppHeader.tsx,
 * driven by local state inside the live Collection preview.
 */
function AnimatedDestinationNav({
  currentId,
  onSelect,
}: {
  currentId: Destination["id"];
  onSelect: (dest: Destination) => void;
}): ReactElement {
  return (
    <nav className={shellStyles.destinationNav} aria-label="Application">
      {destinations.map((destination) => {
        const isCurrent = destination.id === currentId;
        return (
          <button
            key={destination.id}
            type="button"
            className={`${shellStyles.destinationLink} ${s.navButtonReset}`}
            aria-current={isCurrent ? "page" : undefined}
            onClick={() => onSelect(destination)}
          >
            <span>{destination.label}</span>
            {isCurrent && (
              <motion.span
                aria-hidden="true"
                className={shellStyles.marker}
                layoutId="probe-destination-marker"
                transition={{
                  type: "spring",
                  stiffness: 420,
                  damping: 34,
                  mass: 0.8,
                }}
              />
            )}
          </button>
        );
      })}
    </nav>
  );
}

/**
 * Full interactive specimen gallery & real-model live Collection Screen for
 * Spellwake's Obsidian Glass & Sculpted Gold @spellwake/ui library.
 */
export function ObsidianGalleryProbe(): ReactElement {
  const [viewMode, setViewMode] = useState<ViewMode>("collection");
  const [backdrop, setBackdrop] = useState<"hall" | "night">("hall");
  const [zoomedRef, setZoomedRef] = useState<
    (typeof APPROVED_REFS)[number] | null
  >(null);

  // Real shell & Collection state
  const [destinationId, setDestinationId] =
    useState<Destination["id"]>("collection");
  const [sectionPath, setSectionPath] = useState("/collection/decks");
  const [deckSearch, setDeckSearch] = useState("");
  const [deckFormat, setDeckFormat] = useState("all");

  // Component library state
  const [search, setSearch] = useState("");
  const [deckName, setDeckName] = useState("Izzet Tempo");
  const [format, setFormat] = useState("commander");
  const [foilOnly, setFoilOnly] = useState(true);
  const [ownedOnly, setOwnedOnly] = useState(false);
  const [activeChips, setActiveChips] = useState([
    "Instant",
    "Red",
    "CMC <= 2",
  ]);
  const [autoPass, setAutoPass] = useState(true);
  const [soundAlerts, setSoundAlerts] = useState(false);
  const [tableVoice, setTableVoice] = useState("priority");
  const [formatChip, setFormatChip] = useState("commander");
  const [masterVolume, setMasterVolume] = useState(72);
  const [cardQty, setCardQty] = useState(3);
  const [navHref, setNavHref] = useState("#decks");
  const [tabUnderline, setTabUnderline] = useState("all");
  const [tabSegmented, setTabSegmented] = useState("grid");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [feedbackItems, setFeedbackItems] = useState<FeedbackItem[]>([
    { id: "saved", text: "Deck saved to your library.", tone: "success" },
    {
      id: "warn",
      text: "2 cards need another printing before ranked play.",
      tone: "warning",
    },
  ]);

  // Match HUD
  const [chatPressed, setChatPressed] = useState(false);
  const [viewingSeat, setViewingSeat] = useState("you");
  const [targetingSeats, setTargetingSeats] = useState(false);
  const [manaTapHistory, setManaTapHistory] = useState<ManaOrbCode[]>([
    "R",
    "R",
    "U",
    "G",
    "C",
  ]);
  const [phaseIndex, setPhaseIndex] = useState(1);
  const [stops, setStops] = useState<Set<ObsidianPhase>>(
    () => new Set<ObsidianPhase>(["ending"]),
  );
  const [zoneOverlayOpen, setZoneOverlayOpen] = useState(false);
  const [hoveredHand, setHoveredHand] = useState<string | null>(null);

  // Social, Account, Market & Trade
  const [chatDraft, setChatDraft] = useState("");
  const [selectedListing, setSelectedListing] = useState(true);
  const [emailCode, setEmailCode] = useState("482");
  const [lastAction, setLastAction] = useState(
    "Live 3D DeckBoxes, real logo & coin, animated tabs ready.",
  );

  const activeDestination =
    destinations.find((d) => d.id === destinationId) ?? destinations[1]!;

  const manaCounts = (["W", "U", "B", "R", "G", "C"] as const).map((color) => ({
    color,
    amount: manaTapHistory.filter((entry) => entry === color).length,
  }));

  const tapMana = (color: ManaOrbCode) => {
    setManaTapHistory((cur) => [...cur, color]);
    setLastAction(`Tapped for 1 {${color}} mana.`);
  };

  const undoMana = () => {
    setManaTapHistory((cur) => {
      if (cur.length === 0) return cur;
      const popped = cur[cur.length - 1];
      setLastAction(`Undid last mana tap ({${popped}}).`);
      return cur.slice(0, -1);
    });
  };

  const visibleDecks = COLLECTION_DECKS.filter((deck) => {
    const matchesFormat = deckFormat === "all" || deck.formatKey === deckFormat;
    const q = deckSearch.trim().toLowerCase();
    const matchesQuery =
      !q ||
      deck.name.toLowerCase().includes(q) ||
      deck.format.toLowerCase().includes(q);
    return matchesFormat && matchesQuery;
  });

  const currentPhase = PHASE_ORDER[phaseIndex]!;

  return (
    <div
      className={`${obsidianBrassTheme} ${s.page} ${s.pageBackdrop[backdrop]}`}
    >
      {/* Compact Top Switcher */}
      <div className={s.modeStrip}>
        <div
          className={s.modeTabs}
          role="tablist"
          aria-label="Gallery presentation mode"
        >
          {(
            [
              ["collection", "Live Collection Screen"],
              ["library", "Full Component Library"],
              ["refs", "Approved Nov 2026 Refs"],
            ] as const
          ).map(([id, label]) => (
            <ObsidianButton
              key={id}
              role="tab"
              aria-selected={viewMode === id}
              variant={viewMode === id ? "primary" : "ghost"}
              size="sm"
              onClick={() => setViewMode(id)}
            >
              {label}
            </ObsidianButton>
          ))}
        </div>

        <span className={s.statusReadout} role="status">
          {lastAction}
        </span>

        <div className={s.modeTabs} role="group" aria-label="Backdrop">
          {(
            [
              ["hall", "Moonlit Hall"],
              ["night", "Obsidian Night"],
            ] as const
          ).map(([id, label]) => (
            <ObsidianButton
              key={id}
              variant={backdrop === id ? "framedGold" : "ghost"}
              size="sm"
              onClick={() => setBackdrop(id)}
            >
              {label}
            </ObsidianButton>
          ))}
        </div>
      </div>

      {/* MODE 1: LIVE CONSTRUCTED COLLECTION SCREEN (REAL SHELL + REAL 3D DECK BOXES) */}
      {viewMode === "collection" && (
        <div className={s.liveAppFrame}>
          {/* Real Spellwake AppHeader chrome: actual logo.svg + curved dip, animated gold marker, actual coin.svg, MessageSquare, Account ActionMenu */}
          <header className={shellStyles.header} data-frame="header">
            <button
              type="button"
              className={`${shellStyles.logo} ${s.navButtonReset}`}
              aria-label="Spellwake home"
              onClick={() => {
                setDestinationId("collection");
                setSectionPath("/collection/decks");
                setLastAction("Returned to Collection -> Decks.");
              }}
            >
              <img
                className={shellStyles.logoMark}
                src={asset("logo.svg")}
                alt="Spellwake"
              />
            </button>

            <AnimatedDestinationNav
              currentId={destinationId}
              onSelect={(dest) => {
                setDestinationId(dest.id);
                setSectionPath(dest.sections[0]?.path ?? dest.path);
                setLastAction(`Switched to ${dest.label}.`);
              }}
            />

            <div className={shellStyles.headerActions}>
              <span className={shellStyles.balance}>
                <CoinAmount amount={12450} iconSrc={asset("coin.svg")} />
              </span>
              <button
                type="button"
                className={shellStyles.iconAction}
                aria-label="Messages, 2 new updates"
                onClick={() => setLastAction("Opened Messages overlay.")}
              >
                <MessageSquare size={designPixels(31)} strokeWidth={1.5} />
                <span className={shellStyles.newDot} aria-hidden="true" />
              </button>
              <ActionMenu
                label="Account"
                commands={[
                  {
                    id: "profile",
                    label: "Aaron",
                    detail: "View profile",
                    leading: <CircleUserRound />,
                  },
                  {
                    id: "cosmetics",
                    label: "Cosmetics",
                    leading: <Palette />,
                    dividerBefore: true,
                  },
                  {
                    id: "defaults",
                    label: "Default settings",
                    leading: <Settings />,
                  },
                  {
                    id: "policy",
                    label: "Policy & Commitment",
                    leading: <Handshake />,
                    dividerBefore: true,
                  },
                  {
                    id: "sign-out",
                    label: "Sign out",
                    leading: <LogOut />,
                    dividerBefore: true,
                  },
                ]}
                onCommand={(id) => setLastAction(`Account menu -> ${id}.`)}
                trigger={
                  <button
                    type="button"
                    className={shellStyles.account}
                    aria-label="Account"
                  >
                    <span className={shellStyles.portrait}>
                      <img
                        src={COLLECTION_DECKS[0]!.faceArt}
                        alt=""
                        className={shellStyles.portraitArt}
                        style={{
                          width: "100%",
                          height: "100%",
                          objectFit: "cover",
                        }}
                      />
                    </span>
                  </button>
                }
              />
            </div>
          </header>

          {/* Real AppShell workspace: frosted left SectionNavigation rail + DeckShelfPage body with actual 3D DeckBox models */}
          <div className={shellStyles.workspace}>
            <div className={`${shellStyles.railSlot} ${s.liveRailWrap}`}>
              <AnimatePresence initial={false} mode="wait">
                <motion.div
                  key={activeDestination.id}
                  className={shellStyles.railSections}
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{
                    duration: m.duration.feedback,
                    ease: m.ease.arrive,
                  }}
                >
                  <SectionNavigation
                    label={activeDestination.label}
                    surface="clear"
                    currentHref={sectionPath}
                    links={activeDestination.sections.map((section) => ({
                      href: section.path,
                      label: section.label,
                      icon: section.icon,
                    }))}
                    onNavigate={(event, link) => {
                      event.preventDefault();
                      setSectionPath(link.href);
                      setLastAction(
                        `${activeDestination.label} -> ${link.label}.`,
                      );
                    }}
                  />
                </motion.div>
              </AnimatePresence>
            </div>

            <main className={shellStyles.stage}>
              <section
                className={shelfStyles.page}
                aria-label="Decks"
              >
                <div className={shelfStyles.toolbar}>
                  <div className={shelfStyles.search}>
                    <TextField
                      type="search"
                      label="Search decks"
                      placeholder="Search decks..."
                      value={deckSearch}
                      onValueChange={setDeckSearch}
                      hideLabel
                    />
                  </div>
                  <div
                    className={`${shelfStyles.format} ${shelfStyles.formatWide}`}
                  >
                    <SelectMenu
                      label="Format"
                      value={deckFormat}
                      options={FORMAT_OPTIONS}
                      onValueChange={(next) => {
                        setDeckFormat(next);
                        setLastAction(`Filtered decks by ${next}.`);
                      }}
                    />
                  </div>
                  <ActionButton
                    icon={<Upload />}
                    onClick={() => setLastAction("Opened Import deck dialog.")}
                  >
                    Import deck
                  </ActionButton>
                  <ObsidianButton
                    variant="framedGold"
                    onClick={() => setDialogOpen(true)}
                  >
                    <Plus size={19} aria-hidden="true" />
                    Create deck
                  </ObsidianButton>
                </div>

                {visibleDecks.length > 0 ? (
                  <div
                    className={shelfStyles.scroll}
                    role="region"
                    aria-label="Deck library"
                    tabIndex={0}
                  >
                    <div className={shelfStyles.grid}>
                      {visibleDecks.map((deck, index) => (
                        <motion.article
                          key={deck.id}
                          className={shelfStyles.deck}
                          initial={{ opacity: 0, y: m.travel }}
                          animate={{ opacity: 1, y: 0 }}
                          transition={{
                            duration: m.duration.hero,
                            ease: m.ease.arrive,
                            delay: m.duration.settle + index * m.stagger,
                          }}
                        >
                          <DeckBox
                            name={deck.name}
                            appearance={{
                              colors: deck.colors,
                              faceArt: deck.faceArt,
                            }}
                            modelUrl={DECK_BOX_MODEL_URL}
                            artworkUrl={import.meta.env.BASE_URL}
                            className={shelfStyles.open}
                            stageClassName={shelfStyles.boxStage}
                            statusClassName={shelfStyles.boxStatus}
                            onInspect={() =>
                              setLastAction(
                                `Opened 3D deck box: ${deck.name} (${deck.format}).`,
                              )
                            }
                          />
                          <div className={shelfStyles.caption}>
                            <div className={shelfStyles.title}>
                              <h2
                                className={shelfStyles.name}
                                title={deck.name}
                              >
                                {deck.name}
                              </h2>
                              <p className={shelfStyles.formatLine}>
                                {deck.format}
                              </p>
                            </div>
                            <span className={shelfStyles.play}>
                              <ActionButton
                                treatment="compact-form"
                                icon={<Play fill="currentColor" />}
                                aria-label={`Play ${deck.name}`}
                                onClick={() =>
                                  setLastAction(
                                    `Queued ${deck.name} (${deck.format}) to play.`,
                                  )
                                }
                              >
                                Play
                              </ActionButton>
                            </span>
                          </div>
                        </motion.article>
                      ))}
                    </div>
                  </div>
                ) : (
                  <div className={shelfStyles.center}>
                    <EmptyState
                      title="No matching decks"
                      description="Try another name or format."
                      action={
                        <ActionButton
                          treatment="compact-form"
                          onClick={() => {
                            setDeckSearch("");
                            setDeckFormat("all");
                          }}
                        >
                          Clear filters
                        </ActionButton>
                      }
                    />
                  </div>
                )}
              </section>
            </main>
          </div>
        </div>
      )}

      {/* MODE 2: FULL COMPONENT LIBRARY */}
      {viewMode === "library" && (
        <div className={s.shell}>
          <header className={s.topBar}>
            <div className={s.titleBlock}>
              <h1 className={s.title}>
                Spellwake Component Library · Obsidian Glass &amp; Sculpted Gold
              </h1>
              <p className={s.subtitle}>
                Desktop-calibrated @spellwake/ui tokens · 3 consolidated fonts
                (Lora, Inter, JetBrains Mono) · Real Scryfall Magic mana
                symbols, real logo, coin, and rank emblems
              </p>
            </div>
          </header>

          <nav className={s.jumpBar} aria-label="Component families">
            {JUMP_SECTIONS.map(([href, label]) => (
              <a key={href} href={href} className={s.jumpLink}>
                {label}
              </a>
            ))}
          </nav>

          {/* 0. TYPOGRAPHY & MATERIAL SYSTEM */}
          <section id="type" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>
                Typography (3 Consolidated Fonts) &amp; Glass System
              </h2>
              <p className={s.familyNote}>
                Lora for display &amp; navigation, Inter for crisp UI
                controls, JetBrains Mono for counts &amp; hotkeys
              </p>
            </div>
            <div className={s.grid3}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>01 · Display Serif (Lora)</h3>
                <p className={s.fontSampleDisplay}>
                  Obsidian Glass &amp; Gold
                </p>
                <p className={s.familyNote}>
                  Page headings, top navigation, deck titles, and dialogs.
                </p>
              </div>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>02 · UI Sans (Inter)</h3>
                <p className={s.fontSampleUi}>
                  Buttons, inputs, menus, filters, and body copy at comfortable
                  desktop density.
                </p>
              </div>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  03 · Numeric Mono (JetBrains Mono)
                </h3>
                <p className={s.fontSampleMono}>
                  20 LIFE · 12,450 GOLD · [Z] UNDO · 1,640 MMR
                </p>
                <p className={s.familyNote}>
                  Tabular numerals, mana counts, verification slots, and
                  keycaps.
                </p>
              </div>
            </div>
          </section>

          {/* 1. BUTTONS & ACTIONS */}
          <section id="buttons" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>Buttons &amp; Actions</h2>
              <p className={s.familyNote}>
                Solid champagne-gold CTA, framed black-and-gold glass CTA,
                smoked obsidian secondary, ghost, danger, and icon controls
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>@spellwake/ui · ActionButton</h3>
                <div className={s.row}>
                  <ActionButton
                    emphasis="primary"
                    icon={<Plus size={19} aria-hidden />}
                    onClick={() => setLastAction("Clicked ActionButton Primary.")}
                  >
                    Create deck
                  </ActionButton>
                  <ActionButton
                    treatment="toolbar"
                    onClick={() => setLastAction("Clicked ActionButton Toolbar.")}
                  >
                    Import list
                  </ActionButton>
                  <ActionButton
                    treatment="header"
                    onClick={() => setLastAction("Clicked ActionButton Header.")}
                  >
                    Header action
                  </ActionButton>
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => setLastAction("Clicked Compact button.")}
                  >
                    Compact
                  </ActionButton>
                  <ActionButton emphasis="primary" pending>
                    Saving
                  </ActionButton>
                  <ActionButton disabled>Disabled</ActionButton>
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>@spellwake/ui · ObsidianButton</h3>
                <div className={s.row}>
                  <ObsidianButton
                    variant="primary"
                    onClick={() => setLastAction("Clicked Solid Gold CTA.")}
                  >
                    Pass turn
                  </ObsidianButton>
                  <ObsidianButton
                    variant="framedGold"
                    onClick={() => setLastAction("Clicked Framed Gold CTA.")}
                  >
                    <Plus size={19} aria-hidden="true" />
                    Create deck
                  </ObsidianButton>
                  <ObsidianButton
                    variant="secondary"
                    onClick={() => setLastAction("Clicked Secondary glass.")}
                  >
                    Secondary
                  </ObsidianButton>
                  <ObsidianButton
                    variant="ghost"
                    onClick={() => setLastAction("Clicked Ghost.")}
                  >
                    Ghost
                  </ObsidianButton>
                  <ObsidianButton
                    variant="danger"
                    onClick={() => setLastAction("Clicked Danger.")}
                  >
                    Concede
                  </ObsidianButton>
                  <ObsidianButton
                    variant="icon"
                    aria-label="Settings"
                    onClick={() => setLastAction("Opened Settings.")}
                  >
                    <Settings size={21} aria-hidden="true" />
                  </ObsidianButton>
                  <ObsidianButton
                    variant="icon"
                    aria-label="Table chat"
                    aria-pressed={chatPressed}
                    unread={!chatPressed}
                    onClick={() => {
                      setChatPressed((v) => !v);
                      setLastAction("Toggled Table chat.");
                    }}
                  >
                    <MessageCircle size={21} aria-hidden="true" />
                  </ObsidianButton>
                  <ObsidianButton
                    variant="icon"
                    aria-label="Messages"
                    unread
                    onClick={() => setLastAction("Opened Messages.")}
                  >
                    <MessageSquare size={21} aria-hidden="true" />
                  </ObsidianButton>
                </div>
              </div>
            </div>
          </section>

          {/* 2. FIELDS, SELECTS & FILTERS */}
          <section id="inputs" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>
                Text Fields, Select Menus &amp; Filters
              </h2>
              <p className={s.familyNote}>
                TextField, SelectMenu, Checkbox, FilterChip, ObsidianInput, and
                ObsidianSelect
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>TextField &amp; ObsidianInput</h3>
                <div className={s.stack}>
                  <TextField
                    type="search"
                    label="Search cards"
                    hideLabel
                    placeholder="Search cards..."
                    value={search}
                    onValueChange={setSearch}
                  />
                  <TextField
                    label="Deck title"
                    value={deckName}
                    onValueChange={setDeckName}
                    hint="Visible when you join an Open Play table."
                  />
                  <TextField
                    label="Import code"
                    value="INVALID-99"
                    onValueChange={() => {}}
                    error="Unrecognized deck list format."
                  />
                  <ObsidianInput
                    leadingIcon={<Search size={19} aria-hidden="true" />}
                    placeholder="Quick filter with shortcut..."
                    shortcut="/"
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                  />
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  SelectMenu, ObsidianSelect, Checkboxes &amp; Chips
                </h3>
                <div className={s.stack}>
                  <div className={s.row}>
                    <div style={{ flex: 1, minWidth: "220px" }}>
                      <SelectMenu
                        label="Format"
                        valuePrefix="Format: "
                        value={format}
                        options={FORMAT_OPTIONS}
                        onValueChange={(next) => {
                          setFormat(next);
                          setLastAction(`SelectMenu chose ${next}.`);
                        }}
                      />
                    </div>
                    <ObsidianSelect
                      prefix="Format:"
                      ariaLabel="Obsidian format selector"
                      value={format}
                      onValueChange={(next) => {
                        setFormat(next);
                        setLastAction(`ObsidianSelect chose ${next}.`);
                      }}
                      options={FORMAT_OPTIONS}
                    />
                  </div>
                  <div className={s.row} style={{ gap: "22px" }}>
                    <Checkbox
                      checked={foilOnly}
                      label="Foil printings only"
                      onCheckedChange={setFoilOnly}
                    />
                    <Checkbox
                      checked={ownedOnly}
                      treatment="outline"
                      label="In collection"
                      onCheckedChange={setOwnedOnly}
                    />
                  </div>
                  <div className={s.row}>
                    {activeChips.map((chip, idx) => (
                      <FilterChip
                        key={chip}
                        label={chip}
                        treatment={
                          idx === 0
                            ? "pill"
                            : idx === 1
                              ? "outlined"
                              : "compact"
                        }
                        onRemove={() => {
                          setActiveChips((cur) =>
                            cur.filter((c) => c !== chip),
                          );
                          setLastAction(`Removed filter chip: ${chip}.`);
                        }}
                      />
                    ))}
                    {activeChips.length < 3 && (
                      <ObsidianButton
                        variant="ghost"
                        size="sm"
                        onClick={() =>
                          setActiveChips(["Instant", "Red", "CMC <= 2"])
                        }
                      >
                        Reset chips
                      </ObsidianButton>
                    )}
                  </div>
                </div>
              </div>
            </div>
          </section>

          {/* 3. PREFERENCES & AMOUNTS */}
          <section id="prefs" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>Preferences &amp; Amounts</h2>
              <p className={s.familyNote}>
                SettingSwitch, RadioGroup (rows &amp; chips), RangeSlider,
                QuantityControl, and real CoinAmount
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  Switches, Radios &amp; Range Slider
                </h3>
                <div className={s.stack}>
                  <div className={s.row} style={{ gap: "24px" }}>
                    <div className={s.row}>
                      <SettingSwitch
                        label="Auto-pass priority"
                        checked={autoPass}
                        onCheckedChange={setAutoPass}
                      />
                      <span>Auto-pass when no plays</span>
                    </div>
                    <div className={s.row}>
                      <SettingSwitch
                        label="Turn chime"
                        checked={soundAlerts}
                        onCheckedChange={setSoundAlerts}
                      />
                      <span>Turn audio chime</span>
                    </div>
                  </div>
                  <RadioGroup
                    label="Priority stops"
                    value={tableVoice}
                    onValueChange={setTableVoice}
                    options={[
                      { value: "priority", label: "Smart priority stops" },
                      { value: "full", label: "Full control every step" },
                    ]}
                  />
                  <RadioGroup
                    label="Quick format"
                    treatment="chips"
                    value={formatChip}
                    onValueChange={setFormatChip}
                    options={[
                      { value: "commander", label: "Commander" },
                      { value: "modern", label: "Modern" },
                      { value: "standard", label: "Standard" },
                    ]}
                  />
                  <RangeSlider
                    label="Master volume"
                    value={masterVolume}
                    min={0}
                    max={100}
                    step={4}
                    showStepButtons
                    onValueChange={setMasterVolume}
                  />
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>QuantityControl &amp; CoinAmount</h3>
                <div className={s.stack}>
                  <div className={s.row} style={{ gap: "20px" }}>
                    <QuantityControl
                      label="Deck copies"
                      value={cardQty}
                      canDecrease={cardQty > 0}
                      canIncrease={cardQty < 4}
                      onDecrease={() => setCardQty((n) => Math.max(0, n - 1))}
                      onIncrease={() => setCardQty((n) => Math.min(4, n + 1))}
                    />
                    <QuantityControl
                      label="Joined copies"
                      treatment="joined"
                      value={cardQty}
                      canDecrease={cardQty > 0}
                      canIncrease={cardQty < 4}
                      onDecrease={() => setCardQty((n) => Math.max(0, n - 1))}
                      onIncrease={() => setCardQty((n) => Math.min(4, n + 1))}
                    />
                    <QuantityControl
                      label="Pill copies"
                      treatment="pill"
                      value={cardQty}
                      canDecrease={cardQty > 0}
                      canIncrease={cardQty < 4}
                      onDecrease={() => setCardQty((n) => Math.max(0, n - 1))}
                      onIncrease={() => setCardQty((n) => Math.min(4, n + 1))}
                    />
                  </div>
                  <div
                    className={s.row}
                    style={{ gap: "28px", paddingTop: "10px" }}
                  >
                    <CoinAmount amount={12450} iconSrc={asset("coin.svg")} />
                    <CoinAmount amount={340} iconSrc={asset("coin.svg")} />
                    <CoinAmount amount={null} iconSrc={asset("coin.svg")} />
                  </div>
                </div>
              </div>
            </div>
          </section>

          {/* 4. NAVIGATION, IDENTITY & RANK */}
          <section id="nav" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>
                Navigation, Player Identity &amp; Rank
              </h2>
              <p className={s.familyNote}>
                SectionNavigation (fixed gold bar &amp; diamond), PanelTabs,
                PlayerAvatar, PlayerIdentity, RankIdentity (real rank emblem),
                and RankProgress
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  SectionNavigation &amp; PanelTabs
                </h3>
                <div
                  className={s.row}
                  style={{ alignItems: "flex-start", gap: "22px" }}
                >
                  <div style={{ width: "228px", flexShrink: 0 }}>
                    <SectionNavigation
                      label="Collection sections"
                      currentHref={navHref}
                      onNavigate={(event, link) => {
                        event.preventDefault();
                        setNavHref(link.href);
                        setLastAction(`Navigated to ${link.label}.`);
                      }}
                      links={[
                        { href: "#decks", label: "Decks", icon: <DecksIcon /> },
                        { href: "#cards", label: "Cards", icon: <CardsIcon /> },
                        { href: "#packs", label: "Packs", icon: <PacksIcon /> },
                        {
                          href: "#listings",
                          label: "Listings",
                          icon: <ListingsIcon />,
                        },
                      ]}
                    />
                  </div>
                  <div
                    className={s.stack}
                    style={{ flex: 1, minWidth: "240px" }}
                  >
                    <PanelTabs
                      label="Collection filter tabs"
                      value={tabUnderline}
                      onValueChange={setTabUnderline}
                      tabs={[
                        {
                          value: "all",
                          label: "All decks",
                          content: (
                            <p className={s.familyNote}>
                              12 decks across Commander, Modern, and Standard.
                            </p>
                          ),
                        },
                        {
                          value: "commander",
                          label: "Commander",
                          content: (
                            <p className={s.familyNote}>
                              5 Commander decks ready for 4-6 seat tables.
                            </p>
                          ),
                        },
                        {
                          value: "modern",
                          label: "Modern",
                          content: (
                            <p className={s.familyNote}>
                              4 Modern lists verified legal.
                            </p>
                          ),
                        },
                      ]}
                    />
                    <PanelTabs
                      label="View mode"
                      treatment="segmented"
                      value={tabSegmented}
                      onValueChange={setTabSegmented}
                      tabs={[
                        { value: "grid", label: "Grid", content: null },
                        { value: "list", label: "List", content: null },
                        { value: "curve", label: "Curve", content: null },
                      ]}
                    />
                  </div>
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  PlayerAvatar, PlayerIdentity &amp; Rank
                </h3>
                <div className={s.stack}>
                  <PlayerIdentity
                    name="Elena Vance"
                    detail="Online · Commander table"
                    presentation="request"
                    portrait={
                      <PlayerAvatar diameter={48} ring="gold">
                        <span className={s.avatarGlyph}>EV</span>
                      </PlayerAvatar>
                    }
                    onActivate={() => setLastAction("Selected Elena Vance.")}
                  />
                  <RankIdentity
                    tier="Gold II"
                    ratingLabel="1,640 MMR"
                    presentation="season"
                    emblemSrc={asset("ranks/gold.svg")}
                  />
                  <RankProgress
                    rating={1640}
                    lowerBound={1500}
                    nextBound={1750}
                    label="110 MMR to Gold I"
                  />
                </div>
              </div>
            </div>
          </section>

          {/* 5. OVERLAYS & FEEDBACK */}
          <section id="overlays" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>Overlays, Menus &amp; Feedback</h2>
              <p className={s.familyNote}>
                ActionMenu, Tooltip, Dialog, ConfirmationDialog,
                ObsidianPopoverCard, FeedbackMessages, EmptyState, and
                LoadingState
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  ActionMenu, Tooltip, Dialogs &amp; Popover Card
                </h3>
                <div className={s.row}>
                  <ActionMenu
                    label="Deck options"
                    trigger={
                      <ActionButton
                        icon={<MoreHorizontal size={19} aria-hidden />}
                      >
                        Deck menu <ChevronDown size={17} aria-hidden />
                      </ActionButton>
                    }
                    commands={[
                      {
                        id: "duplicate",
                        label: "Duplicate deck",
                        detail: "Copy list & sideboard",
                      },
                      { id: "export", label: "Export text list" },
                      {
                        id: "delete",
                        label: "Delete deck",
                        danger: true,
                        dividerBefore: true,
                        leading: <Trash2 size={17} aria-hidden />,
                      },
                    ]}
                    onCommand={(id) => setLastAction(`ActionMenu ran: ${id}.`)}
                  />
                  <Tooltip text="Opens a frosted obsidian Dialog over the viewport">
                    Hover for Tooltip
                  </Tooltip>
                  <ActionButton
                    emphasis="primary"
                    onClick={() => setDialogOpen(true)}
                  >
                    Open Dialog
                  </ActionButton>
                  <ActionButton onClick={() => setConfirmOpen(true)}>
                    Open Confirmation
                  </ActionButton>
                </div>
                <ObsidianPopoverCard
                  title="Concede match?"
                  body="You leave the current game immediately. Your opponents continue playing."
                  actions={
                    <>
                      <ObsidianButton
                        variant="secondary"
                        size="sm"
                        onClick={() =>
                          setLastAction("Cancelled popover action.")
                        }
                      >
                        Cancel
                      </ObsidianButton>
                      <ObsidianButton
                        variant="danger"
                        size="sm"
                        onClick={() =>
                          setLastAction("Confirmed popover concede.")
                        }
                      >
                        Concede
                      </ObsidianButton>
                    </>
                  }
                />
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  FeedbackMessages, EmptyState &amp; Loading Shapes
                </h3>
                <div className={s.stack}>
                  <FeedbackMessages
                    label="Notices"
                    presentation="inline"
                    items={feedbackItems.map((item) => ({
                      ...item,
                      onDismiss: () =>
                        setFeedbackItems((cur) =>
                          cur.filter((entry) => entry.id !== item.id),
                        ),
                    }))}
                  />
                  <EmptyState
                    treatment="panel"
                    title="No matching decks"
                    description="Clear a format filter or create a new deck to begin."
                    action={
                      <ActionButton
                        emphasis="primary"
                        onClick={() => setLastAction("Clicked EmptyState CTA.")}
                      >
                        Create deck
                      </ActionButton>
                    }
                  />
                  <LoadingState label="Loading deck preview">
                    <div className={s.row}>
                      <LoadingShape shape="portrait" width={46} height={46} />
                      <div className={s.stack} style={{ gap: "8px", flex: 1 }}>
                        <LoadingShape width="55%" height={18} tone="bright" />
                        <LoadingShape width="82%" height={15} />
                      </div>
                    </div>
                  </LoadingState>
                </div>
              </div>
            </div>
          </section>

          {/* 6. GAME-NATIVE MATCH HUD & REAL SCRYFALL FLOATING MANA */}
          <section id="match" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>
                Game-Native Match HUD &amp; Floating Mana (Scryfall Symbols)
              </h2>
              <p className={s.familyNote}>
                Real Scryfall Magic mana symbols inside obsidian glass-bezel
                orbs + Undo (Z), SeatRail, TurnPhaseDock, BorderlessZoneFan, and
                Hand Hover
              </p>
            </div>

            <div className={s.glassPanel}>
              <div className={s.row} style={{ justifyContent: "space-between" }}>
                <h3 className={s.subLabel}>Match Seat Rail</h3>
                <ObsidianButton
                  variant="secondary"
                  size="sm"
                  onClick={() => setTargetingSeats((cur) => !cur)}
                >
                  <Sparkles size={17} aria-hidden="true" />
                  {targetingSeats
                    ? "Exit targeting preview"
                    : "Preview targeting"}
                </ObsidianButton>
              </div>
              <SeatRail>
                {SEATS.map((seat) => (
                  <SeatPill
                    key={seat.id}
                    name={seat.name}
                    life={seat.life}
                    activeTurn={seat.active}
                    viewing={viewingSeat === seat.id && !seat.active}
                    targetable={targetingSeats}
                    onActivate={() => {
                      setViewingSeat(seat.id);
                      setLastAction(
                        targetingSeats
                          ? `Targeted ${seat.name}.`
                          : `Viewing ${seat.name}'s board.`,
                      );
                    }}
                  />
                ))}
              </SeatRail>
            </div>

            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  Floating Mana Pool · Real Scryfall Symbols &amp; Undo Tap (Z)
                </h3>
                <div className={s.row} style={{ minHeight: "74px" }}>
                  <FloatingManaPool
                    mana={manaCounts}
                    canUndo={manaTapHistory.length > 0}
                    onUndo={undoMana}
                    bindHotkey
                  />
                  {manaTapHistory.length === 0 && (
                    <span className={s.familyNote}>
                      No floating mana. Tap a symbol below to float mana.
                    </span>
                  )}
                </div>
                <div className={s.row}>
                  {(["W", "U", "B", "R", "G", "C"] as const).map((code) => {
                    const src = manaSymbolDataUrl(`{${code}}`);
                    return (
                      <ObsidianButton
                        key={code}
                        variant="secondary"
                        size="sm"
                        onClick={() => tapMana(code)}
                      >
                        {src && (
                          <img
                            src={src}
                            alt=""
                            aria-hidden="true"
                            style={{ width: "20px", height: "20px" }}
                          />
                        )}
                        +{code}
                      </ObsidianButton>
                    );
                  })}
                </div>

                <h3 className={s.subLabel} style={{ marginTop: "10px" }}>
                  Hand Hover Playground (hover cards)
                </h3>
                <div className={s.handPlayground}>
                  {SAMPLE_CARDS.map((card, index) => {
                    const offset = index - (SAMPLE_CARDS.length - 1) / 2;
                    const hovered = hoveredHand === card.id;
                    const restRot = offset * 4.5;
                    const restY = Math.abs(offset) * Math.abs(offset) * 5;
                    return (
                      <button
                        key={card.id}
                        type="button"
                        className={s.handCard}
                        data-playable={card.playable || undefined}
                        data-hovered={hovered || undefined}
                        aria-label={card.name}
                        style={{
                          zIndex: hovered ? 30 : 10 + index,
                          transform: hovered
                            ? "translate3d(0, -36px, 0) rotate(0deg) scale(1.16)"
                            : `translate3d(0, ${restY}px, 0) rotate(${restRot}deg) scale(1)`,
                        }}
                        onPointerEnter={() => setHoveredHand(card.id)}
                        onPointerLeave={() =>
                          setHoveredHand((cur) =>
                            cur === card.id ? null : cur,
                          )
                        }
                        onClick={() =>
                          setLastAction(`Left-clicked ${card.name} (cast).`)
                        }
                        onContextMenu={(event) => {
                          event.preventDefault();
                          setLastAction(
                            `Right-clicked ${card.name} (inspect).`,
                          );
                        }}
                      >
                        <img
                          src={card.artUrl}
                          alt={card.name}
                          className={s.handCardImg}
                        />
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  TurnPhaseDock &amp; TurnPhaseDisplay + MatchActions
                </h3>
                <div className={s.stack}>
                  <TurnPhaseDock
                    turnLabel="Your turn · T5"
                    phase={currentPhase.id}
                    phaseLabel={currentPhase.label}
                    stops={stops}
                    onToggleStop={(id) => {
                      setStops((cur) => {
                        const next = new Set(cur);
                        if (next.has(id)) next.delete(id);
                        else next.add(id);
                        return next;
                      });
                      setLastAction(`Toggled phase stop on ${id}.`);
                    }}
                    primaryAction={{
                      label: "Next",
                      onActivate: () => {
                        const nextIdx = (phaseIndex + 1) % PHASE_ORDER.length;
                        setPhaseIndex(nextIdx);
                        setLastAction(
                          `Advanced phase to ${PHASE_ORDER[nextIdx]!.label}.`,
                        );
                      },
                    }}
                  />
                  <div className={s.row} style={{ alignItems: "flex-start" }}>
                    <TurnPhaseDisplay
                      turnLabel="Your turn"
                      phase={currentPhase.legacyId}
                      phaseLabel={currentPhase.label}
                    />
                    <div style={{ flex: 1, minWidth: "240px" }}>
                      <MatchActions
                        primary={{
                          label: "Pass turn",
                          onActivate: () => setLastAction("Passed turn."),
                        }}
                        secondary={{
                          label: "Hold priority",
                          onActivate: () => setLastAction("Held priority."),
                        }}
                      />
                    </div>
                  </div>
                </div>

                <div
                  className={s.row}
                  style={{ justifyContent: "space-between", marginTop: "10px" }}
                >
                  <h3 className={s.subLabel}>
                    Borderless Zone Viewer (No modal box, no [X])
                  </h3>
                  <ObsidianButton
                    variant="secondary"
                    size="sm"
                    onClick={() => setZoneOverlayOpen(true)}
                  >
                    Open full-screen overlay
                  </ObsidianButton>
                </div>
                <BorderlessZoneFan
                  presentation="inline"
                  caption="Library · 44"
                  cards={SAMPLE_CARDS}
                  onSelectCard={(card) =>
                    setLastAction(`Selected ${card.name} from Library fan.`)
                  }
                />
              </div>
            </div>
          </section>

          {/* 7. SOCIAL, ACCOUNT, MARKET & TRADE */}
          <section id="social" className={s.family}>
            <div className={s.familyHeader}>
              <h2 className={s.familyTitle}>
                Social, Account, Market &amp; Trade
              </h2>
              <p className={s.familyNote}>
                ChatMessage, ChatComposer, AttentionBadge, ListingRow,
                TradeReadinessBadge, TradeStatusLine, TradeClosedNotice, and
                EmailCodeEntry
              </p>
            </div>
            <div className={s.grid2}>
              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>
                  Conversation &amp; Attention Badges
                </h3>
                <div className={s.stack}>
                  <div className={s.row}>
                    <AttentionBadge count={3} />
                    <AttentionBadge unread />
                    <ChatMessage
                      surface="table"
                      author="Alex"
                      body="In response, I tap two Islands."
                    />
                  </div>
                  <ChatMessage
                    surface="direct"
                    outgoing={false}
                    author="Morgan"
                    body="Want to test your Izzet list against Azorius Control?"
                    timestamp="9:42 PM"
                    avatar={
                      <PlayerAvatar diameter={38} ring="subtle">
                        <span className={s.avatarGlyph}>M</span>
                      </PlayerAvatar>
                    }
                  />
                  <ChatMessage
                    surface="direct"
                    outgoing={true}
                    author="You"
                    body="Absolutely, opening a seat right now."
                    timestamp="9:43 PM"
                  />
                  <ChatComposer
                    mode="editable"
                    surface="table"
                    placeholder="Send a message to the table..."
                    value={chatDraft}
                    maxCharacters={240}
                    onChange={setChatDraft}
                    onSend={(draft) => {
                      setLastAction(`Sent chat: "${draft}".`);
                      setChatDraft("");
                    }}
                  />
                </div>
              </div>

              <div className={s.glassPanel}>
                <h3 className={s.subLabel}>Market, Trade &amp; Account</h3>
                <div className={s.stack}>
                  <ListingRow
                    item={{
                      kind: "card",
                      name: "Lightning Bolt",
                      setCode: "2X2",
                      finish: "Borderless Foil",
                      quantity: 1,
                      artwork: (
                        <img
                          src={SAMPLE_CARDS[0]!.artUrl}
                          alt="Lightning Bolt"
                        />
                      ),
                    }}
                    seller="Elena Vance"
                    price={{ amount: 420, iconSrc: asset("coin.svg") }}
                    selected={selectedListing}
                    onSelect={() => setSelectedListing((v) => !v)}
                  />
                  <div className={s.row}>
                    <TradeReadinessBadge status="editing" />
                    <TradeReadinessBadge status="ready" />
                    <TradeReadinessBadge status="confirmed" />
                  </div>
                  <TradeStatusLine status="awaitingConfirmation" />
                  <TradeClosedNotice
                    reason="canceled"
                    onBack={() => setLastAction("Returned from Trade notice.")}
                  />
                  <div style={{ maxWidth: "420px" }}>
                    <EmailCodeEntry
                      value={emailCode}
                      onChange={setEmailCode}
                      onVerify={(code) =>
                        setLastAction(`Verified code ${code}.`)
                      }
                      onResend={() => setLastAction("Resent verification code.")}
                      resendIn={0}
                      visibleLabel
                    />
                  </div>
                </div>
              </div>
            </div>
          </section>
        </div>
      )}

      {/* MODE 3: APPROVED NOVEMBER 2026 REFERENCES */}
      {viewMode === "refs" && (
        <div className={s.shell}>
          <header className={s.topBar}>
            <div className={s.titleBlock}>
              <h1 className={s.title}>
                Approved November 2026 Glassmorphic Reference Screens
              </h1>
              <p className={s.subtitle}>
                Click any reference to inspect full-size · Switch back to Live
                Collection Screen to compare directly against our live 3D
                DeckBox construction
              </p>
            </div>
          </header>
          <div className={s.grid3}>
            {APPROVED_REFS.map((ref) => (
              <button
                key={ref.id}
                type="button"
                className={s.refCard}
                onClick={() => setZoomedRef(ref)}
              >
                <div className={s.refImgWrap}>
                  <img src={ref.src} alt={ref.name} className={s.refImg} />
                </div>
                <div className={s.refMeta}>
                  <span className={s.refName}>{ref.name}</span>
                  <span className={s.refTag}>{ref.tag}</span>
                </div>
              </button>
            ))}
          </div>
        </div>
      )}

      {/* LIVE MODAL SPECIMENS */}
      <Dialog
        open={dialogOpen}
        title="Create new deck"
        subtitle="Obsidian Glass modal dialog with frosted backdrop blur"
        onClose={() => setDialogOpen(false)}
        actions={
          <>
            <ActionButton onClick={() => setDialogOpen(false)}>
              Cancel
            </ActionButton>
            <ActionButton
              emphasis="primary"
              onClick={() => {
                setLastAction(`Created deck "${deckName}".`);
                setDialogOpen(false);
              }}
            >
              Create deck
            </ActionButton>
          </>
        }
      >
        <div className={s.stack}>
          <TextField
            label="Deck name"
            value={deckName}
            onValueChange={setDeckName}
          />
          <div className={s.row}>
            <Shield size={19} aria-hidden />
            <Swords size={19} aria-hidden />
            <span>Syncs immediately across Open Play tables.</span>
          </div>
        </div>
      </Dialog>

      <ConfirmationDialog
        open={confirmOpen}
        appearance="match"
        title="Leave match?"
        description="Your seat will be conceded and opponents will continue without you."
        cancelLabel="Stay"
        confirmLabel="Concede"
        tone="danger"
        onCancel={() => setConfirmOpen(false)}
        onConfirm={() => {
          setLastAction("Confirmed Leave match.");
          setConfirmOpen(false);
        }}
      />

      <BorderlessZoneFan
        presentation="overlay"
        open={zoneOverlayOpen}
        caption="Library · 44"
        cards={SAMPLE_CARDS}
        onSelectCard={(card) => {
          setLastAction(`Selected ${card.name} from full-screen Library fan.`);
          setZoneOverlayOpen(false);
        }}
        onClose={() => setZoneOverlayOpen(false)}
      />

      {zoomedRef && (
        <div
          className={s.lightbox}
          role="dialog"
          aria-modal="true"
          aria-label={zoomedRef.name}
          onClick={() => setZoomedRef(null)}
        >
          <div
            className={s.lightboxCard}
            onClick={(event) => event.stopPropagation()}
          >
            <img
              src={zoomedRef.src}
              alt={zoomedRef.name}
              className={s.lightboxImg}
            />
            <div className={s.refMeta}>
              <span className={s.refName}>
                {zoomedRef.name} · {zoomedRef.tag}
              </span>
              <ObsidianButton
                variant="secondary"
                size="sm"
                onClick={() => setZoomedRef(null)}
              >
                Close
              </ObsidianButton>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
