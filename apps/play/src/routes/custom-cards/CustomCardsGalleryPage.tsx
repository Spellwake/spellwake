import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useReducer,
  useState,
  type ReactElement,
} from "react";
import { useNavigate } from "react-router-dom";
import { useAtom } from "jotai";
import {
  parseAsArrayOf,
  parseAsBoolean,
  parseAsInteger,
  parseAsString,
  parseAsStringLiteral,
  useQueryStates,
} from "nuqs";
import {
  Copy,
  MoreVertical,
  Play,
  Plus,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  EmptyState,
  FilterChip,
  FiltersButton,
  SelectMenu,
  SplitStageBackdrop,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  PLAYTESTABLE_CUSTOM_CARD_LAYOUTS,
  type CustomCardCompileResult,
  type CustomCardFileV1,
} from "@spellwake/application-contracts";
import { exportPrintingPng } from "../../custom-cards/export-printing";
import {
  InspectorArtStage,
  InspectorStage,
  stageStyles,
} from "../../components/stage";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { SetBadge } from "../../components/SetBadge";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import { TreatmentTagList } from "../../components/TreatmentTagList";
import { shell } from "../../components/stage-dialog.css";
import {
  activeFilterCount,
  CARD_COLORS,
  COLOR_NAMES,
  NEUTRAL_QUERY,
  RARITIES,
  RARITY_NAMES,
  SORTS,
  type CardQuery,
  type Rarity,
} from "../../collection/card-sources";
import {
  parseBorderColor,
  parseTreatmentTags,
} from "../../cosmetics/card-foils";
import { normalizeCustomSetCode } from "../../custom-cards/card-printing";
import { embedMetadataInPng } from "../../custom-cards/codec";
import {
  extractUsedPluginRulesForFaces,
  mergeSetRulesPlugins,
  pruneOrphanedPluginRules,
} from "../../custom-cards/set-plugin-utils";
import type { VaultCard } from "../../custom-cards/studio-draft";
import {
  acquireCustomArtUrl,
  releaseCustomArtUrl,
  useAuthenticatedCustomArt,
} from "../../data/custom-art-cache";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { CardFace } from "../cards/CardFace";
import { CardFilters } from "../cards/CardFilters";
import { CardPrintingsList } from "../cards/CardInspector";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { FilterPanel } from "../cards/FilterPanel";
import * as cardsCss from "../cards/cards.css";
import {
  cardHasHoverFoilStage,
  clearElementTilt,
  unifiedTileTilt,
} from "../cards/card-tilt";
import {
  ImportCardModal,
  type ImportedStudioCardPayload,
} from "./ImportCardModal";
import {
  DEFAULT_CUSTOM_SET,
  buildCustomCardFrameInput,
  clonePrintingsForDuplication,
  createDefaultPrintingFromRevision,
  customCardArtPath,
  customCardPrintingsAtom,
  customSetIconDataUrl,
  customSetsAtom,
  hasActiveSetRulesPlugin,
  deleteBakedCardsForCard,
  hydrateImportedPrintingAndSet,
  isFlippableTwoFaceLayout,
  resolvePrintingFaceAccent,
  useBakedCustomCardState,
  type CustomCardPrinting,
  type CustomSet,
} from "./custom-sets-store";
import {
  deriveManaValueFromCost,
  vaultCardToDraftFaces,
  type CustomCardsStudioSource,
} from "./custom-cards-types";
import * as s from "./custom-cards.css";

const CUSTOM_SORTS = SORTS.filter(
  ({ key }) => key !== "owned-desc" && key !== "owned-asc",
);

const queryParsers = {
  q: parseAsString.withDefault(""),
  sort: parseAsStringLiteral(CUSTOM_SORTS.map(({ key }) => key)).withDefault(
    "name-asc",
  ),
  set: parseAsArrayOf(parseAsString).withDefault([]),
  color: parseAsArrayOf(parseAsStringLiteral(CARD_COLORS)).withDefault([]),
  identity: parseAsBoolean.withDefault(false),
  colorless: parseAsBoolean.withDefault(false),
  type: parseAsArrayOf(parseAsString).withDefault([]),
  rarity: parseAsArrayOf(parseAsStringLiteral(RARITIES)).withDefault([]),
  mvmin: parseAsInteger,
  mvmax: parseAsInteger,
  playability: parseAsStringLiteral([
    "all",
    "playable",
    "unplayable",
  ] as const).withDefault("all"),
  card: parseAsString,
  printing: parseAsString,
};

