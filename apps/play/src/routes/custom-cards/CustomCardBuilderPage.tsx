import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type ReactElement,
} from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { useAtom } from "jotai";
import { usePageTitle } from "../../atoms/page-title";
import {
  Copy,
  ImagePlus,
  LoaderCircle,
  MoreVertical,
  Pencil,
  PenNib,
  Play,
  Plus,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  supportsNyxFrame,
  type CardFrameBorder,
  type CardFrameEffect,
  type CardFrameStyle,
  type CardSecurityStamp,
  type CardShowcaseFamily,
} from "@spellwake/card-renderer";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  MultiSelect,
  SelectMenu,
  isLongOptionList,
  SplitStageBackdrop,
  TextField,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  CUSTOM_CARD_COLORS,
  CUSTOM_CARD_FRAME_ACCENTS,
  CUSTOM_CARD_LAYOUTS,
  CUSTOM_CARD_RARITIES,
  PLAYTESTABLE_CUSTOM_CARD_LAYOUTS,
  TWO_FACE_CUSTOM_CARD_LAYOUTS,
  setRulesPluginSchema,
  type CustomCardColor,
  type CustomCardCompileResult,
  type CustomCardDeckUsageItem,
  type CustomCardFileV1,
  type CustomCardFrameAccent,
  type CustomCardLayout,
  type CustomCardRarity,
  type CustomTokenRule,
  type EngineHookRule,
  type KeywordMacroRule,
  type SetRulesPlugin,
} from "@spellwake/application-contracts";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { UnsavedChangesDialog } from "../../components/UnsavedChangesDialog";
import { exportPrintingPng } from "../../custom-cards/export-printing";
import { supportsOriginalFoil, updatePrintingStyle } from "../../custom-cards/card-printing";
import {
  ORIGINAL_FRAME_FOIL,
  parseBorderColor,
  visibleFinishLabel,
} from "../../cosmetics/card-foils";
import { embedMetadataInPng } from "../../custom-cards/codec";
import {
  hasActiveSetRulesPlugin,
  nextAvailableCollectorNumber,
} from "../../custom-cards/card-printing";
import {
  countSetRulesPluginEntries,
  extractUsedPluginRulesForFaces,
  mergeSetRulesPlugins,
  pruneOrphanedPluginRules,
  type PluginInspectableFace,
} from "../../custom-cards/set-plugin-utils";
import {
  createEmptyDraftFace,
  type StudioDraftFace,
  type VaultCard,
} from "../../custom-cards/studio-draft";
import { normalizeTypeLine } from "../../custom-cards/type-line";
import { normalizeOracleDashes } from "../../custom-cards/rich-text-markup";
import * as builderCss from "../builder/builder.css";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { CustomCardArtworkModal } from "./CustomCardArtworkModal";
import { CustomSetEditorDialog } from "./CustomSetEditorDialog";
import {
  CardRichTextEditor,
  ManaCostEditor,
  stripCardRichMarkup,
} from "./CardRichTextEditor";
import type { ImportedStudioCardPayload } from "./ImportCardModal";
import {
  CUSTOM_BORDER_COLORS,
  CUSTOM_FOIL_FINISHES,
  CUSTOM_FRAME_EFFECTS,
  CUSTOM_FRAME_STYLES,
  CUSTOM_SHOWCASE_FAMILIES,
  CUSTOM_SECURITY_STAMPS,
  DEFAULT_CUSTOM_SET,
  DEFAULT_PICKER_BUILTIN_ICON_ID,
  bakeAndSaveCustomCardFaces,
  buildCustomCardFrameInput,
  countCardsInCustomSet,
  createDefaultPrinting,
  createDefaultPrintingFromRevision,
  customCardPrintingsAtom,
  customSetIconDataUrl,
  customSetsAtom,
  deleteBakedCardsForCard,
  formatCustomCardDiagnostic,
  hydrateImportedPrintingAndSet,
  isFlippableTwoFaceLayout,
  processCustomSetSymbolImage,
  resolvePrintingFaceAccent,
  useCustomCardPreviewUrl,
  useResolvedCustomCardFaces,
  type BuiltinSetIconId,
  type CustomCardPrinting,
  type CustomSet,
} from "./custom-sets-store";
import {
  vaultCardToDraftFaces,
  type CustomCardsStudioSource,
} from "./custom-cards-types";
import {
  applyLayoutDefaultsToFace0,
  createDefaultSecondFace,
  getLayoutFaceGuide,
  getPreviewRotation,
  isDefaultSecondFace,
} from "./layout-guides";
import * as s from "./custom-cards.css";

const LAYOUT_LABELS: Record<CustomCardLayout, string> = {
  normal: "Normal",
  transform: "Transform",
  modal_dfc: "Modal DFC",
  adventure: "Adventure",
  omen: "Omen",
  split: "Split",
  room: "Room",
  aftermath: "Aftermath",
  flip: "Flip",
  planeswalker: "Planeswalker",
  saga: "Saga",
  class: "Class",
  case: "Case",
  mutate: "Mutate",
  prototype: "Prototype",
  leveler: "Leveler",
  station: "Station / Spacecraft",
  token: "Token",
  emblem: "Emblem",
  meld: "Meld",
  dungeon: "Dungeon",
  plane: "Plane (Planechase)",
  phenomenon: "Phenomenon",
  scheme: "Scheme (Archenemy)",
  conspiracy: "Conspiracy",
};

const RARITY_LABELS: Record<CustomCardRarity, string> = {
  common: "Common",
  uncommon: "Uncommon",
  rare: "Rare",
  mythic: "Mythic",
};

const ACCENT_LABELS: Record<CustomCardFrameAccent, string> = {
  auto: "Auto",
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
  gold: "Gold",
  artifact: "Artifact",
  colorless: "Colorless",
  land: "Land",
};

const NO_SET_VALUE = "__none__";
const CREATE_SET_VALUE = "__create_set__";
const EDIT_SET_VALUE = "__edit_set__";
const ADD_PRINTING_VALUE = "__add_printing__";

