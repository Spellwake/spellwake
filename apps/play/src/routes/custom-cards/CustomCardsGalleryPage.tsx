import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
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
import { AnimatePresence, motion } from "motion/react";
import {
  Check,
  Copy,
  Download,
  MoreVertical,
  Play,
  Plus,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  EmptyState,
  FilterChip,
  ObsidianButton,
  SelectMenu,
  TextField,
  obsidianBrassTheme,
  toast,
} from "@spellwake/ui";
import type {
  CustomCardCompileResult,
  CustomCardFileV1,
} from "@spellwake/application-contracts";
import { renderCardFrameToPngBytes } from "@spellwake/ui";
import {
  InspectorArtStage,
  InspectorStage,
  stageStyles,
  tiltHoverHandlers,
} from "../../components/stage";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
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
  embedMetadataInPng,
  encodeSwcardJson,
} from "../../custom-cards/codec";
import type { VaultCard } from "../../custom-cards/studio-draft";
import {
  acquireCustomArtUrl,
  releaseCustomArtUrl,
} from "../../data/custom-art-cache";
import { useShellLayout } from "../../lib/display-scale";
import { motionLanguage as m } from "../../lib/motion";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { CardFace } from "../cards/CardFace";
import { CardFilters } from "../cards/CardFilters";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { FilterPanel } from "../cards/FilterPanel";
import * as cardsCss from "../cards/cards.css";
import {
  ImportCardModal,
  type ImportedStudioCardPayload,
} from "./ImportCardModal";
import { PatreonSupportModal } from "./PatreonSupportModal";
import {
  buildCustomCardFrameInput,
  createDefaultPrinting,
  customCardArtPath,
  customCardPrintingsAtom,
  customSetIconDataUrl,
  customSetsAtom,
  useCustomCardPreviewUrl,
  useResolvedCustomCardFaces,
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

function CustomGalleryTile({
  card,
  printing,
  setCode,
  apiOrigin,
  bearer,
  selected,
  isCompact,
  onSelect,
  onOpen,
}: {
  card: VaultCard;
  printing: CustomCardPrinting;
  setCode: string | null;
  apiOrigin: string;
  bearer: string | null;
  selected: boolean;
  isCompact: boolean;
  onSelect: () => void;
  onOpen: () => void;
}): ReactElement {
  const rawFaces = useMemo(() => vaultCardToDraftFaces(card), [card]);
  const faces = useResolvedCustomCardFaces(rawFaces, apiOrigin, bearer);
  const frameInput = useMemo(
    () =>
      buildCustomCardFrameInput({
        layout: card.currentRevision.layout,
        rarity: card.currentRevision.rarity,
        faces,
        faceIndex: 0,
        printing,
        setCode,
      }),
    [card, faces, printing, setCode],
  );
  const previewUrl = useCustomCardPreviewUrl(frameInput, 60);

  return (
    <li>
      <button
        type="button"
        className={cardsCss.tile}
        data-card={card.id}
        {...(isCompact ? {} : { "aria-pressed": selected })}
        aria-label={card.currentRevision.name}
        onClick={onSelect}
        onDoubleClick={onOpen}
        {...tiltHoverHandlers({ maxX: 10, maxY: 12, scale: 1.035 })}
      >
        <span className={cardsCss.tileFace}>
          <CardFace
            url={previewUrl}
            name={card.currentRevision.name}
            finish={printing.finish}
          />
          {!card.currentRevision.stage2Playable && (
            <span
              className={s.tilePlayabilityTag}
              data-state="blocked"
              aria-hidden="true"
            >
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
}

function CustomCardInspector({
  card,
  printings,
  activePrinting,
  customSets,
  apiOrigin,
  bearer,
  compileReport,
  isCompiling,
  inDialog = false,
  onChoosePrinting,
  onEdit,
  onQuickTest,
  onDuplicate,
  onExportJson,
  onExportPng,
  onDelete,
  isLaunchingTest,
}: {
  card: VaultCard;
  printings: readonly CustomCardPrinting[];
  activePrinting: CustomCardPrinting;
  customSets: readonly CustomSet[];
  apiOrigin: string;
  bearer: string | null;
  compileReport: CustomCardCompileResult | null;
  isCompiling: boolean;
  inDialog?: boolean;
  onChoosePrinting: (printing: CustomCardPrinting) => void;
  onEdit: () => void;
  onQuickTest: () => void;
  onDuplicate: () => void;
  onExportJson: () => void;
  onExportPng: () => void;
  onDelete: () => void;
  isLaunchingTest: boolean;
}): ReactElement {
  const [isBack, setIsBack] = useState(false);
  useEffect(() => {
    setIsBack(false);
  }, [card.id, activePrinting.id]);

  const rawFaces = useMemo(() => vaultCardToDraftFaces(card), [card]);
  const faces = useResolvedCustomCardFaces(rawFaces, apiOrigin, bearer);
  const hasBackFace = faces.length > 1;
  const activeSet =
    customSets.find((entry) => entry.id === activePrinting.setId) ?? null;

  const frameInput = useMemo(
    () =>
      buildCustomCardFrameInput({
        layout: card.currentRevision.layout,
        rarity: card.currentRevision.rarity,
        faces,
        faceIndex: isBack && hasBackFace ? 1 : 0,
        printing: activePrinting,
        setCode: activeSet?.code ?? null,
      }),
    [card, faces, isBack, hasBackFace, activePrinting, activeSet],
  );
  const previewUrl = useCustomCardPreviewUrl(frameInput, 30);

  const playable = compileReport
    ? compileReport.stage2Playable
    : card.currentRevision.stage2Playable;
  const diagnostics = compileReport?.diagnostics ?? [];

  return (
    <div
      className={`${stageStyles.inspectorBody} ${s.inspectorWrap}`}
      data-in-dialog={inDialog || undefined}
    >
      {!isCompiling && !playable && (
        <span className={s.inspectorCornerBadge}>Not playable</span>
      )}
      <InspectorArtStage>
        <CardPreviewStage
          url={previewUrl}
          name={card.currentRevision.name}
          finish={activePrinting.finish}
          flipped={isBack}
          size={inDialog ? "dialog" : "default"}
        />
      </InspectorArtStage>

      {hasBackFace && (
        <span className={cardsCss.flip}>
          <ActionButton
            treatment="compact-form"
            icon={<RefreshCw />}
            onClick={() => setIsBack((back) => !back)}
          >
            Flip card
          </ActionButton>
        </span>
      )}

      {!inDialog && (
        <div>
          <div className={cardsCss.inspectorHeader}>
            <h2 className={stageStyles.inspectorTitle}>
              {card.currentRevision.name}
            </h2>
          </div>
          {activeSet && (
            <p className={s.setSubtitle}>
              <img
                src={customSetIconDataUrl(activeSet)}
                alt=""
                className={s.setIcon}
              />
              <span>
                {activeSet.name} · {activeSet.code.toUpperCase()}
              </span>
            </p>
          )}
          {!isCompiling && !playable && diagnostics[0] && (
            <p className={s.inspectorIssueNote}>{diagnostics[0].message}</p>
          )}
        </div>
      )}

      {inDialog && !isCompiling && !playable && diagnostics[0] && (
        <p className={s.inspectorIssueNote}>{diagnostics[0].message}</p>
      )}

      <h3 className={cardsCss.printingsHeading} id={`custom-printings-${card.id}`}>
        Printings
      </h3>
      <div
        className={cardsCss.rows}
        role="radiogroup"
        aria-labelledby={`custom-printings-${card.id}`}
        onKeyDown={(event) => {
          const step =
            event.key === "ArrowDown" || event.key === "ArrowRight"
              ? 1
              : event.key === "ArrowUp" || event.key === "ArrowLeft"
                ? -1
                : 0;
          if (!step || printings.length < 2) return;
          event.preventDefault();
          const idx = printings.findIndex((p) => p.id === activePrinting.id);
          const next =
            printings[(idx + step + printings.length) % printings.length];
          if (next) onChoosePrinting(next);
        }}
      >
        {printings.map((p) => {
          const selected = p.id === activePrinting.id;
          const pSet = customSets.find((entry) => entry.id === p.setId) ?? null;
          const setPart = pSet ? pSet.name : p.label || "Original";
          const label = `${setPart} · ${p.finish}`;
          return (
            <button
              key={p.id}
              type="button"
              role="radio"
              aria-checked={selected}
              tabIndex={selected ? 0 : -1}
              data-printing={p.id}
              className={cardsCss.row}
              onClick={() => onChoosePrinting(p)}
            >
              {selected ? (
                <Check className={cardsCss.tick} aria-hidden="true" />
              ) : (
                <span />
              )}
              {(() => {
                const thumbUrl =
                  p.artDataUrls[0] ?? faces[0]?.artUrl ?? previewUrl;
                return thumbUrl ? (
                  <img
                    src={thumbUrl}
                    alt=""
                    className={cardsCss.thumb}
                    decoding="async"
                  />
                ) : (
                  <span className={cardsCss.thumbBlank} />
                );
              })()}
              <span className={cardsCss.rowText}>
                <span>{label}</span>
              </span>
            </button>
          );
        })}
      </div>

      <div className={s.inspectorActions}>
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          className={s.primaryActionGrow}
          onClick={onEdit}
        >
          Edit card
        </ActionButton>
        <ActionButton
          treatment="compact-form"
          icon={<Play />}
          pending={isLaunchingTest}
          disabled={!playable || isLaunchingTest}
          onClick={onQuickTest}
        >
          Quick test
        </ActionButton>
        <ActionMenu
          label="Custom card actions"
          commands={[
            { id: "duplicate", label: "Duplicate", leading: <Copy /> },
            { id: "export-png", label: "Export PNG", leading: <Download /> },
            { id: "export-json", label: "Export JSON", leading: <Download /> },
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
            else if (id === "export-json") onExportJson();
            else if (id === "export-png") onExportPng();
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
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [patreonOpen, setPatreonOpen] = useState(false);
  const [isLaunchingTest, setIsLaunchingTest] = useState(false);

  const [customSets] = useAtom(customSetsAtom);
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
  };
  const queryKey = JSON.stringify(query);
  const deferredQueryKey = useDeferredValue(queryKey);
  useScrollTopOnChange(scrollRegion, queryKey);

  const activeCards = useMemo(
    () => source.cards.filter((card) => !card.archivedAt),
    [source.cards],
  );

  const getCardPrintings = useCallback(
    (card: VaultCard): CustomCardPrinting[] => {
      const stored = printingsMap[card.id];
      if (stored && stored.length > 0) return stored;
      return [
        createDefaultPrinting({
          id: `${card.id}-default`,
          label: "Original",
          frameAccent: card.currentRevision.visualFrameAccents[0] ?? "auto",
          flavorTexts: [
            card.currentRevision.flavorTexts[0] ?? "",
            card.currentRevision.flavorTexts[1] ?? "",
          ],
          artist: card.currentRevision.art[0]?.artist ?? "",
        }),
      ];
    },
    [printingsMap],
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
    void source
      .compile({
        layout: chosen.currentRevision.layout,
        rarity: chosen.currentRevision.rarity,
        faces: chosen.currentRevision.faces,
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
  }, [chosen, source]);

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
      remove: () =>
        update({ colors: query.colors.filter((item) => item !== c) }),
    })),
    ...(query.colorless
      ? [
          {
            key: "colorless",
            label: "Colorless",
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
    const res = await source.saveCard({
      cardId: null,
      expectedRevisionId: null,
      layout: payload.layout,
      rarity: payload.rarity,
      faces: payload.faces.map((f) => ({
        name: f.name || "Imported Card",
        manaCost: f.manaCost,
        typeLine: f.typeLine || "Creature",
        oracleText: f.oracleText,
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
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
    });
    if (res.ok) {
      void navigate(`/open-play/custom-cards/${res.cardId}`, {
        state: {
          importedCard: payload,
          cardId: res.cardId,
          revisionId: res.revisionId,
        },
      });
    } else {
      toast.error(res.message);
    }
  };

  const handleQuickTest = async (card: VaultCard) => {
    if (!source.isPatron) {
      setPatreonOpen(true);
      return;
    }
    setIsLaunchingTest(true);
    const res = await source.quickTest(card.currentRevision.revisionId, false);
    setIsLaunchingTest(false);
    if (res.ok) {
      void navigate(`/match/${res.roomId}`);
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
    const res = await source.saveCard({
      cardId: null,
      expectedRevisionId: null,
      layout: rev.layout,
      rarity: rev.rarity,
      faces: rev.faces.map((f, idx) =>
        idx === 0 ? { ...f, name: `${f.name} (Copy)` } : f,
      ),
      visualFrameAccents: rev.visualFrameAccents,
      flavorTexts: rev.flavorTexts,
      collectorNote: rev.collectorNote,
      art: artItems,
    });
    if (res.ok) {
      toast.success("Card duplicated.");
      void setParams({ card: res.cardId, printing: null });
    } else {
      toast.error(res.message);
    }
  };

  const handleExportJson = (card: VaultCard) => {
    const rev = card.currentRevision;
    const file: CustomCardFileV1 = {
      schema: "spellwake-custom-card-v1",
      layout: rev.layout,
      rarity: rev.rarity,
      collectorNote: rev.collectorNote,
      faces: rev.faces.map((f, idx) => ({
        ...f,
        flavorText: rev.flavorTexts[idx] ?? null,
        frameAccent: rev.visualFrameAccents[idx] ?? "auto",
        art: null,
      })),
    };
    const blob = new Blob([encodeSwcardJson(file)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${rev.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.swcard.json`;
    a.click();
    URL.revokeObjectURL(url);
    toast.success("Exported .swcard file.");
  };

  const handleExportPng = async (
    card: VaultCard,
    printing: CustomCardPrinting,
  ) => {
    const faces = vaultCardToDraftFaces(card);
    const frontPath = customCardArtPath(card, 0);
    const resolvedFront =
      !printing.artDataUrls[0] && frontPath
        ? await acquireCustomArtUrl(source.apiOrigin, frontPath, source.bearer)
        : null;
    if (resolvedFront && faces[0]) {
      faces[0] = { ...faces[0], artUrl: resolvedFront };
    }
    const setCode =
      customSets.find((entry) => entry.id === printing.setId)?.code ?? null;
    const frameInput = buildCustomCardFrameInput({
      layout: card.currentRevision.layout,
      rarity: card.currentRevision.rarity,
      faces,
      faceIndex: 0,
      printing,
      setCode,
    });
    try {
      const pngBytes = await renderCardFrameToPngBytes(frameInput, {
        width: 745,
      });
      const file: CustomCardFileV1 = {
        schema: "spellwake-custom-card-v1",
        layout: card.currentRevision.layout,
        rarity: card.currentRevision.rarity,
        collectorNote: card.currentRevision.collectorNote,
        faces: card.currentRevision.faces.map((f, idx) => ({
          ...f,
          flavorText: card.currentRevision.flavorTexts[idx] ?? null,
          frameAccent: card.currentRevision.visualFrameAccents[idx] ?? "auto",
          art: null,
        })),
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
      toast.success("Exported PNG with embedded card data.");
    } catch {
      toast.error("Could not export PNG.");
    } finally {
      if (resolvedFront && frontPath) {
        releaseCustomArtUrl(source.apiOrigin, frontPath);
      }
    }
  };

  const handleDelete = async (card: VaultCard) => {
    const result = await source.deleteCard(card.id);
    if (result) {
      setPrintingsMap((prev) => {
        const next = { ...prev };
        delete next[card.id];
        return next;
      });
      toast.success(result === "deleted" ? "Card deleted." : "Card archived.");
    } else {
      toast.error("Could not delete card.");
    }
  };

  const patreonPreviewCard = useMemo(() => {
    const target = chosen ?? activeCards[0] ?? null;
    if (!target) {
      return buildCustomCardFrameInput({
        layout: "normal",
        rarity: "rare",
        faces: [
          {
            name: "Custom Card",
            manaCost: "{1}{U}",
            typeLine: "Creature — Wizard",
            oracleText: "Flying",
            power: "2",
            toughness: "1",
            loyalty: null,
            defense: null,
            colorIndicator: null,
            flavorText: "",
            frameAccent: "auto",
            artist: "",
            artUrl: null,
            artMimeType: null,
            artBase64: null,
            copyFromRevisionId: null,
            cropX: 0,
            cropY: 0,
            zoom: 1,
          },
        ],
        faceIndex: 0,
      });
    }
    return buildCustomCardFrameInput({
      layout: target.currentRevision.layout,
      rarity: target.currentRevision.rarity,
      faces: vaultCardToDraftFaces(target),
      faceIndex: 0,
      printing: chosenPrinting,
    });
  }, [chosen, activeCards, chosenPrinting]);

  if (source.isLoading) {
    return (
      <section
        className={`${obsidianBrassTheme} ${stageStyles.page}`}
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
      className={`${obsidianBrassTheme} ${stageStyles.page}`}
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
            treatment="compact-form"
          />
        </div>
        <button
          ref={filtersButton}
          type="button"
          className={cardsCss.filtersButton}
          aria-expanded={isFilterOpen}
          aria-haspopup="dialog"
          onClick={() => setIsFilterOpen((open) => !open)}
        >
          <SlidersHorizontal className={cardsCss.chevron} aria-hidden="true" />
          <span>{filterCount > 0 ? `Filters (${filterCount})` : "Filters"}</span>
        </button>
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
          style={{ minWidth: "176px" }}
          onClick={() => setImportOpen(true)}
        >
          Import card
        </ActionButton>
        <ObsidianButton
          variant="framedGold"
          style={{ minWidth: "196px" }}
          onClick={() => void navigate("/open-play/custom-cards/new")}
        >
          <Plus size={19} aria-hidden="true" />
          Create card
        </ObsidianButton>
      </div>

      {chips.length > 0 && (
        <div className={cardsCss.chips} aria-label="Active filters" role="group">
          {chips.map((chip) => (
            <FilterChip
              key={chip.key}
              label={chip.label}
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
              {matches.map((card) => {
                const printings = getCardPrintings(card);
                const firstPrinting = printings[0]!;
                const setCode =
                  customSets.find((entry) => entry.id === firstPrinting.setId)
                    ?.code ?? null;
                return (
                  <CustomGalleryTile
                    key={card.id}
                    card={card}
                    printing={firstPrinting}
                    setCode={setCode}
                    apiOrigin={source.apiOrigin}
                    bearer={source.bearer}
                    selected={chosen?.id === card.id}
                    isCompact={isCompact}
                    onSelect={() => {
                      void setParams({ card: card.id, printing: null });
                      if (isCompact) setIsInspecting(true);
                    }}
                    onOpen={() =>
                      void navigate(`/open-play/custom-cards/${card.id}`)
                    }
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
            label="Custom card details"
            selectionKey={chosen.id}
            covered={isFilterOpen}
          >
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={chosen.id}
                initial={{ opacity: 0.4, y: 4 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0.4 }}
                transition={{ duration: 0.14, ease: m.ease.arrive }}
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
                  isLaunchingTest={isLaunchingTest}
                  onChoosePrinting={(p) => void setParams({ printing: p.id })}
                  onEdit={() =>
                    void navigate(`/open-play/custom-cards/${chosen.id}`)
                  }
                  onQuickTest={() => void handleQuickTest(chosen)}
                  onDuplicate={() => void handleDuplicate(chosen)}
                  onExportJson={() => handleExportJson(chosen)}
                  onExportPng={() => void handleExportPng(chosen, chosenPrinting)}
                  onDelete={() => void handleDelete(chosen)}
                />
              </motion.div>
            </AnimatePresence>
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
              query={query}
              facets={{
                formats: null,
                color: true,
                type: true,
                rarity: true,
                manaValue: true,
              }}
              sets={customSetOptions}
              customSetsOnly
              setsHeading="Custom Set"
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
          title={chosen.currentRevision.name}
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
            isLaunchingTest={isLaunchingTest}
            inDialog
            onChoosePrinting={(p) => void setParams({ printing: p.id })}
            onEdit={() => void navigate(`/open-play/custom-cards/${chosen.id}`)}
            onQuickTest={() => void handleQuickTest(chosen)}
            onDuplicate={() => void handleDuplicate(chosen)}
            onExportJson={() => handleExportJson(chosen)}
            onExportPng={() => void handleExportPng(chosen, chosenPrinting)}
            onDelete={() => void handleDelete(chosen)}
          />
        </Dialog>
      )}

      {isCompact && isFilterOpen && (
        <Dialog
          open={isFilterOpen}
          title="Filters"
          onClose={() => setIsFilterOpen(false)}
        >
          <CardFilters
            query={query}
            facets={{
              formats: null,
              color: true,
              type: true,
              rarity: true,
              manaValue: true,
            }}
            sets={customSetOptions}
            customSetsOnly
            setsHeading="Custom Set"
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

      <PatreonSupportModal
        open={patreonOpen}
        previewCard={patreonPreviewCard}
        onClose={() => setPatreonOpen(false)}
        onConnectPatreon={async () => {
          setPatreonOpen(false);
          void navigate("/collection/decks?account=supporter");
        }}
      />
    </section>
  );
}