const CustomGalleryTile = memo(function CustomGalleryTile({
  card,
  printing,
  customSet,
  apiOrigin,
  bearer,
  selected,
  isCompact,
  eager = false,
  onSelectCard,
  onOpenCard,
}: {
  card: VaultCard;
  printing: CustomCardPrinting;
  customSet: CustomSet | null;
  apiOrigin: string;
  bearer: string | null;
  selected: boolean;
  isCompact: boolean;
  eager?: boolean;
  onSelectCard: (cardId: string) => void;
  onOpenCard: (cardId: string) => void;
}): ReactElement {
  const tileRef = useRef<HTMLLIElement | null>(null);
  const tileFaceRef = useRef<HTMLSpanElement | null>(null);
  const [nearViewport, setNearViewport] = useState(
    () => eager || typeof IntersectionObserver === "undefined",
  );
  const isFoilCard = cardHasHoverFoilStage({ finish: printing.finish });

  useLayoutEffect(() => {
    if (isFoilCard) clearElementTilt(tileFaceRef.current);
  }, [isFoilCard]);

  useEffect(() => {
    if (nearViewport) return;
    const node = tileRef.current;
    if (!node || typeof IntersectionObserver === "undefined") {
      setNearViewport(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNearViewport(true);
          observer.disconnect();
        }
      },
      { rootMargin: "160px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [nearViewport]);

  const baked = useBakedCustomCardState({
    card,
    printing,
    customSet,
    faceIndex: 0,
    apiOrigin,
    bearer,
    enabled: nearViewport,
  });

  return (
    <li ref={tileRef}>
      <button
        type="button"
        className={cardsCss.tile}
        data-card={card.id}
        {...(isCompact ? {} : { "aria-pressed": selected })}
        aria-label={card.currentRevision.name}
        onClick={() => onSelectCard(card.id)}
        onDoubleClick={() => onOpenCard(card.id)}
        {...unifiedTileTilt(tileFaceRef, { scale: 1.035, isFoilCard })}
      >
        <span ref={tileFaceRef} className={cardsCss.tileFace}>
          <CardFace
            url={baked.url}
            name={card.currentRevision.name}
            finish={printing.finish}
            setCode={customSet?.code ?? null}
            layout={card.currentRevision.layout}
            collectorNumber={printing.collectorNumber}
            borderColor={parseBorderColor(printing.borderColor)}
            pending={baked.isPending}
          />
          {!card.currentRevision.stage2Playable && (
            <span className={s.tilePlayabilityTag} aria-hidden="true">
              Not playable
            </span>
          )}
        </span>
        <span className={cardsCss.caption} aria-hidden="true">
          <span className={cardsCss.name}>{card.currentRevision.name}</span>
        </span>
      </button>
    </li>
  );
});

/** What the rules engine last said about a card, in the words every surface uses. */
function isCardPlayable(
  card: VaultCard,
  report: CustomCardCompileResult | null,
  isCompiling: boolean,
): boolean {
  // A report still in flight belongs to the previous card, so the saved one holds.
  return report && !isCompiling
    ? report.stage2Playable
    : card.currentRevision.stage2Playable;
}

const borderTag = (borderColor: string | null | undefined): string | null => {
  if (!borderColor || borderColor === "black") return null;
  const label = `${borderColor.charAt(0).toUpperCase()}${borderColor.slice(1)}`;
  return borderColor === "borderless" ? label : `${label} Border`;
};

function CustomCardInspector({
  card,
  printings,
  activePrinting,
  customSets,
  apiOrigin,
  bearer,
  compileReport,
  isCompiling,
  isPlaytesting = false,
  inDialog = false,
  onChoosePrinting,
  onPlaytest,
  onEdit,
  onDuplicate,
  onExport,
  onDelete,
}: {
  card: VaultCard;
  printings: readonly CustomCardPrinting[];
  activePrinting: CustomCardPrinting;
  customSets: readonly CustomSet[];
  apiOrigin: string;
  bearer: string | null;
  compileReport: CustomCardCompileResult | null;
  isCompiling: boolean;
  isPlaytesting?: boolean;
  inDialog?: boolean;
  onChoosePrinting: (printing: CustomCardPrinting) => void;
  onPlaytest: () => void;
  onEdit: () => void;
  onDuplicate: () => void;
  onExport: () => void;
  onDelete: () => void;
}): ReactElement {
  const currentFlipKey = `${card.id}:${activePrinting.id}`;
  const [flippedKey, setFlippedKey] = useState<string | null>(null);
  const isBack = flippedKey === currentFlipKey;

  const canFlip =
    card.currentRevision.faces.length > 1 &&
    isFlippableTwoFaceLayout(card.currentRevision.layout);
  const activeSet =
    customSets.find((entry) => entry.id === activePrinting.setId) ?? null;

  const activeFaceIndex: 0 | 1 = isBack && canFlip ? 1 : 0;
  const bakedFront = useBakedCustomCardState({
    card,
    printing: activePrinting,
    customSet: activeSet,
    faceIndex: 0,
    apiOrigin,
    bearer,
  });
  const bakedBack = useBakedCustomCardState({
    card,
    printing: activePrinting,
    customSet: activeSet,
    faceIndex: 1,
    apiOrigin,
    bearer,
    enabled: canFlip,
  });
  const serverFrontArtUrl = useAuthenticatedCustomArt(
    apiOrigin,
    customCardArtPath(card, 0),
    bearer,
  );

  const playable = isCardPlayable(card, compileReport, isCompiling);
  const showPlaytest = PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has(
    card.currentRevision.layout,
  );
  const canPlaytest = !isCompiling && playable && showPlaytest;
  const combinedTypeLine = card.currentRevision.faces
    .map((f) => f.typeLine ?? "")
    .filter(Boolean)
    .join(" // ");

  return (
    <div className={cardsCss.split} data-in-dialog={inDialog || undefined}>
      <SplitStageBackdrop
        artUrl={activePrinting.artDataUrls[0] || serverFrontArtUrl}
      />
      <span className={cardsCss.showcaseGlow} aria-hidden="true" />
      <div className={cardsCss.showcase}>
        <InspectorArtStage>
          <CardPreviewStage
            url={bakedFront.url}
            backUrl={canFlip ? bakedBack.url : null}
            name={card.currentRevision.name}
            backName={
              canFlip ? (card.currentRevision.faces[1]?.name ?? null) : null
            }
            finish={activePrinting.finish}
            setCode={activeSet?.code ?? null}
            layout={card.currentRevision.layout}
            typeLine={combinedTypeLine}
            collectorNumber={activePrinting.collectorNumber}
            borderColor={parseBorderColor(activePrinting.borderColor)}
            pending={
              activeFaceIndex === 1 ? bakedBack.isPending : bakedFront.isPending
            }
            flipped={canFlip && isBack}
            onFlippedChange={
              canFlip
                ? (next) => setFlippedKey(next ? currentFlipKey : null)
                : undefined
            }
            showControls
            size={inDialog ? "dialog" : "default"}
          />
        </InspectorArtStage>
        {!inDialog && (
          <div className={cardsCss.identity}>
            <h2 className={cardsCss.title}>{card.currentRevision.name}</h2>
            <p
              className={`${cardsCss.identityMeta} ${s.playability}`}
              data-state={playable ? "playable" : "blocked"}
            >
              <span className={s.playabilityDot} aria-hidden="true" />
              {playable ? "Playable" : "Not playable"}
            </p>
          </div>
        )}
      </div>
      <div className={cardsCss.details}>
        <CardPrintingsList
          headingId={`custom-printings-${card.id}`}
          selectedId={activePrinting.id}
          items={printings.map((p) => {
            const pSet =
              customSets.find((entry) => entry.id === p.setId) ?? null;
            const setCode = pSet ? pSet.code.toUpperCase() : p.label || "CST";
            const setIconUrl = pSet ? customSetIconDataUrl(pSet) : null;
            const numPart = p.collectorNumber?.trim() || null;
            const border = borderTag(p.borderColor);
            const tags = [
              ...parseTreatmentTags(p.finish),
              ...(border ? [border] : []),
            ];
            return {
              id: p.id,
              primaryLabel: (
                <span className={cardsCss.rowPrimary}>
                  <SetBadge
                    setCode={setCode}
                    setName={pSet?.name ?? setCode}
                    iconUrl={setIconUrl}
                    variant="icon"
                    size="md"
                  />
                  {numPart && (
                    <>
                      {setCode && <span aria-hidden="true">·</span>}
                      <span>{numPart}</span>
                    </>
                  )}
                </span>
              ),
              secondaryLabel:
                tags.length > 0 ? <TreatmentTagList tags={tags} /> : null,
              thumbUrl: p.artDataUrls[0] || serverFrontArtUrl,
            };
          })}
          onSelect={(id) => {
            const found = printings.find((p) => p.id === id);
            if (found) onChoosePrinting(found);
          }}
        />

        <div className={s.inspectorActions}>
          <ActionButton
            treatment="compact-form"
            emphasis="primary"
            className={s.primaryActionGrow}
            onClick={onEdit}
          >
            Edit card
          </ActionButton>
          {showPlaytest && (
            <ActionButton
              treatment="compact-form"
              icon={<Play />}
              className={s.primaryActionGrow}
              pending={isPlaytesting}
              pendingPlacement="center"
              disabled={!canPlaytest || isPlaytesting}
              onClick={onPlaytest}
            >
              Test card
            </ActionButton>
          )}
          <ActionMenu
            label="Custom card actions"
            commands={[
              { id: "duplicate", label: "Duplicate", leading: <Copy /> },
              { id: "export", label: "Export", leading: <Upload /> },
              {
                id: "delete",
                label: "Delete",
                leading: <Trash2 />,
                danger: true,
                dividerBefore: true,
              },
            ]}
            onCommand={(id) => {
              if (id === "duplicate") onDuplicate();
              else if (id === "export") onExport();
              else if (id === "delete") onDelete();
            }}
            trigger={
              <ActionButton
                treatment="compact-form"
                aria-label="More card actions"
                icon={<MoreVertical />}
              />
            }
          />
        </div>
      </div>
    </div>
  );
}

/**
 * Custom Cards Gallery: mirrors Collection -> Cards (`CardsPage.tsx`) in layout,
 * spacing, tokens, 3D right-hand `InspectorStage`, and shared `FilterPanel` +
 * `CardFilters`, tailored to custom cards, custom sets, printings, and live
 * rules-engine verification.
 */
export function CustomCardsGalleryPage({
  source,
}: {
  source: CustomCardsStudioSource;
}): ReactElement {
  const navigate = useNavigate();
  const [params, setParams] = useQueryStates(queryParsers);
  const isCompact = useShellLayout() === "compact";
  const [filterKey, resetDrafts] = useReducer((key: number) => key + 1, 0);
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [isPlaytesting, setIsPlaytesting] = useState(false);

  const [customSets, setCustomSets] = useAtom(customSetsAtom);
  const [printingsMap, setPrintingsMap] = useAtom(customCardPrintingsAtom);

  const scrollRegion = useRef<HTMLDivElement>(null);
  const filtersButton = useRef<HTMLButtonElement>(null);

  const query: CardQuery = {
    search: params.q,
    sort: params.sort,
    format: null,
    sets: params.set,
    colorMode: params.identity ? "identity" : "color",
    colors: params.color,
    colorless: params.colorless,
    types: params.type,
    rarities: params.rarity,
    manaMin: params.mvmin,
    manaMax: params.mvmax,
    finish: "any",
    includeUniversesBeyond: true,
  };
  const queryKey = JSON.stringify(query);
  const deferredQueryKey = useDeferredValue(queryKey);
  useScrollTopOnChange(scrollRegion, queryKey);

  const activeCards = useMemo(
    () => source.cards.filter((card) => !card.archivedAt),
    [source.cards],
  );

  const defaultPrintingsByCard = useMemo(() => {
    const map = new Map<string, CustomCardPrinting[]>();
    for (const card of activeCards) {
      if (printingsMap[card.id]?.length) continue;
      map.set(card.id, [
        createDefaultPrintingFromRevision({
          cardId: card.id,
          primaryPrinting: card.currentRevision.primaryPrinting,
          visualFrameAccents: card.currentRevision.visualFrameAccents,
          flavorTexts: card.currentRevision.flavorTexts,
          artist: card.currentRevision.art[0]?.artist ?? "",
        }),
      ]);
    }
    return map;
  }, [activeCards, printingsMap]);

  const getCardPrintings = useCallback(
    (card: VaultCard): CustomCardPrinting[] => {
      const stored = printingsMap[card.id];
      if (stored && stored.length > 0) return stored;
      const memoized = defaultPrintingsByCard.get(card.id);
      if (memoized) return memoized;
      return [
        createDefaultPrintingFromRevision({
          cardId: card.id,
          primaryPrinting: card.currentRevision.primaryPrinting,
          visualFrameAccents: card.currentRevision.visualFrameAccents,
          flavorTexts: card.currentRevision.flavorTexts,
          artist: card.currentRevision.art[0]?.artist ?? "",
        }),
      ];
    },
    [printingsMap, defaultPrintingsByCard],
  );

  const handleSelectTile = useCallback(
    (cardId: string) => {
      void setParams({ card: cardId, printing: null });
      if (isCompact) setIsInspecting(true);
    },
    [setParams, isCompact],
  );

  const handleOpenTile = useCallback(
    (cardId: string) => {
      void navigate(`/open-play/custom-cards/${cardId}`);
    },
    [navigate],
  );

  const matches = useMemo(() => {
    const q: CardQuery = JSON.parse(deferredQueryKey);
    const needle = q.search.trim().toLowerCase();
    const filtered = activeCards.filter((card) => {
      const rev = card.currentRevision;
      const front = rev.faces[0];
      if (needle) {
        const hay = [
          rev.name,
          front?.typeLine ?? "",
          front?.oracleText ?? "",
        ]
          .join(" ")
          .toLowerCase();
        if (!hay.includes(needle)) return false;
      }
      if (q.sets.length > 0) {
        const cardSets = getCardPrintings(card)
          .map((p) => p.setId)
          .filter((id): id is string => Boolean(id));
        if (!q.sets.some((setKey) => cardSets.includes(setKey))) return false;
      }
      if (q.rarities.length > 0 && !q.rarities.includes(rev.rarity as Rarity)) {
        return false;
      }
      if (q.types.length > 0) {
        const tl = (front?.typeLine ?? "").toLowerCase();
        if (!q.types.some((t) => tl.includes(t.toLowerCase()))) return false;
      }
      const manaText = rev.faces
        .map((f) => `${f.manaCost ?? ""} ${(f.colorIndicator ?? []).join("")}`)
        .join(" ");
      const colors = CARD_COLORS.filter((c) => manaText.includes(c));
      if (q.colorless && colors.length > 0) return false;
      if (q.colors.length > 0) {
        if (!q.colors.every((c) => colors.includes(c))) return false;
      }
      const mv = deriveManaValueFromCost(front?.manaCost ?? null);
      if (q.manaMin !== null && mv < q.manaMin) return false;
      if (q.manaMax !== null && mv > q.manaMax) return false;
      if (params.playability === "playable" && !rev.stage2Playable) return false;
      if (params.playability === "unplayable" && rev.stage2Playable) return false;
      return true;
    });

    filtered.sort((a, b) => {
      const mvA = deriveManaValueFromCost(a.currentRevision.faces[0]?.manaCost ?? null);
      const mvB = deriveManaValueFromCost(b.currentRevision.faces[0]?.manaCost ?? null);
      switch (q.sort) {
        case "name-desc":
          return b.currentRevision.name.localeCompare(a.currentRevision.name);
        case "mana-asc":
          return mvA - mvB || a.currentRevision.name.localeCompare(b.currentRevision.name);
        case "mana-desc":
          return mvB - mvA || a.currentRevision.name.localeCompare(b.currentRevision.name);
        default:
          return a.currentRevision.name.localeCompare(b.currentRevision.name);
      }
    });
    return filtered;
  }, [activeCards, deferredQueryKey, getCardPrintings, params.playability]);

  const chosen =
    matches.find((card) => card.id === params.card) ?? matches[0] ?? null;
  const chosenPrintings = useMemo(
    () => (chosen ? getCardPrintings(chosen) : []),
    [chosen, getCardPrintings],
  );
  const chosenPrinting =
    chosenPrintings.find((p) => p.id === params.printing) ??
    chosenPrintings[0] ??
    null;

  // Live compile report for the selected card so the inspector displays parsed AST clauses.
  const [compileReport, setCompileReport] =
    useState<CustomCardCompileResult | null>(null);
  const [isCompiling, setIsCompiling] = useState(false);

  useEffect(() => {
    if (!chosen) {
      setCompileReport(null);
      return;
    }
    let alive = true;
    setIsCompiling(true);
    const activeSet =
      customSets.find((entry) => entry.id === chosenPrinting?.setId) ?? null;
    const setPlugin = hasActiveSetRulesPlugin(activeSet?.rulesPlugin)
      ? activeSet.rulesPlugin
      : undefined;
    void source
      .compile({
        layout: chosen.currentRevision.layout,
        rarity: chosen.currentRevision.rarity,
        faces: chosen.currentRevision.faces,
        ...(setPlugin ? { setPlugin } : {}),
      })
      .then((res) => {
        if (alive) {
          setCompileReport(res);
          setIsCompiling(false);
        }
      })
      .catch(() => {
        if (alive) setIsCompiling(false);
      });
    return () => {
      alive = false;
    };
  }, [chosen, chosenPrinting?.setId, customSets, source]);

  const update = useCallback(
    (next: Partial<CardQuery>) => {
      void setParams({
        ...("search" in next ? { q: next.search || null } : {}),
        ...("sort" in next ? { sort: next.sort as typeof params.sort } : {}),
        ...("sets" in next
          ? { set: next.sets?.length ? [...next.sets] : null }
          : {}),
        ...("colorMode" in next
          ? { identity: next.colorMode === "identity" || null }
          : {}),
        ...("colors" in next
          ? { color: next.colors?.length ? [...next.colors] : null }
          : {}),
        ...("colorless" in next ? { colorless: next.colorless || null } : {}),
        ...("types" in next
          ? { type: next.types?.length ? [...next.types] : null }
          : {}),
        ...("rarities" in next
          ? { rarity: next.rarities?.length ? [...next.rarities] : null }
          : {}),
        ...("manaMin" in next ? { mvmin: next.manaMin } : {}),
        ...("manaMax" in next ? { mvmax: next.manaMax } : {}),
      });
    },
    [setParams],
  );

  const reset = () => {
    resetDrafts();
    void setParams({ playability: null });
    update({
      ...NEUTRAL_QUERY,
      search: query.search,
      sort: query.sort,
    });
  };

  const filterCount =
    activeFilterCount(query) + (params.playability !== "all" ? 1 : 0);
  const customSetOptions = useMemo(
    () =>
      customSets.map((set) => ({
        key: set.id,
        name: set.name,
        code: set.code,
        iconUrl: customSetIconDataUrl(set),
      })),
    [customSets],
  );

  const chips = [
    ...(params.playability !== "all"
      ? [
          {
            key: `playability-${params.playability}`,
            label:
              params.playability === "playable" ? "Playable" : "Not playable",
            remove: () => void setParams({ playability: null }),
          },
        ]
      : []),
    ...query.sets.map((setId) => {
      const found = customSets.find((s) => s.id === setId);
      return {
        key: `set-${setId}`,
        label: found ? found.name : setId,
        remove: () =>
          update({ sets: query.sets.filter((id) => id !== setId) }),
      };
    }),
    ...query.colors.map((c) => ({
      key: `color-${c}`,
      label: COLOR_NAMES[c],
      manaSymbol: c as (typeof CARD_COLORS)[number] | "C",
      remove: () =>
        update({ colors: query.colors.filter((item) => item !== c) }),
    })),
    ...(query.colorless
      ? [
          {
            key: "colorless",
            label: "Colorless",
            manaSymbol: "C" as const,
            remove: () => update({ colorless: false }),
          },
        ]
      : []),
    ...query.types.map((t) => ({
      key: `type-${t}`,
      label: t,
      remove: () => update({ types: query.types.filter((item) => item !== t) }),
    })),
    ...query.rarities.map((r) => ({
      key: `rarity-${r}`,
      label: RARITY_NAMES[r],
      remove: () =>
        update({ rarities: query.rarities.filter((item) => item !== r) }),
    })),
  ];

  const handleImport = async (payload: ImportedStudioCardPayload) => {
    setImportOpen(false);
    let importFaces = payload.faces.map((f) => ({
      name: f.name || "Imported Card",
      manaCost: f.manaCost,
      typeLine: f.typeLine || "Creature",
      oracleText: f.oracleText,
      power: f.power,
      toughness: f.toughness,
      loyalty: f.loyalty,
      defense: f.defense,
      colorIndicator: f.colorIndicator,
    }));

    // Resolve any matching custom set using the exact same normalized 5-char code rule
    // as hydrateImportedPrintingAndSet so imported rules never mis-route or leak.
    const normalizedImportSetCode = normalizeCustomSetCode(payload.setCode);
    const matchedSet = normalizedImportSetCode
      ? customSets.find(
          (entry) =>
            normalizeCustomSetCode(entry.code) === normalizedImportSetCode,
        ) ?? null
      : customSets.find((entry) => entry.id === DEFAULT_CUSTOM_SET.id) ?? null;

    let activePlugin = hasActiveSetRulesPlugin(matchedSet?.rulesPlugin)
      ? matchedSet.rulesPlugin
      : undefined;
    let cardPluginDelta =
      extractUsedPluginRulesForFaces(payload.rulesPlugin, importFaces) ??
      undefined;
    if (cardPluginDelta) {
      activePlugin = mergeSetRulesPlugins(activePlugin, cardPluginDelta);
    }
    let preferIncomingPluginMerge = false;

    // Auto-standardize imported cards that have rules issues before saving.
    let autoStandardizedNote: string | null = null;
    try {
      const initialCompile = await source.compile({
        layout: payload.layout,
        rarity: payload.rarity,
        faces: importFaces,
        ...(activePlugin ? { setPlugin: activePlugin } : {}),
      });
      if (initialCompile && !initialCompile.stage2Playable) {
        toast.info("Imported card has rules issues — auto-standardizing…");
        const stdRes = await source.standardize({
          layout: payload.layout,
          rarity: payload.rarity,
          faces: importFaces,
          ...(activePlugin ? { setPlugin: activePlugin } : {}),
        });
        if (stdRes.ok && stdRes.data.status !== "failed") {
          if (stdRes.data.suggestedSetPlugin) {
            preferIncomingPluginMerge = true;
            cardPluginDelta = cardPluginDelta
              ? mergeSetRulesPlugins(
                  cardPluginDelta,
                  stdRes.data.suggestedSetPlugin,
                  { preferIncoming: true },
                )
              : stdRes.data.suggestedSetPlugin;
            activePlugin = mergeSetRulesPlugins(
              activePlugin,
              stdRes.data.suggestedSetPlugin,
              { preferIncoming: true },
            );
            autoStandardizedNote =
              stdRes.data.pluginSummary ??
              "Auto-updated set Rules Engine Plugin for imported card.";
          }
          if (stdRes.data.changed && stdRes.data.faces.length === importFaces.length) {
            importFaces = stdRes.data.faces.map((f, idx) => ({
              ...importFaces[idx]!,
              ...f,
              colorIndicator:
                f.colorIndicator ?? importFaces[idx]!.colorIndicator,
            }));
            autoStandardizedNote =
              autoStandardizedNote ?? "Auto-standardized imported card phrasing.";
          }
        }
      }
    } catch {
      // Never block import if auto-standardize is unavailable.
    }

    const { printing: importedPrinting, createdSet } = hydrateImportedPrintingAndSet({
      cardId: "imported",
      imported: payload,
      existingSets: customSets,
    });
    const res = await source.saveCard({
      cardId: null,
      expectedRevisionId: null,
      layout: payload.layout,
      rarity: payload.rarity,
      faces: importFaces,
      primaryPrinting: { finish: importedPrinting.finish, frameStyle: importedPrinting.frameStyle ?? "modern" },
      visualFrameAccents: payload.faces.map((f) => f.frameAccent),
      flavorTexts: payload.faces.map((f) => f.flavorText || null),
      collectorNote: payload.collectorNote,
      art: payload.faces
        .map((f, idx) =>
          f.artBase64 && f.artMimeType
            ? {
                faceIndex: idx,
                mimeType: f.artMimeType,
                artBase64: f.artBase64,
                artist: f.artist || null,
                cropX: f.cropX,
                cropY: f.cropY,
                zoom: f.zoom,
              }
            : null,
        )
        .filter((item): item is NonNullable<typeof item> => item !== null),
      ...(activePlugin ? { setPlugin: activePlugin } : {}),
    });
    if (res.ok) {
      const targetSetId = importedPrinting.setId ?? DEFAULT_CUSTOM_SET.id;
      if (createdSet || cardPluginDelta) {
        setCustomSets((prev) => {
          const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
          const hasTarget =
            Boolean(createdSet) || base.some((e) => e.id === targetSetId);
          const withTarget = createdSet
            ? [...base, createdSet]
            : !hasTarget && targetSetId === DEFAULT_CUSTOM_SET.id
              ? [...base, DEFAULT_CUSTOM_SET]
              : base;
          if (!cardPluginDelta) return withTarget;
          return withTarget.map((entry) =>
            entry.id === targetSetId
              ? {
                  ...entry,
                  rulesPlugin: mergeSetRulesPlugins(
                    entry.rulesPlugin,
                    cardPluginDelta,
                    { preferIncoming: preferIncomingPluginMerge },
                  ),
                }
              : entry,
          );
        });
      }
      setPrintingsMap((prev) => ({
        ...prev,
        [res.cardId]: [{ ...importedPrinting, id: res.cardId + "-default" }],
      }));
      if (autoStandardizedNote) {
        toast.success(autoStandardizedNote);
      }
      void navigate(`/open-play/custom-cards/${res.cardId}`, {
        state: {
          importedCard: {
            ...payload,
            faces: payload.faces.map((f, idx) => ({
              ...f,
              oracleText: importFaces[idx]?.oracleText ?? f.oracleText,
              typeLine: importFaces[idx]?.typeLine ?? f.typeLine,
            })),
          },
          cardId: res.cardId,
          revisionId: res.revisionId,
        },
      });
    } else {
      toast.error(res.message);
    }
  };

  const handleDuplicate = async (card: VaultCard) => {
    const rev = card.currentRevision;
    const artItems: Array<{
      faceIndex: number;
      mimeType: "image/webp" | "image/png";
      artBase64: string;
      artist: string | null;
      cropX: number;
      cropY: number;
      zoom: number;
    }> = [];
    for (const a of rev.art) {
      if (!a.hasArt || !source.bearer) continue;
      const artPath = `/v1/custom-cards/revisions/${encodeURIComponent(rev.revisionId)}/art/${a.faceIndex}`;
      try {
        const resp = await fetch(`${source.apiOrigin}${artPath}`, {
          method: "GET",
          headers: { Authorization: `Bearer ${source.bearer}` },
        });
        if (!resp.ok) continue;
        const blob = await resp.blob();
        const mimeType: "image/webp" | "image/png" =
          blob.type === "image/png" ? "image/png" : "image/webp";
        const dataUrl = await new Promise<string>((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result));
          reader.onerror = () => reject(new Error("Could not read art bytes"));
          reader.readAsDataURL(blob);
        });
        const comma = dataUrl.indexOf(",");
        const artBase64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
        if (artBase64) {
          artItems.push({
            faceIndex: a.faceIndex,
            mimeType,
            artBase64,
            artist: a.artist,
            cropX: a.cropX,
            cropY: a.cropY,
            zoom: a.zoom,
          });
        }
      } catch {
        // Skip unreadable face art rather than blocking card duplication.
      }
    }
    const sourcePrintings = getCardPrintings(card);
    const sourceSet =
      customSets.find((entry) => entry.id === sourcePrintings[0]?.setId) ??
      null;
    const sourceSetPlugin = hasActiveSetRulesPlugin(sourceSet?.rulesPlugin)
      ? sourceSet.rulesPlugin
      : undefined;
    const res = await source.saveCard({
      cardId: null,
      expectedRevisionId: null,
      layout: rev.layout,
      rarity: rev.rarity,
      faces: rev.faces.map((f, idx) =>
        idx === 0 ? { ...f, name: `${f.name} (Copy)` } : f,
      ),
      primaryPrinting: {
        finish: sourcePrintings[0]?.finish ?? "Nonfoil",
        frameStyle: sourcePrintings[0]?.frameStyle ?? "modern",
      },
      visualFrameAccents: rev.visualFrameAccents,
      flavorTexts: rev.flavorTexts,
      collectorNote: rev.collectorNote,
      art: artItems,
      ...(sourceSetPlugin ? { setPlugin: sourceSetPlugin } : {}),
    });
    if (res.ok) {
      const clonedPrintings = clonePrintingsForDuplication(
        getCardPrintings(card),
      );
      setPrintingsMap((prev) => ({
        ...prev,
        [res.cardId]: clonedPrintings,
      }));
      toast.success("Card duplicated.");
      void setParams({ card: res.cardId, printing: null });
    } else {
      toast.error(res.message);
    }
  };

  const handleExport = async (
    card: VaultCard,
    printing: CustomCardPrinting,
  ) => {
    const faces = vaultCardToDraftFaces(card);
    const frontPath = customCardArtPath(card, 0);
    const backPath = faces.length > 1 ? customCardArtPath(card, 1) : null;
    const [resolvedFront, resolvedBack] = await Promise.all([
      !printing.artDataUrls[0] && frontPath
        ? acquireCustomArtUrl(source.apiOrigin, frontPath, source.bearer)
        : Promise.resolve(null),
      !printing.artDataUrls[1] && backPath
        ? acquireCustomArtUrl(source.apiOrigin, backPath, source.bearer)
        : Promise.resolve(null),
    ]);
    if (resolvedFront && faces[0]) {
      faces[0] = { ...faces[0], artUrl: resolvedFront };
    }
    if (resolvedBack && faces[1]) {
      faces[1] = { ...faces[1], artUrl: resolvedBack };
    }
    const activeSet =
      customSets.find((entry) => entry.id === printing.setId) ?? null;
    const frameInput = buildCustomCardFrameInput({
      layout: card.currentRevision.layout,
      rarity: card.currentRevision.rarity,
      faces,
      faceIndex: 0,
      printing,
      setCode: activeSet?.code ?? null,
      customSet: activeSet,
    });
    const resolveEmbeddedArtDataUrl = async (
      url: string | null,
    ): Promise<string | null> => {
      if (!url) return null;
      if (url.startsWith("data:")) {
        return url.length <= 180_000 &&
          /^data:image\/(webp|png);base64,[A-Za-z0-9+/=]+$/.test(url)
          ? url
          : null;
      }
      if (url.startsWith("blob:")) {
        try {
          const resp = await fetch(url);
          const blob = await resp.blob();
          const dataUrl = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(String(reader.result));
            reader.onerror = () => reject(new Error("Could not read blob"));
            reader.readAsDataURL(blob);
          });
          return dataUrl.length <= 180_000 &&
            /^data:image\/(webp|png);base64,[A-Za-z0-9+/=]+$/.test(dataUrl)
            ? dataUrl
            : null;
        } catch {
          return null;
        }
      }
      return null;
    };
    try {
      const [pngBytes, embeddedArt0, embeddedArt1] = await Promise.all([
        exportPrintingPng(frameInput, printing.finish),
        resolveEmbeddedArtDataUrl(
          printing.artDataUrls[0] ?? faces[0]?.artUrl ?? null,
        ),
        faces.length > 1
          ? resolveEmbeddedArtDataUrl(
              printing.artDataUrls[1] ?? faces[1]?.artUrl ?? null,
            )
          : Promise.resolve(null),
      ]);
      const embeddedArts = [embeddedArt0, embeddedArt1] as const;
      const usedPlugin = extractUsedPluginRulesForFaces(
        activeSet?.rulesPlugin,
        card.currentRevision.faces,
      );
      const file: CustomCardFileV1 = {
        schema: "spellwake-custom-card-v1",
        layout: card.currentRevision.layout,
        rarity: card.currentRevision.rarity,
        collectorNote: card.currentRevision.collectorNote,
        finish: printing.finish,
        frameStyle: printing.frameStyle ?? "modern",
        borderColor: printing.borderColor ?? "black",
        showcaseFamily: printing.showcaseFamily ?? null,
        setCode: activeSet?.code ? activeSet.code.toUpperCase() : null,
        collectorNumber: printing.collectorNumber?.trim() || null,
        setSymbolIconId:
          activeSet?.iconKind === "builtin" ? activeSet.builtinIconId : null,
        ...(usedPlugin ? { rulesPlugin: usedPlugin } : {}),
        faces: card.currentRevision.faces.map((f, idx) => {
          const faceIdx = idx === 1 ? 1 : 0;
          const draft = faces[faceIdx];
          const artDataUrl = embeddedArts[faceIdx];
          const artistName =
            (faceIdx === 0
              ? printing.artist || draft?.artist
              : draft?.artist || printing.artist) || null;
          return {
            ...f,
            flavorText:
              (printing.flavorTexts[faceIdx] ||
                card.currentRevision.flavorTexts[idx] ||
                "")
                .trim() || null,
            frameAccent: resolvePrintingFaceAccent(
              printing,
              faceIdx,
              card.currentRevision.visualFrameAccents[idx] ?? "auto",
            ),
            art: artDataUrl
              ? {
                  dataUrl: artDataUrl,
                  cropX: draft?.cropX ?? 0,
                  cropY: draft?.cropY ?? 0,
                  zoom: draft?.zoom ?? 1,
                  artist: artistName,
                }
              : null,
          };
        }),
      };
      const embedded = embedMetadataInPng(pngBytes, file);
      const copy = new Uint8Array(embedded.byteLength);
      copy.set(embedded);
      const blob = new Blob([copy.buffer], { type: "image/png" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${card.currentRevision.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.png`;
      a.click();
      URL.revokeObjectURL(url);
      toast.success("Exported 300-DPI PNG with embedded card data.");
    } catch {
      toast.error("Could not export PNG.");
    } finally {
      if (resolvedFront && frontPath) {
        releaseCustomArtUrl(source.apiOrigin, frontPath);
      }
      if (resolvedBack && backPath) {
        releaseCustomArtUrl(source.apiOrigin, backPath);
      }
    }
  };

  const handleDelete = async (card: VaultCard) => {
    const result = await source.deleteCard(card.id);
    if (result) {
      const defaultSetId = customSets[0]?.id ?? DEFAULT_CUSTOM_SET.id;
      const cardPrintings = printingsMap[card.id];
      const affectedSetIds = new Set(
        cardPrintings && cardPrintings.length > 0
          ? cardPrintings.map((p) => p.setId ?? defaultSetId)
          : [defaultSetId],
      );
      setCustomSets((prev) => {
        const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
        return base.map((entry) => {
          if (!affectedSetIds.has(entry.id) || !entry.rulesPlugin) return entry;
          const remainingFaces = source.cards
            .filter((other) => {
              if (other.id === card.id || other.archivedAt) return false;
              const otherPrintings = printingsMap[other.id];
              return otherPrintings && otherPrintings.length > 0
                ? otherPrintings.some(
                    (p) => (p.setId ?? defaultSetId) === entry.id,
                  )
                : entry.id === defaultSetId;
            })
            .map((other) => other.currentRevision.faces);
          const pruned = pruneOrphanedPluginRules({
            sourcePlugin: entry.rulesPlugin,
            movedCardFaces: card.currentRevision.faces,
            remainingCardsFaces: remainingFaces,
          });
          const { rulesPlugin: _old, ...rest } = entry;
          return pruned ? { ...rest, rulesPlugin: pruned } : rest;
        });
      });
      setPrintingsMap((prev) => {
        const next = { ...prev };
        delete next[card.id];
        return next;
      });
      void deleteBakedCardsForCard(card.id);
      toast.success(result === "deleted" ? "Card deleted." : "Card archived.");
    } else {
      toast.error("Could not delete card.");
    }
  };

  const handlePlaytest = (
    card: VaultCard,
    printing: CustomCardPrinting,
  ) => {
    if (isPlaytesting) return;
    setIsPlaytesting(true);
    const activeSet =
      customSets.find((entry) => entry.id === printing.setId) ?? null;
    const setPlugin = hasActiveSetRulesPlugin(activeSet?.rulesPlugin)
      ? activeSet.rulesPlugin
      : undefined;
    const returnPath = `/open-play/custom-cards?card=${encodeURIComponent(card.id)}`;
    const cardName = card.currentRevision.name || "Custom Card";
    void navigate(
      `/match/playtest?revision=${encodeURIComponent(card.currentRevision.revisionId)}&name=${encodeURIComponent(cardName)}&return=${encodeURIComponent(returnPath)}`,
      {
        state: {
          customCardRevisionId: card.currentRevision.revisionId,
          cardName,
          ...(setPlugin ? { setPlugin } : {}),
          returnPath,
        },
      },
    );
  };

  if (source.isLoading) {
    return (
      <section
        className={stageStyles.page}
        aria-label="Custom cards"
      >
        <StageEmpty>
          <EmblemLoader label="Loading custom cards…" />
        </StageEmpty>
      </section>
    );
  }

  const showDesktopInspector = !isCompact && Boolean(chosen && chosenPrinting);

  return (
    <section
      className={stageStyles.page}
      aria-label="Custom cards"
    >
      <div className={cardsCss.toolbar}>
        <div className={cardsCss.search}>
          <TextField
            type="search"
            label="Search custom cards"
            placeholder="Search custom cards…"
            value={query.search}
            onValueChange={(search) => update({ search })}
            hideLabel
            treatment="toolbar"
          />
        </div>
        <FiltersButton
          ref={filtersButton}
          open={isFilterOpen}
          count={filterCount}
          onClick={() => setIsFilterOpen((open) => !open)}
        />
        <div className={cardsCss.toolbarSpacer} />
        <div className={cardsCss.sortWrap}>
          <SortSelector
            options={CUSTOM_SORTS.map(({ key, label }) => ({ value: key, label }))}
            value={query.sort}
            onValueChange={(sort) => update({ sort: sort as CardQuery["sort"] })}
          />
        </div>
        <ActionButton
          icon={<Upload />}
          className={cardsCss.toolbarAction}
          onClick={() => setImportOpen(true)}
        >
          Import card
        </ActionButton>
        <ActionButton
          emphasis="primary"
          icon={<Plus />}
          className={cardsCss.toolbarAction}
          onClick={() => void navigate("/open-play/custom-cards/new")}
        >
          Create card
        </ActionButton>
      </div>

      {chips.length > 0 && (
        <div className={cardsCss.chips} aria-label="Active filters" role="group">
          {chips.map((chip) => (
            <FilterChip
              key={chip.key}
              label={chip.label}
              visual={
                "manaSymbol" in chip && typeof chip.manaSymbol === "string" ? (
                  <img src={manaSymbolUrl(chip.manaSymbol)} alt="" />
                ) : undefined
              }
              onRemove={chip.remove}
            />
          ))}
          <button
            type="button"
            className={cardsCss.clearFilters}
            onClick={reset}
          >
            Clear filters
          </button>
        </div>
      )}

      <div
        className={
          showDesktopInspector
            ? stageStyles.splitGrid
            : stageStyles.splitGridSolo
        }
      >
        {matches.length > 0 ? (
          <div
            ref={scrollRegion}
            className={stageStyles.scroll}
            role="region"
            aria-label="Custom card gallery"
            tabIndex={-1}
          >
            <ul className={cardsCss.grid}>
              {matches.map((card, index) => {
                const printings = getCardPrintings(card);
                const firstPrinting = printings[0]!;
                const customSet =
                  customSets.find((entry) => entry.id === firstPrinting.setId) ??
                  null;
                return (
                  <CustomGalleryTile
                    key={card.id}
                    card={card}
                    printing={firstPrinting}
                    customSet={customSet}
                    apiOrigin={source.apiOrigin}
                    bearer={source.bearer}
                    selected={chosen?.id === card.id}
                    isCompact={isCompact}
                    eager={index < 6}
                    onSelectCard={handleSelectTile}
                    onOpenCard={handleOpenTile}
                  />
                );
              })}
            </ul>
          </div>
        ) : (
          <StageEmpty>
            {activeCards.length > 0 ? (
              <EmptyState
                title="No matching cards"
                action={
                  <ActionButton treatment="compact-form" onClick={reset}>
                    Clear search and filters
                  </ActionButton>
                }
              />
            ) : (
              <EmptyState
                title="No custom cards yet"
                action={
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => void navigate("/open-play/custom-cards/new")}
                  >
                    Create card
                  </ActionButton>
                }
              />
            )}
          </StageEmpty>
        )}

        {showDesktopInspector && chosen && chosenPrinting && (
          <InspectorStage
            className={cardsCss.inspectorFrame}
            label="Custom card details"
            selectionKey={chosen.id}
            covered={isFilterOpen}
          >
            <CustomCardInspector
              card={chosen}
              printings={chosenPrintings}
              activePrinting={chosenPrinting}
              customSets={customSets}
              apiOrigin={source.apiOrigin}
              bearer={source.bearer}
              compileReport={compileReport}
              isCompiling={isCompiling}
              isPlaytesting={isPlaytesting}
              onChoosePrinting={(p) => void setParams({ printing: p.id })}
              onPlaytest={() => void handlePlaytest(chosen, chosenPrinting)}
              onEdit={() =>
                void navigate(`/open-play/custom-cards/${chosen.id}`)
              }
              onDuplicate={() => void handleDuplicate(chosen)}
              onExport={() => void handleExport(chosen, chosenPrinting)}
              onDelete={() => void handleDelete(chosen)}
            />
          </InspectorStage>
        )}
      </div>

      {isFilterOpen && !isCompact && (
        <FilterPanel
          onClose={() => {
            setIsFilterOpen(false);
            filtersButton.current?.focus();
          }}
          onReset={reset}
        >
          <>
            <CardFilters
              key={filterKey}
              query={query}
              facets={{
                formats: null,
                color: true,
                type: true,
                rarity: true,
                manaValue: true,
                finish: false,
                universesBeyond: false,
              }}
              sets={customSetOptions}
              customSetsOnly
              onChange={update}
            />
            <section className={cardsCss.facet} aria-labelledby="cc-playability-filter">
              <h3 className={cardsCss.facetLabel} id="cc-playability-filter">
                Playability
              </h3>
              <SelectMenu
                label="Playability"
                value={params.playability}
                options={[
                  { value: "all", label: "All cards" },
                  { value: "playable", label: "Playable" },
                  { value: "unplayable", label: "Not playable" },
                ]}
                onValueChange={(val) =>
                  void setParams({
                    playability:
                      val === "all"
                        ? null
                        : (val as "playable" | "unplayable"),
                  })
                }
              />
            </section>
          </>
        </FilterPanel>
      )}

      {isCompact && chosen && chosenPrinting && (
        <Dialog
          open={isInspecting}
          className={`${shell} ${cardsCss.inspectorDialog}`}
          title={chosen.currentRevision.name}
          subtitle={
            isCardPlayable(chosen, compileReport, isCompiling)
              ? "Playable"
              : "Not playable"
          }
          onClose={() => setIsInspecting(false)}
        >
          <CustomCardInspector
            card={chosen}
            printings={chosenPrintings}
            activePrinting={chosenPrinting}
            customSets={customSets}
            apiOrigin={source.apiOrigin}
            bearer={source.bearer}
            compileReport={compileReport}
            isCompiling={isCompiling}
            isPlaytesting={isPlaytesting}
            inDialog
            onChoosePrinting={(p) => void setParams({ printing: p.id })}
            onPlaytest={() => void handlePlaytest(chosen, chosenPrinting)}
            onEdit={() => void navigate(`/open-play/custom-cards/${chosen.id}`)}
            onDuplicate={() => void handleDuplicate(chosen)}
            onExport={() => void handleExport(chosen, chosenPrinting)}
            onDelete={() => void handleDelete(chosen)}
          />
        </Dialog>
      )}

      {isCompact && isFilterOpen && (
        <Dialog
          open={isFilterOpen}
          className={shell}
          title="Filters"
          onClose={() => setIsFilterOpen(false)}
          actions={
            <ActionButton treatment="compact-form" onClick={reset}>
              Reset filters
            </ActionButton>
          }
        >
          <CardFilters
            key={filterKey}
            query={query}
            facets={{
              formats: null,
              color: true,
              type: true,
              rarity: true,
              manaValue: true,
              finish: false,
              universesBeyond: false,
            }}
            sets={customSetOptions}
            customSetsOnly
            onChange={update}
          />
          <section className={cardsCss.facet} aria-labelledby="cc-playability-filter-compact">
            <h3 className={cardsCss.facetLabel} id="cc-playability-filter-compact">
              Playability
            </h3>
            <SelectMenu
              label="Playability"
              value={params.playability}
              options={[
                { value: "all", label: "All cards" },
                { value: "playable", label: "Playable" },
                { value: "unplayable", label: "Not playable" },
              ]}
              onValueChange={(val) =>
                void setParams({
                  playability: val === "all" ? null : (val as "playable" | "unplayable"),
                })
              }
            />
          </section>
        </Dialog>
      )}

      <ImportCardModal
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onImport={(payload) => void handleImport(payload)}
        onRunVisionOcr={source.importVision}
      />
    </section>
  );
}