export function CustomCardBuilderPage({
  source,
  existingCard,
}: {
  source: CustomCardsStudioSource;
  existingCard: VaultCard | null;
}): ReactElement {
  const navigate = useNavigate();
  const location = useLocation();
  const navState = (location.state ?? null) as {
    importedCard?: ImportedStudioCardPayload;
    cardId?: string;
    revisionId?: string;
  } | null;
  const importedCard = navState?.importedCard ?? null;
  const [customSets, setCustomSets] = useAtom(customSetsAtom);
  const [printingsMap, setPrintingsMap] = useAtom(customCardPrintingsAtom);

  const [cardId, setCardId] = useState<string | null>(
    existingCard?.id ?? navState?.cardId ?? null,
  );
  const [revisionId, setRevisionId] = useState<string | null>(
    existingCard?.currentRevision.revisionId ?? navState?.revisionId ?? null,
  );
  const [layout, setLayout] = useState<CustomCardLayout>(
    existingCard?.currentRevision.layout ?? importedCard?.layout ?? "normal",
  );
  const [rarity, setRarity] = useState<CustomCardRarity>(
    existingCard?.currentRevision.rarity ?? importedCard?.rarity ?? "rare",
  );
  const [faces, setFaces] = useState<StudioDraftFace[]>(() =>
    existingCard
      ? vaultCardToDraftFaces(existingCard)
      : importedCard && importedCard.faces.length > 0
        ? importedCard.faces
        : [createEmptyDraftFace("Untitled Card")],
  );
  const hydratedCardIdRef = useRef<string | null>(
    existingCard?.id ?? navState?.cardId ?? null,
  );
  const [faceIndex, setFaceIndex] = useState<0 | 1>(0);
  const [manualPreviewRotation, setManualPreviewRotation] = useState<{
    key: string;
    rotation: 0 | 90 | 180 | 270;
  } | null>(null);

  const [printings, setPrintings] = useState<CustomCardPrinting[]>(() => {
    const initialCardId = existingCard?.id ?? navState?.cardId ?? null;
    if (initialCardId) {
      const saved = printingsMap[initialCardId];
      if (saved && saved.length > 0) return saved;
    }
    if (importedCard) {
      const { printing } = hydrateImportedPrintingAndSet({
        cardId: initialCardId ?? "imported",
        imported: importedCard,
        existingSets: customSets,
      });
      return [printing];
    }
    if (existingCard) {
      return [
        createDefaultPrintingFromRevision({
          cardId: existingCard.id,
          primaryPrinting: existingCard.currentRevision.primaryPrinting,
          visualFrameAccents: existingCard.currentRevision.visualFrameAccents,
          flavorTexts: existingCard.currentRevision.flavorTexts,
          artist: existingCard.currentRevision.art[0]?.artist ?? "",
        }),
      ];
    }
    const initialSetId = customSets[0]?.id ?? DEFAULT_CUSTOM_SET.id;
    const initialCollector = nextAvailableCollectorNumber({
      setId: initialSetId,
      printingsMap,
      currentCardId: null,
      currentPrintings: [],
      defaultSetId: initialSetId,
    });
    return [
      createDefaultPrinting({
        label: "Original",
        setId: initialSetId,
        collectorNumber: initialCollector,
      }),
    ];
  });
  const [activePrintingId, setActivePrintingId] = useState<string>(
    () => printings[0]!.id,
  );

  const [isDirty, setIsDirty] = useState(!existingCard && !importedCard);
  usePageTitle(faces[0]?.name.trim() || (cardId ? null : "New Custom Card"));

  // Hydrate when navigating directly to `/open-play/custom-cards/:cardId` and the vault finishes loading.
  useEffect(() => {
    if (!existingCard || hydratedCardIdRef.current === existingCard.id) return;
    hydratedCardIdRef.current = existingCard.id;
    setCardId(existingCard.id);
    setRevisionId(existingCard.currentRevision.revisionId);
    setLayout(existingCard.currentRevision.layout);
    setRarity(existingCard.currentRevision.rarity);
    setFaces(vaultCardToDraftFaces(existingCard));
    const saved = printingsMap[existingCard.id];
    const nextPrintings =
      saved && saved.length > 0
        ? saved
        : importedCard
          ? [
              hydrateImportedPrintingAndSet({
                cardId: existingCard.id,
                imported: importedCard,
                existingSets: customSets,
              }).printing,
            ]
          : [
              createDefaultPrintingFromRevision({
                cardId: existingCard.id,
                primaryPrinting: existingCard.currentRevision.primaryPrinting,
                visualFrameAccents:
                  existingCard.currentRevision.visualFrameAccents,
                flavorTexts: existingCard.currentRevision.flavorTexts,
                artist: existingCard.currentRevision.art[0]?.artist ?? "",
              }),
            ];
    setPrintings(nextPrintings);
    setActivePrintingId(nextPrintings[0]!.id);
    setIsDirty(false);
  }, [existingCard, printingsMap, importedCard, customSets]);
  const [isSaving, setIsSaving] = useState(false);
  const [pane, setPane] = useState<"inspector" | "deck" | "search">("inspector");
  const [isPlaytesting, setIsPlaytesting] = useState(false);
  const [isCompiling, setIsCompiling] = useState(false);
  const [compileFailed, setCompileFailed] = useState(false);
  const [showCompileSpinner, setShowCompileSpinner] = useState(false);
  const [isStandardizing, setIsStandardizing] = useState(false);
  const [compileReport, setCompileReport] =
    useState<CustomCardCompileResult | null>(null);
  const [artworkModalState, setArtworkModalState] = useState<{
    open: boolean;
    previewUrl: string | null;
    sourceBlob: Blob | null;
    initialCropX: number;
    initialCropY: number;
    initialZoom: number;
  }>({
    open: false,
    previewUrl: null,
    sourceBlob: null,
    initialCropX: 0,
    initialCropY: 0,
    initialZoom: 1,
  });
  const [leaveConfirmOpen, setLeaveConfirmOpen] = useState(false);
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false);

  // Custom Set create/edit modal state
  const [newSetOpen, setNewSetOpen] = useState(false);
  const [editingSetId, setEditingSetId] = useState<string | null>(null);
  const [newSetName, setNewSetName] = useState("");
  const [newSetCode, setNewSetCode] = useState("");
  const [newSetIconKind, setNewSetIconKind] = useState<"builtin" | "upload">(
    "builtin",
  );
  const [newSetBuiltinIcon, setNewSetBuiltinIcon] =
    useState<BuiltinSetIconId>(DEFAULT_PICKER_BUILTIN_ICON_ID);
  const [newSetUploadedIcon, setNewSetUploadedIcon] = useState<string | null>(
    null,
  );
  const [newSetCreatureTypes, setNewSetCreatureTypes] = useState<string[]>([]);
  const [newSetCustomSubtypes, setNewSetCustomSubtypes] = useState<string[]>([]);
  const [newSetCustomTokens, setNewSetCustomTokens] = useState<
    CustomTokenRule[]
  >([]);
  const [newSetKeywordMacros, setNewSetKeywordMacros] = useState<
    KeywordMacroRule[]
  >([]);
  const [newSetEngineHooks, setNewSetEngineHooks] = useState<EngineHookRule[]>(
    [],
  );
  const [unplayableDeckRemoval, setUnplayableDeckRemoval] = useState<{
    decks: CustomCardDeckUsageItem[];
    skipRedirect: boolean;
    navigateAfter: boolean;
  } | null>(null);

  const lastFocusedFieldRef = useRef<"mana" | "rules">("rules");
  const artUploadInputRef = useRef<HTMLInputElement | null>(null);
  const pendingPruneSourceSetIdsRef = useRef<Set<string>>(new Set());

  const availableSets = useMemo(
    () => (customSets.length > 0 ? customSets : [DEFAULT_CUSTOM_SET]),
    [customSets],
  );
  const activePrinting =
    printings.find((p) => p.id === activePrintingId) ?? printings[0]!;
  const activeSet =
    availableSets.find((entry) => entry.id === activePrinting.setId) ??
    availableSets[0] ??
    null;

  const isTwoFaced = TWO_FACE_CUSTOM_CARD_LAYOUTS.has(layout);
  const isFlippable = isFlippableTwoFaceLayout(layout);
  const faceTabLabels: readonly [string, string] =
    layout === "adventure"
      ? ["Creature", "Adventure"]
      : layout === "omen"
        ? ["Creature", "Omen"]
        : layout === "split"
          ? ["Left", "Right"]
          : layout === "room"
            ? ["Left Door", "Right Door"]
            : layout === "aftermath"
              ? ["Top", "Aftermath"]
              : layout === "flip"
                ? ["Top", "Flipped"]
                : ["Front", "Back"];
  const activeFace = faces[faceIndex] ?? faces[0]!;

  // Ensure 2 faces exist when switching to a DFC/adventure/split/room/omen/aftermath/flip layout
  useEffect(() => {
    if (isTwoFaced && faces.length < 2) {
      setFaces((prev) => [...prev, createDefaultSecondFace(layout)]);
    } else if (!isTwoFaced && faces.length > 1) {
      setFaces((prev) => [prev[0]!]);
      setFaceIndex(0);
    }
  }, [isTwoFaced, layout, faces.length]);

  const handleLayoutChange = useCallback(
    (nextLayout: CustomCardLayout) => {
      const nextIsTwoFaced = TWO_FACE_CUSTOM_CARD_LAYOUTS.has(nextLayout);
      setLayout(nextLayout);
      setPrintings((prev) => prev.map((p) => updatePrintingStyle(p, {}, nextLayout)));
      setFaces((prev) => {
        const nextFace0 = applyLayoutDefaultsToFace0(
          prev[0] ?? createEmptyDraftFace("Untitled Card"),
          nextLayout,
        );
        if (!nextIsTwoFaced) {
          return [nextFace0];
        }
        const existingSecond = prev[1];
        const nextFace1 = isDefaultSecondFace(existingSecond)
          ? createDefaultSecondFace(nextLayout)
          : existingSecond!;
        return [nextFace0, nextFace1];
      });
      if (!nextIsTwoFaced) {
        setFaceIndex(0);
      }
      setIsDirty(true);
    },
    [],
  );

  const updateFace = useCallback(
    (patch: Partial<StudioDraftFace>) => {
      setFaces((prev) =>
        prev.map((face, idx) =>
          idx === faceIndex ? { ...face, ...patch } : face,
        ),
      );
      setIsDirty(true);
    },
    [faceIndex],
  );

  const updateActivePrinting = useCallback(
    (patch: Partial<CustomCardPrinting>) => {
      setPrintings((prev) =>
        prev.map((p) => (p.id === activePrinting.id ? updatePrintingStyle(p, patch, layout) : p)),
      );
      setIsDirty(true);
    },
    [activePrinting.id, layout],
  );

  // Live Stage 1 + Stage 2 compilation as rules or set plugin change
  const activeSetPlugin = hasActiveSetRulesPlugin(activeSet?.rulesPlugin)
    ? activeSet.rulesPlugin
    : undefined;
  const compileInput = useMemo(
    () => ({
      layout,
      rarity,
      faces: faces.map((f) => ({
        name: f.name || "Untitled Card",
        manaCost: f.manaCost,
        typeLine: normalizeTypeLine(f.typeLine) || "Card",
        oracleText: normalizeOracleDashes(stripCardRichMarkup(f.oracleText)),
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
      ...(activeSetPlugin ? { setPlugin: activeSetPlugin } : {}),
    }),
    [layout, rarity, faces, activeSetPlugin],
  );
  const compileKey = JSON.stringify(compileInput);
  const latestFaces = useRef(faces);
  latestFaces.current = faces;
  const compileKeyRef = useRef(compileKey);
  compileKeyRef.current = compileKey;

  useEffect(() => {
    if (!isDirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [isDirty]);

  useEffect(() => {
    let alive = true;
    const timer = window.setTimeout(() => {
      setIsCompiling(true);
      setCompileFailed(false);
      void source
        .compile(JSON.parse(compileKey))
        .then((res) => {
          if (alive) {
            if (res === null) {
              setCompileFailed(true);
            } else {
              setCompileReport(res);
              setCompileFailed(false);
            }
            setIsCompiling(false);
          }
        })
        .catch(() => {
          if (alive) {
            setCompileFailed(true);
            setIsCompiling(false);
          }
        });
    }, 320);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [compileKey, source]);

  // Only show the header compile spinner on initial load or if a compile takes >400ms,
  // so fast keystroke compiles never flash or flicker the UI.
  useEffect(() => {
    if (!isCompiling) {
      setShowCompileSpinner(false);
      return;
    }
    if (compileReport === null) {
      setShowCompileSpinner(true);
      return;
    }
    const timer = window.setTimeout(() => setShowCompileSpinner(true), 400);
    return () => window.clearTimeout(timer);
  }, [isCompiling, compileReport]);

  const resolvedFaces = useResolvedCustomCardFaces(
    faces,
    source.apiOrigin,
    source.bearer,
  );
  const rawPrintingArt = activePrinting.artDataUrls[faceIndex] ?? null;
  const safePrintingArt =
    rawPrintingArt && !rawPrintingArt.startsWith("blob:")
      ? rawPrintingArt
      : null;
  const resolvedArtUrl =
    safePrintingArt ?? resolvedFaces[faceIndex]?.artUrl ?? null;

  const derivedSetTotal = useMemo(
    () =>
      String(
        countCardsInCustomSet(
          activePrinting.setId ?? activeSet?.id ?? null,
          source.cards,
          printingsMap,
          cardId,
        ),
      ),
    [activePrinting.setId, activeSet?.id, source.cards, printingsMap, cardId],
  );

  const effectiveActivePrinting = useMemo<CustomCardPrinting>(
    () => ({
      ...activePrinting,
      collectorTotal: derivedSetTotal,
      collectorLanguage: "EN",
      collectorCopyright: "Spellwake",
    }),
    [activePrinting, derivedSetTotal],
  );

  const frontFrameInput = useMemo(
    () =>
      buildCustomCardFrameInput({
        layout,
        rarity,
        faces: resolvedFaces,
        faceIndex: 0,
        printing: effectiveActivePrinting,
        setCode: activeSet?.code ?? null,
        customSet: activeSet,
      }),
    [layout, rarity, resolvedFaces, effectiveActivePrinting, activeSet],
  );
  const backFrameInput = useMemo(
    () =>
      isFlippable
        ? buildCustomCardFrameInput({
            layout,
            rarity,
            faces: resolvedFaces,
            faceIndex: 1,
            printing: effectiveActivePrinting,
            setCode: activeSet?.code ?? null,
            customSet: activeSet,
          })
        : null,
    [
      isFlippable,
      layout,
      rarity,
      resolvedFaces,
      effectiveActivePrinting,
      activeSet,
    ],
  );
  const frameInput =
    faceIndex === 1 && backFrameInput ? backFrameInput : frontFrameInput;
  const frontPreviewUrl = useCustomCardPreviewUrl(frontFrameInput, 150);
  const backPreviewUrl = useCustomCardPreviewUrl(backFrameInput, 150);
  const nyxAvailable = supportsNyxFrame(frameInput);
  const frameTreatments = CUSTOM_FRAME_EFFECTS.filter(
    (effect) => effect.value !== "nyxtouched" || nyxAvailable,
  );

  const hasRulesText = faces.some(
    (f) => stripCardRichMarkup(f.oracleText).trim().length > 0,
  );
  const canStandardize =
    hasRulesText ||
    (compileReport !== null && !compileReport.stage2Playable);

  const collectRemainingFacesInSet = (
    sourceSetId: string,
    nextCardPrintings: readonly CustomCardPrinting[],
  ): Array<readonly PluginInspectableFace[]> => {
    const defaultSetId = availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id;
    const remaining: Array<readonly PluginInspectableFace[]> = [];
    // If this card still has any printing in sourceSetId, its faces still belong there.
    const currentCardStaysInSource = nextCardPrintings.some(
      (p) => (p.setId ?? defaultSetId) === sourceSetId,
    );
    if (currentCardStaysInSource) {
      remaining.push(faces);
    }
    for (const card of source.cards) {
      if (card.id === cardId || card.archivedAt) continue;
      const cardPrintings = printingsMap[card.id];
      const inSource =
        cardPrintings && cardPrintings.length > 0
          ? cardPrintings.some(
              (p) => (p.setId ?? defaultSetId) === sourceSetId,
            )
          : sourceSetId === defaultSetId;
      if (inSource) {
        remaining.push(card.currentRevision.faces);
      }
    }
    return remaining;
  };

  const pruneOrphanedRulesForSetIds = (
    sourceSetIds: Iterable<string>,
    nextCardPrintings: readonly CustomCardPrinting[],
    movedCardFaces: readonly PluginInspectableFace[],
  ) => {
    const ids = new Set(sourceSetIds);
    if (ids.size === 0) return;
    setCustomSets((prev) => {
      const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
      return base.map((entry) => {
        if (!ids.has(entry.id) || !entry.rulesPlugin) return entry;
        const remainingFaces = collectRemainingFacesInSet(
          entry.id,
          nextCardPrintings,
        );
        const pruned = pruneOrphanedPluginRules({
          sourcePlugin: entry.rulesPlugin,
          movedCardFaces,
          remainingCardsFaces: remainingFaces,
        });
        const { rulesPlugin: _old, ...rest } = entry;
        return pruned ? { ...rest, rulesPlugin: pruned } : rest;
      });
    });
  };

  const carryOverPluginRulesToSet = (targetSetId: string | null) => {
    if (!targetSetId || !activeSet || activeSet.id === targetSetId) return;
    const sourceSetId = activeSet.id;
    // Defer orphan pruning of sourceSetId until Save succeeds so discarding unsaved changes
    // never strips rules from the card's previously saved set.
    pendingPruneSourceSetIdsRef.current.add(sourceSetId);
    const used = extractUsedPluginRulesForFaces(activeSet.rulesPlugin, faces);
    if (!used) return;
    const targetSet = availableSets.find((entry) => entry.id === targetSetId);
    const mergedCount = countSetRulesPluginEntries(used);
    setCustomSets((prev) => {
      const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
      return base.map((entry) =>
        entry.id === targetSetId
          ? {
              ...entry,
              rulesPlugin: mergeSetRulesPlugins(entry.rulesPlugin, used),
            }
          : entry,
      );
    });
    if (targetSet) {
      toast.info(
        `Carried over ${mergedCount} ${mergedCount === 1 ? "set rule" : "set rules"} to ${targetSet.name}.`,
      );
    }
  };

  const handleStandardize = async () => {
    if (isStandardizing || !canStandardize) return;
    const sentOracleTexts = faces.map((f) => f.oracleText);
    const sentTargetSetId = activeSet?.id ?? DEFAULT_CUSTOM_SET.id;
    const sentCompileKey = compileKey;
    setIsStandardizing(true);
    try {
      const res = await source.standardize(compileInput);
      if (!res.ok) {
        toast.error(res.message);
        return;
      }
      const { data } = res;
      if (data.status === "failed") {
        toast.error(
          data.failureReason ??
            "Could not standardize phrasing into a playable card.",
        );
        return;
      }
      if (data.suggestedSetPlugin) {
        const incomingPlugin = data.suggestedSetPlugin;
        let updatedSet = false;
        setCustomSets((prev) => {
          const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
          return base.map((entry) => {
            if (entry.id !== sentTargetSetId) return entry;
            updatedSet = true;
            return {
              ...entry,
              rulesPlugin: mergeSetRulesPlugins(
                entry.rulesPlugin,
                incomingPlugin,
                { preferIncoming: true },
              ),
            };
          });
        });
        if (!updatedSet) {
          toast.info("Target custom set was removed before the plugin could be saved.");
          return;
        }
        if (data.changed) {
          const canApplyFaces = compileKeyRef.current === sentCompileKey;
          if (canApplyFaces) {
            setFaces((prev) =>
              prev.map((face, idx) => {
                const updated = data.faces[idx];
                if (!updated) return face;
                if (face.oracleText !== sentOracleTexts[idx]) return face;
                return {
                  ...face,
                  name: updated.name,
                  manaCost: updated.manaCost ?? "",
                  typeLine: updated.typeLine,
                  oracleText: updated.oracleText,
                };
              }),
            );
            setIsDirty(true);
          }
        }
        if (data.compileReport && compileKeyRef.current === sentCompileKey) {
          setCompileReport(data.compileReport);
        }
        toast.success(
          data.pluginSummary ??
            "Updated set Rules Engine Plugin — card is now playable.",
        );
        return;
      }
      if (!data.changed) {
        if (data.compileReport) {
          setCompileReport(data.compileReport);
        }
        toast.info("Rules phrasing is already standardized.");
        return;
      }
      // Apply the response only to faces whose rules still match what we sent.
      const current = latestFaces.current;
      const next = current.map((face, idx) => {
        const updated = data.faces[idx];
        if (!updated || face.oracleText !== sentOracleTexts[idx] ||
            updated.oracleText === face.oracleText) return face;
        return { ...face, oracleText: updated.oracleText };
      });
      if (next.some((face, idx) => face !== current[idx])) {
        setFaces(next);
        if (data.compileReport && compileKeyRef.current === sentCompileKey) {
          setCompileReport(data.compileReport);
        }
        setIsDirty(true);
        toast.success("Standardized rules phrasing.");
      }
    } finally {
      setIsStandardizing(false);
    }
  };

  const openCreateSetModal = () => {
    setEditingSetId(null);
    setNewSetName("");
    setNewSetCode("");
    setNewSetIconKind("builtin");
    setNewSetBuiltinIcon(DEFAULT_PICKER_BUILTIN_ICON_ID);
    setNewSetUploadedIcon(null);
    setNewSetCreatureTypes([]);
    setNewSetCustomSubtypes([]);
    setNewSetCustomTokens([]);
    setNewSetKeywordMacros([]);
    setNewSetEngineHooks([]);
    setNewSetOpen(true);
  };

  const openEditSetModal = (target: CustomSet) => {
    setEditingSetId(target.id);
    setNewSetName(target.name);
    setNewSetCode(target.code);
    setNewSetIconKind(target.iconKind);
    setNewSetBuiltinIcon(target.builtinIconId);
    setNewSetUploadedIcon(target.uploadedIconDataUrl);
    setNewSetCreatureTypes(target.rulesPlugin?.creatureTypes ?? []);
    setNewSetCustomSubtypes(target.rulesPlugin?.customSubtypes ?? []);
    setNewSetCustomTokens(target.rulesPlugin?.customTokens ?? []);
    setNewSetKeywordMacros(target.rulesPlugin?.keywordMacros ?? []);
    setNewSetEngineHooks(target.rulesPlugin?.engineHooks ?? []);
    setNewSetOpen(true);
  };

  const buildDraftRulesPlugin = (): {
    ok: true;
    plugin: SetRulesPlugin | undefined;
  } | { ok: false; message: string } => {
    const creatureTypes = [...newSetCreatureTypes];
    const customTokens = newSetCustomTokens
      .map((tok) => ({
        name: tok.name.trim(),
        definition: tok.definition.trim(),
        ...(tok.description?.trim()
          ? { description: tok.description.trim() }
          : {}),
      }))
      .filter((tok) => tok.name.length > 0 && tok.definition.length > 0);
    const keywordMacros = newSetKeywordMacros
      .map((m) => ({
        keyword: m.keyword.trim(),
        parameter: m.parameter?.trim() || null,
        expansion: m.expansion.trim(),
        inline: Boolean(m.inline),
        ...(m.description?.trim() ? { description: m.description.trim() } : {}),
      }))
      .filter((m) => m.keyword.length > 0 && m.expansion.length > 0);
    const engineHooks = newSetEngineHooks
      .map((hook) =>
        hook.kind === "spliceOntoActivatedAbility"
          ? {
              ...hook,
              keyword: hook.keyword.trim(),
              sourceSubtype: hook.sourceSubtype.trim(),
              ...(hook.description?.trim()
                ? { description: hook.description.trim() }
                : { description: null }),
            }
          : hook.kind === "tableActionTrigger"
            ? {
                ...hook,
                clausePrefix: hook.clausePrefix.trim(),
                effectOracle: hook.effectOracle.trim(),
                ...(hook.description?.trim()
                  ? { description: hook.description.trim() }
                  : { description: null }),
              }
            : {
                ...hook,
                clausePrefix: hook.clausePrefix.trim(),
                matchCardType: hook.matchCardType?.trim() || null,
                ...(hook.description?.trim()
                  ? { description: hook.description.trim() }
                  : { description: null }),
              },
      )
      .filter((hook) =>
        hook.kind === "spliceOntoActivatedAbility"
          ? hook.keyword.length > 0 || hook.sourceSubtype.length > 0
          : hook.kind === "tableActionTrigger"
            ? hook.clausePrefix.length > 0 || hook.effectOracle.length > 0
            : hook.clausePrefix.length > 0,
      );
    const customSubtypes = newSetCustomSubtypes
      .map((s) => s.trim())
      .filter((s) => s.length > 0)
      .slice(0, 64);
    if (
      creatureTypes.length === 0 &&
      customSubtypes.length === 0 &&
      customTokens.length === 0 &&
      keywordMacros.length === 0 &&
      engineHooks.length === 0
    ) {
      return { ok: true, plugin: undefined };
    }
    const parsed = setRulesPluginSchema.safeParse({
      creatureTypes,
      customSubtypes,
      customTokens,
      keywordMacros,
      engineHooks,
    });
    if (!parsed.success) {
      return {
        ok: false,
        message:
          parsed.error.issues[0]?.message ??
          "Invalid Rules Engine Plugin entry.",
      };
    }
    return { ok: true, plugin: parsed.data };
  };

  const handleSetIconUpload = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      const processedMask = await processCustomSetSymbolImage(file);
      setNewSetUploadedIcon(processedMask);
      setNewSetIconKind("upload");
    } catch {
      toast.error("Could not process that icon image.");
    }
  };

  const handleSaveCustomSet = () => {
    const trimmedName = newSetName.trim();
    const trimmedCode = newSetCode
      .trim()
      .toUpperCase()
      .replace(/[^A-Z0-9]/g, "")
      .slice(0, 5);
    if (!trimmedName || !trimmedCode) {
      toast.error("Enter a set name and set code.");
      return;
    }
    const pluginRes = buildDraftRulesPlugin();
    if (!pluginRes.ok) {
      toast.error(pluginRes.message);
      return;
    }
    const rulesPlugin = pluginRes.plugin;
    if (editingSetId) {
      const updated: CustomSet = {
        id: editingSetId,
        name: trimmedName,
        code: trimmedCode,
        iconKind: newSetIconKind,
        builtinIconId: newSetBuiltinIcon,
        uploadedIconDataUrl: newSetUploadedIcon,
        ...(rulesPlugin ? { rulesPlugin } : {}),
      };
      setCustomSets((prev) => {
        const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
        return base.map((entry) => (entry.id === editingSetId ? updated : entry));
      });
      setNewSetOpen(false);
      setEditingSetId(null);
      toast.success(`Updated set ${updated.name} (${updated.code}).`);
      return;
    }
    const sourceSetId = activeSet?.id ?? null;
    if (sourceSetId) {
      pendingPruneSourceSetIdsRef.current.add(sourceSetId);
    }
    const carriedRules = extractUsedPluginRulesForFaces(
      activeSet?.rulesPlugin,
      faces,
    );
    const mergedCreatedPlugin = carriedRules
      ? mergeSetRulesPlugins(rulesPlugin, carriedRules)
      : rulesPlugin;
    const created: CustomSet = {
      id: crypto.randomUUID(),
      name: trimmedName,
      code: trimmedCode,
      iconKind: newSetIconKind,
      builtinIconId: newSetBuiltinIcon,
      uploadedIconDataUrl: newSetUploadedIcon,
      ...(mergedCreatedPlugin ? { rulesPlugin: mergedCreatedPlugin } : {}),
    };
    setCustomSets((prev) => {
      const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
      return [...base, created];
    });
    updateActivePrinting({
      setId: created.id,
      collectorNumber: nextAvailableCollectorNumber({
        setId: created.id,
        printingsMap,
        currentCardId: cardId,
        currentPrintings: printings,
        excludePrintingId: activePrinting.id,
        defaultSetId: availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id,
      }),
    });
    setNewSetName("");
    setNewSetCode("");
    setNewSetUploadedIcon(null);
    setNewSetIconKind("builtin");
    setNewSetCreatureTypes([]);
    setNewSetCustomSubtypes([]);
    setNewSetCustomTokens([]);
    setNewSetKeywordMacros([]);
    setNewSetEngineHooks([]);
    setNewSetOpen(false);
    toast.success(`Created custom set ${created.name} (${created.code}).`);
  };

  const handleAddPrinting = () => {
    const nextNum = nextAvailableCollectorNumber({
      setId: activePrinting.setId,
      printingsMap,
      currentCardId: cardId,
      currentPrintings: printings,
      defaultSetId: availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id,
    });
    const created = createDefaultPrinting({
      label: `Printing ${printings.length + 1}`,
      setId: activePrinting.setId,
      collectorNumber: nextNum,
      ...(activePrinting.collectorTotal !== undefined
        ? { collectorTotal: activePrinting.collectorTotal }
        : {}),
      ...(activePrinting.collectorLanguage !== undefined
        ? { collectorLanguage: activePrinting.collectorLanguage }
        : {}),
      ...(activePrinting.collectorCopyright !== undefined
        ? { collectorCopyright: activePrinting.collectorCopyright }
        : {}),
      finish: activePrinting.finish,
      frameAccent: activePrinting.frameAccent,
      frameAccents: [
        resolvePrintingFaceAccent(activePrinting, 0, faces[0]?.frameAccent ?? "auto"),
        resolvePrintingFaceAccent(activePrinting, 1, faces[1]?.frameAccent ?? "auto"),
      ],
      frameStyle: activePrinting.frameStyle ?? "modern",
      borderColor: activePrinting.borderColor ?? "black",
      ...(activePrinting.frameEffects
        ? { frameEffects: [...activePrinting.frameEffects] }
        : {}),
      ...(activePrinting.securityStamp !== undefined
        ? { securityStamp: activePrinting.securityStamp }
        : {}),
      showcaseFamily: activePrinting.showcaseFamily ?? null,
      flavorTexts: [...activePrinting.flavorTexts] as [string, string],
      artist: activePrinting.artist,
      artDataUrls: [...activePrinting.artDataUrls] as [
        string | null,
        string | null,
      ],
    });
    setPrintings((prev) => [...prev, created]);
    setActivePrintingId(created.id);
    setIsDirty(true);
  };

  const handleRemovePrinting = (id: string) => {
    if (printings.length <= 1) return;
    const removed = printings.find((p) => p.id === id);
    if (removed) {
      const defaultSetId = availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id;
      pendingPruneSourceSetIdsRef.current.add(removed.setId ?? defaultSetId);
    }
    const next = printings.filter((p) => p.id !== id);
    setPrintings(next);
    if (activePrintingId === id && next[0]) {
      setActivePrintingId(next[0].id);
    }
    setIsDirty(true);
  };

  const handleSave = async (options?: {
    skipRedirect?: boolean;
    confirmRemoveFromDecks?: boolean;
    navigateAfter?: boolean;
  }): Promise<string | null> => {
    setIsSaving(true);
    const primaryPrinting = printings[0]!;
    const preparedFaces = faces.map((f) => ({
      name: f.name.trim() || "Untitled Card",
      manaCost: f.manaCost,
      typeLine: normalizeTypeLine(f.typeLine) || "Card",
      oracleText: normalizeOracleDashes(f.oracleText),
      power: f.power,
      toughness: f.toughness,
      loyalty: f.loyalty,
      defense: f.defense,
      colorIndicator: f.colorIndicator,
    }));

    if (cardId && !options?.confirmRemoveFromDecks) {
      const checked = await source.compile({
        layout,
        rarity,
        faces: preparedFaces,
        ...(activeSetPlugin ? { setPlugin: activeSetPlugin } : {}),
      });
      if (checked) {
        setCompileReport(checked);
      }
      if (checked && !checked.stage2Playable) {
        const affectedDecks = await source.listCardDecks(cardId);
        if (affectedDecks.length > 0) {
          setIsSaving(false);
          setLeaveConfirmOpen(false);
          setUnplayableDeckRemoval({
            decks: affectedDecks,
            skipRedirect: Boolean(options?.skipRedirect),
            navigateAfter: Boolean(options?.navigateAfter),
          });
          return null;
        }
      }
    }

    const res = await source.saveCard({
      cardId,
      expectedRevisionId: revisionId,
      layout,
      rarity,
      faces: preparedFaces,
      primaryPrinting: { finish: primaryPrinting.finish, frameStyle: primaryPrinting.frameStyle ?? "modern" },
      visualFrameAccents: faces.map((f, idx) =>
        resolvePrintingFaceAccent(
          primaryPrinting,
          idx === 1 ? 1 : 0,
          f.frameAccent,
        ),
      ),
      flavorTexts: faces.map(
        (f, idx) =>
          (primaryPrinting.flavorTexts[idx] || f.flavorText || "").trim() ||
          null,
      ),
      collectorNote: activeSet
        ? `${activeSet.code.toUpperCase()} #${primaryPrinting.collectorNumber}`
        : null,
      art: faces
        .map((f, idx) => {
          if (f.artBase64 && f.artMimeType) {
            return {
              faceIndex: idx,
              mimeType: f.artMimeType,
              artBase64: f.artBase64,
              artist: (primaryPrinting.artist || f.artist).trim() || null,
              cropX: f.cropX,
              cropY: f.cropY,
              zoom: f.zoom,
            };
          }
          if (f.copyFromRevisionId) {
            return {
              faceIndex: idx,
              copyFromRevisionId: f.copyFromRevisionId,
              artist: (primaryPrinting.artist || f.artist).trim() || null,
              cropX: f.cropX,
              cropY: f.cropY,
              zoom: f.zoom,
            };
          }
          return null;
        })
        .filter((item): item is NonNullable<typeof item> => item !== null),
      ...(activeSetPlugin ? { setPlugin: activeSetPlugin } : {}),
      ...(options?.confirmRemoveFromDecks
        ? { confirmRemoveFromDecks: true }
        : {}),
    });
    setIsSaving(false);

    if (!res.ok) {
      if (res.unplayableInDecks && cardId && !options?.confirmRemoveFromDecks) {
        const affectedDecks = await source.listCardDecks(cardId);
        if (affectedDecks.length > 0) {
          setLeaveConfirmOpen(false);
          setUnplayableDeckRemoval({
            decks: affectedDecks,
            skipRedirect: Boolean(options?.skipRedirect),
            navigateAfter: Boolean(options?.navigateAfter),
          });
          return null;
        }
      }
      toast.error(res.message);
      return null;
    }

    setCardId(res.cardId);
    setRevisionId(res.revisionId);
    setCompileReport(res.compile);
    setFaces((prev) =>
      prev.map((face) =>
        face.artBase64 || face.copyFromRevisionId
          ? {
              ...face,
              artBase64: null,
              artMimeType: null,
              copyFromRevisionId: res.revisionId,
            }
          : face,
      ),
    );
    const sanitizedPrintings = printings.map((p) => ({
      ...p,
      collectorTotal: String(
        countCardsInCustomSet(
          p.setId ?? activeSet?.id ?? null,
          source.cards,
          printingsMap,
          res.cardId,
        ),
      ),
      collectorLanguage: "EN",
      collectorCopyright: "Spellwake",
      artDataUrls: [
        p.artDataUrls[0] && !p.artDataUrls[0].startsWith("blob:")
          ? p.artDataUrls[0]
          : null,
        p.artDataUrls[1] && !p.artDataUrls[1].startsWith("blob:")
          ? p.artDataUrls[1]
          : null,
      ] as [string | null, string | null],
    }));
    setPrintingsMap((prev) => ({
      ...prev,
      [res.cardId]: sanitizedPrintings,
    }));
    if (pendingPruneSourceSetIdsRef.current.size > 0) {
      const pendingIds = Array.from(pendingPruneSourceSetIdsRef.current);
      pendingPruneSourceSetIdsRef.current.clear();
      const movedFaces: PluginInspectableFace[] = [
        ...(existingCard?.currentRevision.faces ?? []),
        ...faces,
      ];
      pruneOrphanedRulesForSetIds(pendingIds, sanitizedPrintings, movedFaces);
    }
    // Automatically bake and persist the rendered card face image(s) for this revision
    // so Gallery, Inspector, and Live Matches use the saved image until edited again.
    void bakeAndSaveCustomCardFaces({
      cardId: res.cardId,
      revisionId: res.revisionId,
      layout,
      rarity,
      faces: resolvedFaces,
      printing: sanitizedPrintings[0] ?? primaryPrinting,
      customSet: availableSets.find((set) => set.id === primaryPrinting.setId) ?? availableSets[0] ?? null,
      apiOrigin: source.apiOrigin,
      bearer: source.bearer,
    });
    setIsDirty(false);
    const removedCount = res.removedFromDecks?.length ?? 0;
    if (removedCount > 0) {
      toast.success(
        `Custom card saved and removed from ${removedCount} ${removedCount === 1 ? "deck" : "decks"}.`,
      );
    } else {
      toast.success("Custom card saved.");
    }
    if (options?.navigateAfter) {
      void navigate("/open-play/custom-cards");
    } else if (!existingCard && !options?.skipRedirect) {
      void navigate(`/open-play/custom-cards/${res.cardId}`, { replace: true });
    }
    return res.revisionId;
  };

  const buildCardFile = (): CustomCardFileV1 => {
    const primaryPrinting = effectiveActivePrinting;
    const usedPlugin = extractUsedPluginRulesForFaces(
      activeSet?.rulesPlugin,
      resolvedFaces,
    );
    return {
      schema: "spellwake-custom-card-v1",
      layout,
      rarity,
      collectorNote: activeSet
        ? `${activeSet.code.toUpperCase()} #${primaryPrinting.collectorNumber}`
        : null,
      finish: primaryPrinting.finish,
      frameStyle: primaryPrinting.frameStyle ?? "modern",
      borderColor: primaryPrinting.borderColor ?? "black",
      ...(primaryPrinting.frameEffects && primaryPrinting.frameEffects.length > 0
        ? { frameEffects: primaryPrinting.frameEffects }
        : {}),
      ...(primaryPrinting.securityStamp && primaryPrinting.securityStamp !== "auto"
        ? { securityStamp: primaryPrinting.securityStamp }
        : {}),
      showcaseFamily: primaryPrinting.showcaseFamily ?? null,
      setCode: activeSet?.code ? activeSet.code.toUpperCase() : null,
      collectorNumber: primaryPrinting.collectorNumber?.trim() || null,
      ...(primaryPrinting.collectorTotal?.trim()
        ? { collectorTotal: primaryPrinting.collectorTotal.trim() }
        : {}),
      ...(primaryPrinting.collectorLanguage?.trim()
        ? { collectorLanguage: primaryPrinting.collectorLanguage.trim().toUpperCase() }
        : {}),
      ...(primaryPrinting.collectorCopyright?.trim()
        ? { collectorCopyright: primaryPrinting.collectorCopyright.trim() }
        : {}),
      setSymbolIconId:
        activeSet?.iconKind === "builtin" ? activeSet.builtinIconId : null,
      ...(usedPlugin ? { rulesPlugin: usedPlugin } : {}),
      faces: resolvedFaces.map((f, idx) => {
        const faceIdx: 0 | 1 = idx === 1 ? 1 : 0;
        const candidateUrl =
          primaryPrinting.artDataUrls[faceIdx] ?? f.artUrl ?? null;
        const validArtDataUrl =
          candidateUrl &&
          candidateUrl.length <= 180_000 &&
          /^data:image\/(webp|png);base64,[A-Za-z0-9+/=]+$/.test(candidateUrl)
            ? candidateUrl
            : null;
        const artistName = (primaryPrinting.artist || f.artist).trim() || null;
        return {
          name: f.name.trim() || "Untitled Card",
          ...(f.flavorName?.trim() ? { flavorName: f.flavorName.trim() } : {}),
          manaCost: f.manaCost,
          typeLine: normalizeTypeLine(f.typeLine) || "Card",
          oracleText: normalizeOracleDashes(f.oracleText),
          power: f.power,
          toughness: f.toughness,
          loyalty: f.loyalty,
          defense: f.defense,
          ...(f.prototypeManaCost?.trim()
            ? { prototypeManaCost: f.prototypeManaCost.trim() }
            : {}),
          ...(f.prototypePower?.trim()
            ? { prototypePower: f.prototypePower.trim() }
            : {}),
          ...(f.prototypeToughness?.trim()
            ? { prototypeToughness: f.prototypeToughness.trim() }
            : {}),
          ...(f.backPowerToughness?.trim()
            ? { backPowerToughness: f.backPowerToughness.trim() }
            : {}),
          ...(f.reverseFaceHint?.typeLine.trim()
            ? { reverseFaceHint: f.reverseFaceHint }
            : {}),
          colorIndicator: f.colorIndicator,
          flavorText:
            (primaryPrinting.flavorTexts[faceIdx] || f.flavorText || "").trim() ||
            null,
          frameAccent: resolvePrintingFaceAccent(
            primaryPrinting,
            faceIdx,
            f.frameAccent,
          ),
          art: validArtDataUrl
            ? {
                dataUrl: validArtDataUrl,
                cropX: f.cropX,
                cropY: f.cropY,
                zoom: f.zoom,
                artist: artistName,
              }
            : null,
        };
      }),
    };
  };

  const handleDuplicate = async () => {
    const primaryPrinting = printings[0] ?? activePrinting;
    const artItems: Array<{
      faceIndex: number;
      mimeType: "image/webp" | "image/png";
      artBase64: string;
      artist: string | null;
      cropX: number;
      cropY: number;
      zoom: number;
    }> = [];
    for (let idx = 0; idx < faces.length; idx++) {
      const f = faces[idx]!;
      const artist = (primaryPrinting.artist || f.artist).trim() || null;
      if (f.artBase64 && f.artMimeType) {
        artItems.push({
          faceIndex: idx,
          mimeType: f.artMimeType,
          artBase64: f.artBase64,
          artist,
          cropX: f.cropX,
          cropY: f.cropY,
          zoom: f.zoom,
        });
        continue;
      }
      if (!f.copyFromRevisionId || !source.bearer) continue;
      const artPath = `/v1/custom-cards/revisions/${encodeURIComponent(f.copyFromRevisionId)}/art/${idx}`;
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
            faceIndex: idx,
            mimeType,
            artBase64,
            artist,
            cropX: f.cropX,
            cropY: f.cropY,
            zoom: f.zoom,
          });
        }
      } catch {
        // Skip unreadable face art rather than blocking card duplication.
      }
    }

    const baseName = faces[0]?.name.trim() || "Untitled Card";
    const res = await source.saveCard({
      cardId: null,
      expectedRevisionId: null,
      layout,
      rarity,
      faces: faces.map((f, idx) => ({
        name:
          idx === 0
            ? `${baseName} (Copy)`.slice(0, 120)
            : f.name.trim() || "Back Face",
        manaCost: f.manaCost,
        typeLine: normalizeTypeLine(f.typeLine) || "Card",
        oracleText: normalizeOracleDashes(f.oracleText),
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
      primaryPrinting: { finish: primaryPrinting.finish, frameStyle: primaryPrinting.frameStyle ?? "modern" },
      visualFrameAccents: faces.map((f, idx) =>
        resolvePrintingFaceAccent(
          primaryPrinting,
          idx === 1 ? 1 : 0,
          f.frameAccent,
        ),
      ),
      flavorTexts: faces.map(
        (f, idx) =>
          (primaryPrinting.flavorTexts[idx] || f.flavorText || "").trim() ||
          null,
      ),
      collectorNote: activeSet
        ? `${activeSet.code.toUpperCase()} #${primaryPrinting.collectorNumber}`
        : null,
      art: artItems,
      ...(activeSetPlugin ? { setPlugin: activeSetPlugin } : {}),
    });
    if (!res.ok) {
      toast.error(res.message);
      return;
    }
    const sanitizedPrintings = printings.map((p) => ({
      ...p,
      collectorTotal: String(
        countCardsInCustomSet(
          p.setId ?? activeSet?.id ?? null,
          source.cards,
          printingsMap,
          res.cardId,
        ),
      ),
      collectorLanguage: "EN",
      collectorCopyright: "Spellwake",
      artDataUrls: [
        p.artDataUrls[0] && !p.artDataUrls[0].startsWith("blob:")
          ? p.artDataUrls[0]
          : null,
        p.artDataUrls[1] && !p.artDataUrls[1].startsWith("blob:")
          ? p.artDataUrls[1]
          : null,
      ] as [string | null, string | null],
    }));
    setPrintingsMap((prev) => ({
      ...prev,
      [res.cardId]: sanitizedPrintings,
    }));
    // Automatically bake and persist the rendered card face image(s) for this revision
    // so Gallery, Inspector, and Live Matches use the saved image until edited again.
    void bakeAndSaveCustomCardFaces({
      cardId: res.cardId,
      revisionId: res.revisionId,
      layout,
      rarity,
      faces: resolvedFaces.map((f, idx) =>
        idx === 0 ? { ...f, name: `${f.name.trim() || "Untitled Card"} (Copy)` } : f,
      ),
      printing: sanitizedPrintings[0] ?? primaryPrinting,
      customSet: availableSets.find((set) => set.id === primaryPrinting.setId) ?? availableSets[0] ?? null,
      apiOrigin: source.apiOrigin,
      bearer: source.bearer,
    });
    setIsDirty(false);
    toast.success("Card duplicated.");
    void navigate(`/open-play/custom-cards/${res.cardId}`);
  };

  const handleExport = async () => {
    const slug = (faces[0]?.name.trim() || "custom-card")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-");
    try {
      const pngBytes = await exportPrintingPng(frameInput, effectiveActivePrinting.finish);
      const embedded = embedMetadataInPng(pngBytes, buildCardFile());
      const copy = new Uint8Array(embedded.byteLength);
      copy.set(embedded);
      const blob = new Blob([copy.buffer], { type: "image/png" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${slug}.png`;
      a.click();
      URL.revokeObjectURL(url);
      toast.success("Card exported at 300 DPI.");
    } catch {
      toast.error("Could not export card.");
    }
  };

  const handleDelete = async () => {
    if (!cardId) return;
    const result = await source.deleteCard(cardId);
    setDeleteConfirmOpen(false);
    if (!result) {
      toast.error("Could not delete card.");
      return;
    }
    const defaultSetId = availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id;
    const affectedSetIds = new Set<string>([
      ...printings.map((p) => p.setId ?? defaultSetId),
      ...Array.from(pendingPruneSourceSetIdsRef.current),
    ]);
    pendingPruneSourceSetIdsRef.current.clear();
    const deletedFaces: PluginInspectableFace[] = [
      ...(existingCard?.currentRevision.faces ?? []),
      ...faces,
    ];
    pruneOrphanedRulesForSetIds(affectedSetIds, [], deletedFaces);
    setPrintingsMap((prev) => {
      const next = { ...prev };
      delete next[cardId];
      return next;
    });
    void deleteBakedCardsForCard(cardId);
    setIsDirty(false);
    toast.success(result === "deleted" ? "Card deleted." : "Card archived.");
    void navigate("/open-play/custom-cards", { replace: true });
  };

  const leave = () => {
    if (isDirty) setLeaveConfirmOpen(true);
    else void navigate("/open-play/custom-cards");
  };

  const handlePlaytest = async () => {
    if (isPlaytesting || isSaving) return;
    let targetRevisionId = revisionId;
    if (!targetRevisionId || isDirty) {
      targetRevisionId = await handleSave({ skipRedirect: true });
      if (!targetRevisionId) return;
    }
    setIsPlaytesting(true);
    const returnPath = cardId
      ? `/open-play/custom-cards/${cardId}`
      : "/open-play/custom-cards";
    const cardName =
      faces[0]?.name.trim() || existingCard?.currentRevision.name || "Custom Card";
    void navigate(
      `/match/playtest?revision=${encodeURIComponent(targetRevisionId)}&name=${encodeURIComponent(cardName)}&return=${encodeURIComponent(returnPath)}`,
      {
        state: {
          customCardRevisionId: targetRevisionId,
          cardName,
          ...(activeSetPlugin ? { setPlugin: activeSetPlugin } : {}),
          returnPath,
        },
      },
    );
  };

  const hasCompileReport = compileReport !== null;
  const playable = compileReport?.stage2Playable ?? false;
  const showPlaytest = PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has(layout);
  const canPlaytest =
    !showCompileSpinner &&
    !compileFailed &&
    hasCompileReport &&
    playable &&
    showPlaytest;
  const diagnostics = compileReport?.diagnostics ?? [];
  const issueDiagnostics = diagnostics.filter((d) => d.severity !== "info");
  const engineState = showCompileSpinner
    ? "compiling"
    : compileFailed
      ? "compiling"
      : playable
        ? "playable"
        : "blocked";
  const activeTypeLower = activeFace.typeLine.toLowerCase();
  const hasPowerToughness =
    activeTypeLower.includes("creature") ||
    activeTypeLower.includes("vehicle") ||
    layout === "station" ||
    layout === "prototype" ||
    layout === "leveler" ||
    activeTypeLower.includes("spacecraft");
  const isPlaneswalker =
    layout === "planeswalker" || activeTypeLower.includes("planeswalker");
  const isBattle = activeTypeLower.includes("battle");
  const showColorIndicator =
    !activeFace.manaCost?.trim() || (activeFace.colorIndicator?.length ?? 0) > 0;
  const showStatRow =
    hasPowerToughness || isPlaneswalker || isBattle || showColorIndicator;
  const layoutGuide = useMemo(
    () => getLayoutFaceGuide(layout, faceIndex),
    [layout, faceIndex],
  );
  const previewRotation = getPreviewRotation(
    layout,
    faceIndex,
    activeFace.typeLine,
  );
  const rotationKey = `${layout}:${faceIndex}:${activeFace.typeLine}`;
  const isFaceCoupledRotation = layout === "flip" || layout === "aftermath";
  const effectivePreviewRotation: 0 | 90 | 180 | 270 =
    !isFaceCoupledRotation && manualPreviewRotation?.key === rotationKey
      ? manualPreviewRotation.rotation
      : previewRotation;
  const activeFaceOracleEmpty =
    stripCardRichMarkup(activeFace.oracleText).trim().length === 0;
  const activeFaceAccent = resolvePrintingFaceAccent(
    activePrinting,
    faceIndex,
    activeFace.frameAccent,
  );
  const toggleColorIndicator = (color: CustomCardColor) => {
    const current = new Set<CustomCardColor>(activeFace.colorIndicator ?? []);
    if (current.has(color)) current.delete(color);
    else current.add(color);
    const ordered = CUSTOM_CARD_COLORS.filter((c) => current.has(c));
    updateFace({ colorIndicator: ordered.length > 0 ? ordered : null });
  };

  return (
    <section className={`${builderCss.page} ${s.studioPage}`} aria-label="Custom card builder">
      <TaskHeader
        back={{ label: "Custom Cards", onActivate: leave }}
        title={faces[0]?.name || "Untitled Card"}
        onRename={(next) => {
          setFaces((prev) =>
            prev.map((face, idx) =>
              idx === 0 ? { ...face, name: next } : face,
            ),
          );
          setIsDirty(true);
        }}
      >
        {(() => {
          const statusLabel =
            compileFailed
              ? "Offline"
              : !hasCompileReport
                ? "Checking…"
                : playable
                  ? "Playable"
                  : "Unplayable";
          const diagnosticSummary =
            !showCompileSpinner &&
            !compileFailed &&
            hasCompileReport &&
            !playable &&
            issueDiagnostics[0]
              ? formatCustomCardDiagnostic(issueDiagnostics[0]).summary
              : null;
          const tooltipText = showCompileSpinner
            ? null
            : compileFailed
              ? "Rules validation service is temporarily unreachable."
              : !hasCompileReport
                ? "Checking card rules…"
                : playable
                  ? "Able to be parsed and compiled by the rules engine."
                  : diagnosticSummary
                    ? `Rules engine failed to parse and compile the card. ${diagnosticSummary}`
                    : "Rules engine failed to parse and compile the card.";
          const content = (
            <>
              <span
                aria-hidden={showCompileSpinner || undefined}
                className={
                  showCompileSpinner
                    ? s.headerPlayabilityContentHidden
                    : s.headerPlayabilityContent
                }
              >
                <span className={s.headerPlayabilityDot} aria-hidden="true" />
                <span className={s.headerPlayabilityText}>{statusLabel}</span>
              </span>
              {showCompileSpinner && (
                <span
                  className={s.headerPlayabilityCenterLoader}
                  aria-hidden="true"
                >
                  <LoaderCircle className={s.headerPlayabilitySpinner} />
                </span>
              )}
            </>
          );
          return tooltipText ? (
            <Tooltip
              text={tooltipText}
              placement="bottom"
              className={s.headerPlayabilityBadge}
              data-state={engineState}
              aria-label={statusLabel}
            >
              {content}
            </Tooltip>
          ) : (
            <span
              className={s.headerPlayabilityBadge}
              data-state={engineState}
              role="status"
              aria-live="polite"
              aria-label="Checking playability"
            >
              {content}
            </span>
          );
        })()}
        {showPlaytest && (
          <ActionButton
            treatment="compact-form"
            icon={<Play />}
            pending={isPlaytesting}
            pendingPlacement="center"
            disabled={!canPlaytest || isPlaytesting || isSaving}
            onClick={() => void handlePlaytest()}
          >
            Test card
          </ActionButton>
        )}
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          pending={isSaving}
          pendingPlacement="center"
          disabled={!isDirty || isSaving}
          onClick={() => void handleSave()}
        >
          Save
        </ActionButton>
        <ActionMenu
          label="Card actions"
          commands={[
            { id: "duplicate", label: "Duplicate", leading: <Copy /> },
            { id: "export", label: "Export", leading: <Upload /> },
            {
              id: "delete",
              label: "Delete",
              leading: <Trash2 />,
              danger: true,
              disabled: !cardId,
              dividerBefore: true,
            },
          ]}
          onCommand={(id) => {
            if (id === "duplicate") void handleDuplicate();
            else if (id === "export") void handleExport();
            else if (id === "delete") setDeleteConfirmOpen(true);
          }}
          trigger={
            <ActionButton
              treatment="compact-form"
              className={builderCss.iconOnly}
              aria-label="More card actions"
              icon={<MoreVertical />}
            />
          }
        />
      </TaskHeader>

      <div className={builderCss.workbench}>
        <div className={builderCss.panes} data-pane={pane}>
          {/* Left Pane — exact DeckBuilderPage / CubeBuilderPage inspector layout */}
          <aside
            className={`${builderCss.pane} ${builderCss.inspectorPane}`}
            aria-label="Card preview and printings"
          >
            <SplitStageBackdrop artUrl={resolvedArtUrl} />
            <div className={builderCss.inspector}>
              <div className={builderCss.inspectorCardMotion}>
                <CardPreviewStage
                  url={frontPreviewUrl}
                  backUrl={isFlippable ? backPreviewUrl : null}
                  name={faces[0]?.name || "Untitled Card"}
                  backName={
                    isFlippable
                      ? faces[1]?.name || "Untitled Back Face"
                      : null
                  }
                  finish={activePrinting.finish}
                  setCode={activeSet?.code ?? null}
                  layout={layout}
                  typeLine={
                    faces
                      .map((f) => f.typeLine)
                      .filter(Boolean)
                      .join(" // ") || activeFace.typeLine
                  }
                  collectorNumber={activePrinting.collectorNumber}
                  borderColor={parseBorderColor(activePrinting.borderColor)}
                  pending={
                    isFlippable && faceIndex === 1
                      ? !backPreviewUrl
                      : !frontPreviewUrl
                  }
                  rotation={effectivePreviewRotation}
                  flipped={isFlippable && faceIndex === 1}
                  onFlippedChange={
                    isFlippable
                      ? (next) => setFaceIndex(next ? 1 : 0)
                      : undefined
                  }
                  onRotationChange={(next) => {
                    if (isFaceCoupledRotation) {
                      setFaceIndex(next === 0 ? 0 : 1);
                    } else {
                      setManualPreviewRotation({
                        key: rotationKey,
                        rotation: next,
                      });
                    }
                  }}
                  showControls
                  size="builder"
                />
                <div className={s.printingPickerWrap}>
                  <SelectMenu
                    label="Printing"
                    searchable={isLongOptionList(printings.length)}
                    size="compact"
                    value={activePrinting.id}
                    options={(() => {
                      const baseLabels = printings.map((p) => {
                        const pSet =
                          customSets.find((entry) => entry.id === p.setId) ??
                          null;
                        const setPart =
                          pSet?.name?.trim() ||
                          pSet?.code.toUpperCase() ||
                          p.label ||
                          "Custom Set";
                        const finishPart = visibleFinishLabel(p.finish);
                        return finishPart
                          ? `${setPart} · ${finishPart}`
                          : setPart;
                      });
                      const counts = new Map<string, number>();
                      for (const lbl of baseLabels) {
                        counts.set(lbl, (counts.get(lbl) ?? 0) + 1);
                      }
                      return [
                        ...printings.map((p, idx) => {
                          const pSet =
                            customSets.find((entry) => entry.id === p.setId) ??
                            null;
                          const base = baseLabels[idx] ?? "Custom Set";
                          const numPart = p.collectorNumber?.trim() || null;
                          const label =
                            (counts.get(base) ?? 0) > 1 && numPart
                              ? `${base} · #${numPart}`
                              : base;
                          return {
                            value: p.id,
                            label,
                            keywords: [pSet?.code, numPart, p.finish, p.label].join(" "),
                            ...(pSet
                              ? {
                                  leading: (
                                    <img
                                      src={customSetIconDataUrl(pSet)}
                                      alt=""
                                      className={s.printingSetIcon}
                                    />
                                  ),
                                }
                              : {}),
                          };
                        }),
                        {
                          value: ADD_PRINTING_VALUE,
                          action: true,
                          label: "Add new printing",
                          leading: <Plus size={14} />,
                          dividerBefore: true,
                        },
                      ];
                    })()}
                    onValueChange={(id) => {
                      if (id === ADD_PRINTING_VALUE) {
                        handleAddPrinting();
                      } else {
                        setActivePrintingId(id);
                      }
                    }}
                  />
                </div>
              </div>
            </div>
          </aside>

          {/* Center Pane — Rules editor (same width/proportions as Deck & Cube Builder center pane) */}
          <section className={`${builderCss.pane} ${builderCss.deckPane}`} aria-label="Card rules">
            <div className={s.editorPaneBody}>
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>Rules</h2>
                {isTwoFaced && (
                  <div className={s.quietInlineRow}>
                    <ActionButton
                      treatment="compact-form"
                      emphasis={faceIndex === 0 ? "primary" : "neutral"}
                      onClick={() => setFaceIndex(0)}
                    >
                      {faceTabLabels[0]}
                    </ActionButton>
                    <ActionButton
                      treatment="compact-form"
                      emphasis={faceIndex === 1 ? "primary" : "neutral"}
                      onClick={() => setFaceIndex(1)}
                    >
                      {faceTabLabels[1]}
                    </ActionButton>
                  </div>
                )}
              </div>

              <div className={s.rulesScroll}>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-name">
                        Card name
                      </label>
                      <TextField
                        id="cc-name"
                        label="Card name"
                        hideLabel
                        treatment="compact-form"
                        value={activeFace.name}
                        onValueChange={(name) => updateFace({ name })}
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-mana">
                        Mana cost
                      </label>
                      <ManaCostEditor
                        id="cc-mana"
                        ariaLabel="Mana cost"
                        placeholder="{2}{W}{U}"
                        value={activeFace.manaCost ?? ""}
                        onFocus={() => {
                          lastFocusedFieldRef.current = "mana";
                        }}
                        onChange={(val) =>
                          updateFace({ manaCost: val || null })
                        }
                      />
                    </div>
                  </div>

                  <div className={s.fieldRow3}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Layout</span>
                      <SelectMenu
                        label="Layout"
                        searchable
                        searchPlaceholder="Search layouts…"
                        value={layout}
                        options={CUSTOM_CARD_LAYOUTS.map((value) => ({
                          value,
                          label: LAYOUT_LABELS[value],
                        }))}
                        onValueChange={(val) => {
                          handleLayoutChange(val as CustomCardLayout);
                        }}
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-type">
                        Type line
                      </label>
                      <TextField
                        id="cc-type"
                        label="Type line"
                        hideLabel
                        treatment="compact-form"
                        placeholder={layoutGuide.typePlaceholder}
                        value={activeFace.typeLine}
                        onValueChange={(typeLine) => {
                          const lower = typeLine.toLowerCase();
                          const keepsPt =
                            lower.includes("creature") ||
                            lower.includes("vehicle") ||
                            lower.includes("spacecraft") ||
                            layout === "station" ||
                            layout === "prototype" ||
                            layout === "leveler";
                          updateFace({
                            typeLine,
                            ...(!keepsPt ? { power: null, toughness: null } : {}),
                            ...(!lower.includes("planeswalker") && layout !== "planeswalker"
                              ? { loyalty: null }
                              : {}),
                            ...(!lower.includes("battle") ? { defense: null } : {}),
                          });
                        }}
                        onBlur={() => {
                          const normalized = normalizeTypeLine(
                            activeFace.typeLine,
                          );
                          if (normalized && normalized !== activeFace.typeLine) {
                            updateFace({ typeLine: normalized });
                          }
                        }}
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Rarity</span>
                      <SelectMenu
                        label="Rarity"
                        value={rarity}
                        options={CUSTOM_CARD_RARITIES.map((value) => ({
                          value,
                          label: RARITY_LABELS[value],
                        }))}
                        onValueChange={(val) => {
                          setRarity(val as CustomCardRarity);
                          setIsDirty(true);
                        }}
                      />
                    </div>
                  </div>

                  {showStatRow && (
                    <div className={s.statRow}>
                      {hasPowerToughness && (
                        <div className={s.fieldGroup}>
                          <span className={s.fieldLabel}>Power / Toughness</span>
                          <div className={s.ptRow} role="group" aria-label="Power and toughness">
                            <input
                              type="text"
                              className={s.ptInput}
                              aria-label="Power"
                              placeholder="2"
                              maxLength={6}
                              value={activeFace.power ?? ""}
                              onChange={(event) =>
                                updateFace({ power: event.currentTarget.value || null })
                              }
                            />
                            <span className={s.ptSlash} aria-hidden="true">
                              /
                            </span>
                            <input
                              type="text"
                              className={s.ptInput}
                              aria-label="Toughness"
                              placeholder="2"
                              maxLength={6}
                              value={activeFace.toughness ?? ""}
                              onChange={(event) =>
                                updateFace({
                                  toughness: event.currentTarget.value || null,
                                })
                              }
                            />
                          </div>
                        </div>
                      )}
                      {isPlaneswalker && (
                        <div className={s.fieldGroup}>
                          <label className={s.fieldLabel} htmlFor="cc-loyalty">
                            Starting loyalty
                          </label>
                          <div className={s.compactStatBox}>
                            <input
                              id="cc-loyalty"
                              type="text"
                              className={s.ptInput}
                              aria-label="Starting loyalty"
                              placeholder="4"
                              maxLength={4}
                              value={activeFace.loyalty ?? ""}
                              onChange={(event) =>
                                updateFace({ loyalty: event.currentTarget.value || null })
                              }
                            />
                          </div>
                        </div>
                      )}
                      {isBattle && (
                        <div className={s.fieldGroup}>
                          <label className={s.fieldLabel} htmlFor="cc-defense">
                            Starting defense
                          </label>
                          <div className={s.compactStatBox}>
                            <input
                              id="cc-defense"
                              type="text"
                              className={s.ptInput}
                              aria-label="Starting defense"
                              placeholder="5"
                              maxLength={4}
                              value={activeFace.defense ?? ""}
                              onChange={(event) =>
                                updateFace({ defense: event.currentTarget.value || null })
                              }
                            />
                          </div>
                        </div>
                      )}
                      {showColorIndicator && (
                        <div className={s.fieldGroup}>
                          <span className={s.fieldLabel}>Color indicator</span>
                          <div
                            className={s.colorIndicatorRow}
                            role="group"
                            aria-label="Color indicator"
                          >
                            {CUSTOM_CARD_COLORS.map((c) => {
                              const active =
                                activeFace.colorIndicator?.includes(c) ?? false;
                              return (
                                <button
                                  key={c}
                                  type="button"
                                  className={s.colorIndicatorBtn}
                                  data-color={c}
                                  data-active={active}
                                  aria-pressed={active}
                                  aria-label={`Color indicator ${ACCENT_LABELS[c]}`}
                                  onClick={() => toggleColorIndicator(c)}
                                >
                                  {c}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      )}
                    </div>
                  )}

                  {layout === "prototype" && (
                    <div className={s.fieldRow2}>
                      <div className={s.fieldGroup}>
                        <label className={s.fieldLabel} htmlFor="cc-proto-cost">
                          Prototype mana cost
                        </label>
                        <ManaCostEditor
                          id="cc-proto-cost"
                          ariaLabel="Prototype mana cost"
                          placeholder="{1}{B}{B}"
                          value={activeFace.prototypeManaCost ?? ""}
                          onChange={(val) =>
                            updateFace({ prototypeManaCost: val || null })
                          }
                        />
                      </div>
                      <div className={s.fieldGroup}>
                        <span className={s.fieldLabel}>Prototype P / T</span>
                        <div
                          className={s.ptRow}
                          role="group"
                          aria-label="Prototype power and toughness"
                        >
                          <input
                            type="text"
                            className={s.ptInput}
                            aria-label="Prototype power"
                            placeholder="3"
                            maxLength={6}
                            value={activeFace.prototypePower ?? ""}
                            onChange={(event) =>
                              updateFace({
                                prototypePower:
                                  event.currentTarget.value || null,
                              })
                            }
                          />
                          <span className={s.ptSlash} aria-hidden="true">
                            /
                          </span>
                          <input
                            type="text"
                            className={s.ptInput}
                            aria-label="Prototype toughness"
                            placeholder="3"
                            maxLength={6}
                            value={activeFace.prototypeToughness ?? ""}
                            onChange={(event) =>
                              updateFace({
                                prototypeToughness:
                                  event.currentTarget.value || null,
                              })
                            }
                          />
                        </div>
                      </div>
                    </div>
                  )}

                  <div className={s.formSectionDivider} />

                  <div className={s.fieldGroup}>
                    <label className={s.fieldLabel} htmlFor="cc-rules">
                      Rules text
                    </label>
                    <CardRichTextEditor
                      id="cc-rules"
                      ariaLabel="Rules text"
                      placeholder={layoutGuide.rulesPlaceholder}
                      value={activeFace.oracleText}
                      quickInserts={layoutGuide.quickInserts}
                      {...(activeFaceOracleEmpty && layoutGuide.starterTemplate
                        ? {
                            onInsertTemplate: () =>
                              updateFace({
                                oracleText: layoutGuide.starterTemplate!,
                              }),
                          }
                        : {})}
                      toolbarRightExtra={
                        isStandardizing ||
                        (hasCompileReport &&
                          !playable &&
                          issueDiagnostics.length > 0 &&
                          canStandardize) ? (
                          <button
                            type="button"
                            className={s.richSymbolTrigger}
                            title="Standardize rules phrasing"
                            disabled={isStandardizing}
                            onClick={() => void handleStandardize()}
                          >
                            {isStandardizing ? (
                              <LoaderCircle
                                className={s.headerPlayabilitySpinner}
                                style={{ width: "11px", height: "11px" }}
                                aria-hidden="true"
                              />
                            ) : (
                              <PenNib
                                style={{ width: "10px", height: "10px" }}
                                aria-hidden="true"
                              />
                            )}
                            <span>Standardize</span>
                          </button>
                        ) : undefined
                      }
                      onFocus={() => {
                        lastFocusedFieldRef.current = "rules";
                      }}
                      onChange={(oracleText) => updateFace({ oracleText })}
                    />
                    {hasCompileReport && !playable && issueDiagnostics.length > 0 && (
                      <div
                        className={s.diagnosticsSection}
                        role="alert"
                        aria-label="Card rules issues"
                      >
                        <div className={s.sectionHeader}>
                          <span
                            className={s.sectionCutLead}
                            aria-hidden="true"
                          />
                          <span className={s.diagnosticsCount}>
                            {issueDiagnostics.length === 1
                              ? "1 issue"
                              : `${issueDiagnostics.length} issues`}
                          </span>
                          <span
                            className={s.sectionCutTail}
                            aria-hidden="true"
                          />
                        </div>
                        <ul className={s.diagnosticsList}>
                          {issueDiagnostics.map((d, idx) => {
                            const formatted = formatCustomCardDiagnostic(d);
                            return (
                              <li
                                key={`${d.code}-${idx}`}
                                className={s.diagnosticItem}
                              >
                                <span
                                  className={s.diagnosticBullet}
                                  aria-hidden="true"
                                />
                                <div className={s.diagnosticBody}>
                                  <p className={s.diagnosticSummary}>
                                    {formatted.summary}
                                  </p>
                                  {formatted.clause && (
                                    <p className={s.diagnosticClause}>
                                      “{formatted.clause}”
                                    </p>
                                  )}
                                </div>
                              </li>
                            );
                          })}
                        </ul>
                      </div>
                    )}
                  </div>
                </div>
              </div>
          </section>

          {/* Right Pane — Printing & artwork editor (same width/proportions as Deck & Cube Builder right pane) */}
          <section className={`${builderCss.pane} ${builderCss.searchPane}`} aria-label="Card printing">
            <div className={s.editorPaneBody}>
              <div className={s.paneHead}>
                <h2 className={s.paneTitle}>Printing</h2>
                {printings.length > 1 && (
                  <ActionButton
                    treatment="compact-form"
                    icon={<Trash2 />}
                    onClick={() => handleRemovePrinting(activePrinting.id)}
                  >
                    Remove
                  </ActionButton>
                )}
              </div>

              <div className={s.editorScroll}>
                <div className={s.formSection}>
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Release</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
                  </div>
                  <div className={s.releaseRow}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Set</span>
                      <SelectMenu
                        label="Custom Set"
                        searchable={isLongOptionList(availableSets.length)}
                        value={activePrinting.setId ?? activeSet?.id ?? NO_SET_VALUE}
                        options={[
                          ...availableSets.map((set) => ({
                            value: set.id,
                            label: `${set.name} (${set.code.toUpperCase()})`,
                            leading: (
                              <img
                                src={customSetIconDataUrl(set)}
                                alt=""
                                width={16}
                                height={16}
                                style={{ objectFit: "contain" }}
                              />
                            ),
                          })),
                          ...(activeSet
                            ? [
                                {
                                  value: EDIT_SET_VALUE,
                                  action: true,
                                  label: `Edit ${activeSet.name}`,
                                  leading: <Pencil size={14} />,
                                  dividerBefore: true,
                                },
                              ]
                            : []),
                          {
                            value: CREATE_SET_VALUE,
                            action: true,
                            label: "Create new set",
                            leading: <Plus size={14} />,
                            dividerBefore: !activeSet,
                          },
                        ]}
                        onValueChange={(val) => {
                          if (val === CREATE_SET_VALUE) {
                            openCreateSetModal();
                          } else if (val === EDIT_SET_VALUE) {
                            if (activeSet) openEditSetModal(activeSet);
                          } else {
                            const nextSetId = val === NO_SET_VALUE ? null : val;
                            carryOverPluginRulesToSet(nextSetId);
                            const nextCollector = nextAvailableCollectorNumber({
                              setId: nextSetId,
                              printingsMap,
                              currentCardId: cardId,
                              currentPrintings: printings,
                              excludePrintingId: activePrinting.id,
                              defaultSetId: availableSets[0]?.id ?? DEFAULT_CUSTOM_SET.id,
                            });
                            updateActivePrinting({
                              setId: nextSetId,
                              collectorNumber: nextCollector,
                            });
                          }
                        }}
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-collector-num">
                        Collector #
                      </label>
                      <TextField
                        id="cc-collector-num"
                        label="Collector number"
                        hideLabel
                        treatment="compact-form"
                        placeholder="001"
                        value={activePrinting.collectorNumber}
                        onValueChange={(collectorNumber) =>
                          updateActivePrinting({ collectorNumber })
                        }
                      />
                    </div>
                  </div>
                </div>

                <div className={s.formSection}>
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Frame</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
                  </div>
                  <div className={s.fieldRowEqual}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Frame style</span>
                      <SelectMenu
                        label="Frame style"
                        searchable
                        searchPlaceholder="Search frame styles…"
                        value={activePrinting.frameStyle ?? "modern"}
                        options={CUSTOM_FRAME_STYLES.map((item) => ({
                          value: item.value,
                          label: item.label,
                        }))}
                        onValueChange={(val) =>
                          updateActivePrinting({
                            frameStyle: val as CardFrameStyle,
                          })
                        }
                      />
                    </div>
                    {activePrinting.frameStyle === "showcase" && layout === "normal" && (
                      <div className={s.fieldGroup}>
                        <span className={s.fieldLabel}>Showcase treatment</span>
                        <SelectMenu
                          label="Showcase treatment"
                          value={activePrinting.showcaseFamily ?? ""}
                          options={CUSTOM_SHOWCASE_FAMILIES}
                          onValueChange={(val) =>
                            updateActivePrinting({ showcaseFamily: val ? (val as CardShowcaseFamily) : null })
                          }
                        />
                      </div>
                    )}
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Frame color</span>
                      <SelectMenu
                        label="Frame color"
                        searchable
                        searchPlaceholder="Search frame colors…"
                        value={activeFaceAccent}
                        options={CUSTOM_CARD_FRAME_ACCENTS.map((value) => ({
                          value,
                          label: ACCENT_LABELS[value],
                        }))}
                        onValueChange={(val) => {
                          const nextAccent = val as CustomCardFrameAccent;
                          const nextAccents: [
                            CustomCardFrameAccent,
                            CustomCardFrameAccent,
                          ] = [
                            resolvePrintingFaceAccent(
                              activePrinting,
                              0,
                              faces[0]?.frameAccent ?? "auto",
                            ),
                            resolvePrintingFaceAccent(
                              activePrinting,
                              1,
                              faces[1]?.frameAccent ?? "auto",
                            ),
                          ];
                          nextAccents[faceIndex] = nextAccent;
                          updateActivePrinting({
                            frameAccents: nextAccents,
                            ...(faceIndex === 0 ? { frameAccent: nextAccent } : {}),
                          });
                          updateFace({ frameAccent: nextAccent });
                        }}
                      />
                    </div>
                  </div>

                  <div className={s.fieldRowEqual}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Border</span>
                      <SelectMenu
                        label="Border color"
                        value={activePrinting.borderColor ?? "black"}
                        disabled={
                          activePrinting.frameStyle === "borderless" ||
                          activePrinting.frameStyle === "full_art"
                        }
                        options={CUSTOM_BORDER_COLORS.map((item) => ({
                          value: item.value,
                          label: item.label,
                        }))}
                        onValueChange={(val) =>
                          updateActivePrinting({
                            borderColor: val as CardFrameBorder,
                          })
                        }
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Security stamp</span>
                      <SelectMenu
                        label="Security stamp"
                        value={activePrinting.securityStamp ?? "auto"}
                        options={CUSTOM_SECURITY_STAMPS.map((item) => ({
                          value: item.value,
                          label: item.label,
                        }))}
                        onValueChange={(val) =>
                          updateActivePrinting({
                            securityStamp: val as CardSecurityStamp,
                          })
                        }
                      />
                    </div>
                  </div>

                  <div className={s.fieldGroup}>
                    <span className={s.fieldLabel}>Frame treatments</span>
                    <MultiSelect
                      label="Frame treatments"
                      placeholder="None"
                      options={frameTreatments.map((effect) => effect.label)}
                      values={(activePrinting.frameEffects ?? [])
                        .map(
                          (val) =>
                            frameTreatments.find((e) => e.value === val)
                              ?.label ?? null,
                        )
                        .filter((lbl): lbl is string => lbl !== null)}
                      onValuesChange={(selectedLabels) => {
                        const next: CardFrameEffect[] = selectedLabels
                          .map(
                            (lbl) =>
                              frameTreatments.find((e) => e.label === lbl)
                                ?.value ?? null,
                          )
                          .filter((val): val is CardFrameEffect => val !== null);
                        // Retain a saved Nyx choice when switching styles temporarily.
                        if (!nyxAvailable && activePrinting.frameEffects?.includes("nyxtouched")) {
                          next.push("nyxtouched");
                        }
                        updateActivePrinting({ frameEffects: next });
                      }}
                    />
                  </div>

                  {layout === "transform" && faceIndex === 0 && (
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-back-pt">
                        Reverse P/T peek
                      </label>
                      <div className={s.compactStatBox}>
                        <input
                          id="cc-back-pt"
                          type="text"
                          className={s.ptInput}
                          aria-label="Reverse power and toughness peek"
                          placeholder="3/2"
                          maxLength={7}
                          value={activeFace.backPowerToughness ?? ""}
                          onChange={(event) =>
                            updateFace({
                              backPowerToughness:
                                event.currentTarget.value || null,
                            })
                          }
                        />
                      </div>
                    </div>
                  )}

                  {layout === "modal_dfc" && (
                    <div className={s.fieldRowEqual}>
                      <div className={s.fieldGroup}>
                        <label className={s.fieldLabel} htmlFor="cc-mdfc-type">
                          Reverse face hint type
                        </label>
                        <TextField
                          id="cc-mdfc-type"
                          label="Reverse face hint type"
                          hideLabel
                          treatment="compact-form"
                          placeholder="Land"
                          value={activeFace.reverseFaceHint?.typeLine ?? ""}
                          onValueChange={(val) =>
                            updateFace({
                              reverseFaceHint: val.trim()
                                ? {
                                    typeLine: val,
                                    manaHint:
                                      activeFace.reverseFaceHint?.manaHint ?? null,
                                    color: activeFace.reverseFaceHint?.color ?? null,
                                  }
                                : null,
                            })
                          }
                        />
                      </div>
                      <div className={s.fieldGroup}>
                        <label className={s.fieldLabel} htmlFor="cc-mdfc-mana">
                          Reverse face mana hint
                        </label>
                        <TextField
                          id="cc-mdfc-mana"
                          label="Reverse face mana hint"
                          hideLabel
                          treatment="compact-form"
                          placeholder="{T}: Add {W}."
                          value={activeFace.reverseFaceHint?.manaHint ?? ""}
                          onValueChange={(val) =>
                            updateFace({
                              reverseFaceHint:
                                activeFace.reverseFaceHint?.typeLine || val.trim()
                                  ? {
                                      typeLine:
                                        activeFace.reverseFaceHint?.typeLine || "Land",
                                      manaHint: val || null,
                                      color:
                                        activeFace.reverseFaceHint?.color ?? null,
                                    }
                                  : null,
                            })
                          }
                        />
                      </div>
                    </div>
                  )}
                </div>

                <div className={s.formSection}>
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Finish</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
                  </div>
                  <div className={s.fieldGroup}>
                    <span className={s.fieldLabel}>Foil &amp; finish</span>
                    <SelectMenu
                      label="Foil and finish"
                      searchable
                      searchPlaceholder="Search finishes…"
                      value={activePrinting.finish}
                      options={CUSTOM_FOIL_FINISHES.filter(
                        ({ value }) => value !== ORIGINAL_FRAME_FOIL || supportsOriginalFoil(layout),
                      )}
                      onValueChange={(finish) =>
                        updateActivePrinting({ finish })
                      }
                    />
                  </div>
                </div>

                <div className={s.formSection}>
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Illustration &amp; Flavor</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
                  </div>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Artwork</span>
                      <div className={s.quietInlineRow}>
                        {resolvedArtUrl ? (
                          <img
                            src={resolvedArtUrl}
                            alt=""
                            className={s.artThumb}
                          />
                        ) : (
                          <span className={s.artThumb} aria-hidden="true" />
                        )}
                        <input
                          ref={artUploadInputRef}
                          type="file"
                          accept="image/png,image/jpeg,image/webp"
                          hidden
                          onChange={(e) => {
                            const file = e.target.files?.[0];
                            e.target.value = "";
                            if (!file) return;
                            const previewUrl = URL.createObjectURL(file);
                            setArtworkModalState({
                              open: true,
                              previewUrl,
                              sourceBlob: file,
                              initialCropX: 0,
                              initialCropY: 0,
                              initialZoom: 1,
                            });
                          }}
                        />
                        <ActionButton
                          treatment="compact-form"
                          icon={<ImagePlus />}
                          onClick={() => artUploadInputRef.current?.click()}
                        >
                          Change artwork
                        </ActionButton>
                      </div>
                    </div>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-artist">
                        Artist
                      </label>
                      <TextField
                        id="cc-artist"
                        label="Artist"
                        hideLabel
                        treatment="compact-form"
                        placeholder="Artist name"
                        value={activePrinting.artist}
                        onValueChange={(artist) =>
                          updateActivePrinting({ artist })
                        }
                      />
                    </div>
                  </div>

                  <div className={s.fieldGroup}>
                    <label className={s.fieldLabel} htmlFor="cc-flavor">
                      Flavor text
                    </label>
                    <CardRichTextEditor
                      id="cc-flavor"
                      ariaLabel="Flavor text"
                      placeholder="Optional italic flavor text…"
                      defaultItalic
                      compact
                      deferMount
                      value={activePrinting.flavorTexts[faceIndex] ?? ""}
                      onChange={(nextFlavorText) => {
                        const nextFlavor: [string, string] = [
                          ...activePrinting.flavorTexts,
                        ];
                        nextFlavor[faceIndex] = nextFlavorText;
                        updateActivePrinting({ flavorTexts: nextFlavor });
                      }}
                    />
                  </div>
                </div>
              </div>
            </div>
          </section>
        </div>
      </div>

      <nav className={builderCss.paneSwitch} aria-label="Builder panes">
        {(
          [
            ["inspector", "Preview"],
            ["deck", "Rules"],
            ["search", "Printing"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            className={builderCss.paneChoice}
            aria-pressed={pane === id}
            onClick={() => setPane(id)}
          >
            {label}
          </button>
        ))}
      </nav>

      <CustomCardArtworkModal
        open={artworkModalState.open}
        previewUrl={artworkModalState.previewUrl}
        sourceBlob={artworkModalState.sourceBlob}
        initialCropX={artworkModalState.initialCropX}
        initialCropY={artworkModalState.initialCropY}
        initialZoom={artworkModalState.initialZoom}
        onReplaceFile={(file) => {
          if (
            artworkModalState.previewUrl &&
            artworkModalState.previewUrl.startsWith("blob:")
          ) {
            URL.revokeObjectURL(artworkModalState.previewUrl);
          }
          setArtworkModalState({
            open: true,
            previewUrl: URL.createObjectURL(file),
            sourceBlob: file,
            initialCropX: 0,
            initialCropY: 0,
            initialZoom: 1,
          });
        }}
        onClose={() => {
          if (
            artworkModalState.previewUrl &&
            artworkModalState.previewUrl.startsWith("blob:")
          ) {
            URL.revokeObjectURL(artworkModalState.previewUrl);
          }
          setArtworkModalState((prev) => ({
            ...prev,
            open: false,
            previewUrl: null,
            sourceBlob: null,
          }));
        }}
        onConfirm={(art) => {
          const nextUrls: [string | null, string | null] = [
            ...activePrinting.artDataUrls,
          ];
          nextUrls[faceIndex] = art.dataUrl;
          updateActivePrinting({ artDataUrls: nextUrls });
          updateFace({
            artUrl: art.dataUrl,
            artMimeType: art.mimeType,
            artBase64: art.base64,
            copyFromRevisionId: null,
            cropX: art.cropX,
            cropY: art.cropY,
            zoom: art.zoom,
          });
        }}
      />

      <CustomSetEditorDialog
        open={newSetOpen}
        isEditing={Boolean(editingSetId)}
        name={newSetName}
        code={newSetCode}
        iconKind={newSetIconKind}
        builtinIcon={newSetBuiltinIcon}
        uploadedIcon={newSetUploadedIcon}
        creatureTypes={newSetCreatureTypes}
        customSubtypes={newSetCustomSubtypes}
        customTokens={newSetCustomTokens}
        keywordMacros={newSetKeywordMacros}
        engineHooks={newSetEngineHooks}
        onNameChange={setNewSetName}
        onCodeChange={setNewSetCode}
        onIconKindChange={setNewSetIconKind}
        onBuiltinIconChange={setNewSetBuiltinIcon}
        onUploadIconChange={(e) => void handleSetIconUpload(e)}
        onRemoveCreatureType={(typeName) =>
          setNewSetCreatureTypes((prev) =>
            prev.filter((entry) => entry !== typeName),
          )
        }
        onRemoveCustomSubtype={(subName) =>
          setNewSetCustomSubtypes((prev) =>
            prev.filter((entry) => entry !== subName),
          )
        }
        onRemoveCustomToken={(idx) =>
          setNewSetCustomTokens((prev) => prev.filter((_, i) => i !== idx))
        }
        onRemoveKeywordMacro={(idx) =>
          setNewSetKeywordMacros((prev) => prev.filter((_, i) => i !== idx))
        }
        onRemoveEngineHook={(idx) =>
          setNewSetEngineHooks((prev) => prev.filter((_, i) => i !== idx))
        }
        onClose={() => {
          setNewSetOpen(false);
          setEditingSetId(null);
        }}
        onSave={handleSaveCustomSet}
      />

      <ConfirmationDialog
        open={unplayableDeckRemoval !== null}
        appearance="lobby"
        tone="danger"
        title="Remove unplayable card from decks?"
        description={
          unplayableDeckRemoval
            ? `${faces[0]?.name.trim() || "This card"} is no longer playable. Saving these changes will remove it from ${
                unplayableDeckRemoval.decks.length === 1
                  ? `your Open Play deck "${unplayableDeckRemoval.decks[0]!.name}".`
                  : `${unplayableDeckRemoval.decks.length} of your Open Play decks: ${unplayableDeckRemoval.decks
                      .map((d) => d.name)
                      .join(", ")}.`
              }`
            : ""
        }
        cancelLabel="Keep editing"
        confirmLabel="Save & remove from decks"
        onCancel={() => setUnplayableDeckRemoval(null)}
        onConfirm={() => {
          const pending = unplayableDeckRemoval;
          setUnplayableDeckRemoval(null);
          if (!pending) return;
          void handleSave({
            skipRedirect: pending.skipRedirect,
            confirmRemoveFromDecks: true,
            navigateAfter: pending.navigateAfter,
          });
        }}
      />

      <ConfirmationDialog
        open={deleteConfirmOpen}
        appearance="lobby"
        tone="danger"
        title="Delete card?"
        description={`Delete ${faces[0]?.name.trim() || "Untitled Card"}? This cannot be undone.`}
        cancelLabel="Cancel"
        confirmLabel="Delete"
        onCancel={() => setDeleteConfirmOpen(false)}
        onConfirm={() => void handleDelete()}
      />

      <UnsavedChangesDialog
        open={leaveConfirmOpen}
        itemName={faces[0]?.name.trim() || "Untitled"}
        isSaving={isSaving}
        onClose={() => setLeaveConfirmOpen(false)}
        onDiscard={() => void navigate("/open-play/custom-cards")}
        onSave={() =>
          void handleSave({ skipRedirect: true, navigateAfter: true }).then(
            (revId) => {
              if (!revId) setLeaveConfirmOpen(false);
            },
          )
        }
      />
    </section>
  );
}
