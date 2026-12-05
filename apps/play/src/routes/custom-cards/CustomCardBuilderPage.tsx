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
import {
  ImagePlus,
  Pencil,
  Plus,
  RefreshCw,
  Sparkles,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  SelectMenu,
  SplitStageBackdrop,
  TextField,
  manaSymbolDataUrl,
  toast,
  type CardFrameBorder,
  type CardFrameStyle,
} from "@spellwake/ui";
import {
  CUSTOM_CARD_FRAME_ACCENTS,
  CUSTOM_CARD_LAYOUTS,
  CUSTOM_CARD_RARITIES,
  TWO_FACE_CUSTOM_CARD_LAYOUTS,
  type CustomCardCompileResult,
  type CustomCardFrameAccent,
  type CustomCardLayout,
  type CustomCardRarity,
} from "@spellwake/application-contracts";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { UnsavedChangesDialog } from "../../components/UnsavedChangesDialog";
import {
  createEmptyDraftFace,
  type StudioDraftFace,
  type VaultCard,
} from "../../custom-cards/studio-draft";
import * as builderCss from "../builder/builder.css";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { CustomCardArtworkModal } from "./CustomCardArtworkModal";
import type { ImportedStudioCardPayload } from "./ImportCardModal";
import {
  BUILTIN_SET_ICONS,
  CUSTOM_BORDER_COLORS,
  CUSTOM_FOIL_FINISHES,
  CUSTOM_FRAME_STYLES,
  DEFAULT_CUSTOM_SET,
  buildCustomCardFrameInput,
  createDefaultPrinting,
  customCardPrintingsAtom,
  customSetIconDataUrl,
  customSetsAtom,
  formatCustomCardDiagnostic,
  processCustomSetSymbolImage,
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
import * as s from "./custom-cards.css";

const QUICK_SYMBOLS: readonly { token: string; label: string }[] = [
  { token: "{W}", label: "White {W}" },
  { token: "{U}", label: "Blue {U}" },
  { token: "{B}", label: "Black {B}" },
  { token: "{R}", label: "Red {R}" },
  { token: "{G}", label: "Green {G}" },
  { token: "{C}", label: "Colorless {C}" },
  { token: "{X}", label: "Variable {X}" },
  { token: "{T}", label: "Tap {T}" },
  { token: "{Q}", label: "Untap {Q}" },
  { token: "{E}", label: "Energy {E}" },
];

const LAYOUT_LABELS: Record<CustomCardLayout, string> = {
  normal: "Normal",
  transform: "Transform",
  modal_dfc: "Modal DFC",
  adventure: "Adventure",
  split: "Split",
  planeswalker: "Planeswalker",
  saga: "Saga",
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

  const [printings, setPrintings] = useState<CustomCardPrinting[]>(() => {
    if (existingCard) {
      const saved = printingsMap[existingCard.id];
      if (saved && saved.length > 0) return saved;
      return [
        createDefaultPrinting({
          id: `${existingCard.id}-default`,
          label: "Original",
          frameAccent: existingCard.currentRevision.visualFrameAccents[0] ?? "auto",
          flavorTexts: [
            existingCard.currentRevision.flavorTexts[0] ?? "",
            existingCard.currentRevision.flavorTexts[1] ?? "",
          ],
          artist: existingCard.currentRevision.art[0]?.artist ?? "",
        }),
      ];
    }
    if (importedCard) {
      return [
        createDefaultPrinting({
          id: `${navState?.cardId ?? "imported"}-default`,
          label: "Original",
          frameAccent: importedCard.faces[0]?.frameAccent ?? "auto",
          flavorTexts: [
            importedCard.faces[0]?.flavorText ?? "",
            importedCard.faces[1]?.flavorText ?? "",
          ],
          artist: importedCard.faces[0]?.artist ?? "",
        }),
      ];
    }
    return [createDefaultPrinting({ label: "Original" })];
  });
  const [activePrintingId, setActivePrintingId] = useState<string>(
    () => printings[0]!.id,
  );

  const [isDirty, setIsDirty] = useState(!existingCard && !importedCard);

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
        : [
            createDefaultPrinting({
              id: `${existingCard.id}-default`,
              label: "Original",
              frameAccent:
                existingCard.currentRevision.visualFrameAccents[0] ?? "auto",
              flavorTexts: [
                existingCard.currentRevision.flavorTexts[0] ?? "",
                existingCard.currentRevision.flavorTexts[1] ?? "",
              ],
              artist: existingCard.currentRevision.art[0]?.artist ?? "",
            }),
          ];
    setPrintings(nextPrintings);
    setActivePrintingId(nextPrintings[0]!.id);
    setIsDirty(false);
  }, [existingCard, printingsMap]);
  const [isSaving, setIsSaving] = useState(false);
  const [isCompiling, setIsCompiling] = useState(false);
  const [standardizedOracleTexts, setStandardizedOracleTexts] = useState<
    string[] | null
  >(null);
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

  // Custom Set create/edit modal state
  const [newSetOpen, setNewSetOpen] = useState(false);
  const [editingSetId, setEditingSetId] = useState<string | null>(null);
  const [newSetName, setNewSetName] = useState("");
  const [newSetCode, setNewSetCode] = useState("");
  const [newSetIconKind, setNewSetIconKind] = useState<"builtin" | "upload">(
    "builtin",
  );
  const [newSetBuiltinIcon, setNewSetBuiltinIcon] =
    useState<BuiltinSetIconId>("sparkles");
  const [newSetUploadedIcon, setNewSetUploadedIcon] = useState<string | null>(
    null,
  );

  const rulesTextareaRef = useRef<HTMLTextAreaElement | null>(null);
  const lastFocusedFieldRef = useRef<"mana" | "rules">("rules");
  const artUploadInputRef = useRef<HTMLInputElement | null>(null);
  const setIconInputRef = useRef<HTMLInputElement | null>(null);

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
  const activeFace = faces[faceIndex] ?? faces[0]!;

  // Ensure 2 faces exist when switching to a DFC/split layout
  useEffect(() => {
    if (isTwoFaced && faces.length < 2) {
      setFaces((prev) => [...prev, createEmptyDraftFace("Back Face")]);
    } else if (!isTwoFaced && faces.length > 1) {
      setFaces((prev) => [prev[0]!]);
      setFaceIndex(0);
    }
  }, [isTwoFaced, faces.length]);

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
        prev.map((p) => (p.id === activePrinting.id ? { ...p, ...patch } : p)),
      );
      setIsDirty(true);
    },
    [activePrinting.id],
  );

  // Live Stage 1 + Stage 2 compilation as rules change
  const compileInput = useMemo(
    () => ({
      layout,
      rarity,
      faces: faces.map((f) => ({
        name: f.name || "Untitled Card",
        manaCost: f.manaCost,
        typeLine: f.typeLine || "Card",
        oracleText: f.oracleText,
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
    }),
    [layout, rarity, faces],
  );
  const compileKey = JSON.stringify(compileInput);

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
      void source
        .compile(JSON.parse(compileKey))
        .then((res) => {
          if (alive) {
            setCompileReport(res);
            setIsCompiling(false);
          }
        })
        .catch(() => {
          if (alive) setIsCompiling(false);
        });
    }, 320);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [compileKey, source]);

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

  const frameInput = useMemo(
    () =>
      buildCustomCardFrameInput({
        layout,
        rarity,
        faces: resolvedFaces,
        faceIndex,
        printing: activePrinting,
        setCode: activeSet?.code ?? null,
        customSet: activeSet,
      }),
    [layout, rarity, resolvedFaces, faceIndex, activePrinting, activeSet],
  );
  const previewUrl = useCustomCardPreviewUrl(frameInput, 90);

  const insertSymbol = (symbol: string) => {
    if (lastFocusedFieldRef.current === "mana") {
      const current = activeFace.manaCost ?? "";
      updateFace({ manaCost: `${current}${symbol}` });
      return;
    }
    const el = rulesTextareaRef.current;
    const current = activeFace.oracleText;
    if (el && typeof el.selectionStart === "number") {
      const start = el.selectionStart;
      const end = el.selectionEnd ?? start;
      const next = `${current.slice(0, start)}${symbol}${current.slice(end)}`;
      updateFace({ oracleText: next });
      window.requestAnimationFrame(() => {
        el.focus();
        el.setSelectionRange(start + symbol.length, start + symbol.length);
      });
    } else {
      updateFace({ oracleText: `${current}${symbol}` });
    }
  };

  useEffect(() => {
    const hasOracleText = faces.some((f) => f.oracleText.trim().length > 0);
    if (!hasOracleText) {
      setStandardizedOracleTexts(null);
      return;
    }
    let alive = true;
    const timer = window.setTimeout(() => {
      const payload = JSON.parse(compileKey) as {
        faces: Parameters<typeof source.standardize>[0];
      };
      void source
        .standardize(payload.faces)
        .then((res) => {
          if (!alive) return;
          if (!res || !res.changed) {
            setStandardizedOracleTexts(null);
            return;
          }
          const nextTexts = res.faces.map(
            (f, idx) => f.oracleText ?? payload.faces[idx]?.oracleText ?? "",
          );
          const differs = nextTexts.some(
            (txt, idx) => txt !== (payload.faces[idx]?.oracleText ?? ""),
          );
          setStandardizedOracleTexts(differs ? nextTexts : null);
        })
        .catch(() => {
          if (alive) setStandardizedOracleTexts(null);
        });
    }, 450);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [compileKey, source, faces]);

  const handleStandardize = () => {
    if (!standardizedOracleTexts) return;
    setFaces((prev) =>
      prev.map((face, idx) => ({
        ...face,
        oracleText: standardizedOracleTexts[idx] ?? face.oracleText,
      })),
    );
    setStandardizedOracleTexts(null);
    setIsDirty(true);
    toast.success("Standardized rules phrasing.");
  };

  const openCreateSetModal = () => {
    setEditingSetId(null);
    setNewSetName("");
    setNewSetCode("");
    setNewSetIconKind("builtin");
    setNewSetBuiltinIcon("sparkles");
    setNewSetUploadedIcon(null);
    setNewSetOpen(true);
  };

  const openEditSetModal = (target: CustomSet) => {
    setEditingSetId(target.id);
    setNewSetName(target.name);
    setNewSetCode(target.code);
    setNewSetIconKind(target.iconKind);
    setNewSetBuiltinIcon(target.builtinIconId);
    setNewSetUploadedIcon(target.uploadedIconDataUrl);
    setNewSetOpen(true);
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
    if (editingSetId) {
      const updated: CustomSet = {
        id: editingSetId,
        name: trimmedName,
        code: trimmedCode,
        iconKind: newSetIconKind,
        builtinIconId: newSetBuiltinIcon,
        uploadedIconDataUrl: newSetUploadedIcon,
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
    const created: CustomSet = {
      id: crypto.randomUUID(),
      name: trimmedName,
      code: trimmedCode,
      iconKind: newSetIconKind,
      builtinIconId: newSetBuiltinIcon,
      uploadedIconDataUrl: newSetUploadedIcon,
    };
    setCustomSets((prev) => {
      const base = prev.length > 0 ? prev : [DEFAULT_CUSTOM_SET];
      return [...base, created];
    });
    updateActivePrinting({ setId: created.id });
    setNewSetName("");
    setNewSetCode("");
    setNewSetUploadedIcon(null);
    setNewSetIconKind("builtin");
    setNewSetOpen(false);
    toast.success(`Created custom set ${created.name} (${created.code}).`);
  };

  const handleAddPrinting = () => {
    const nextNum = String(printings.length + 1).padStart(3, "0");
    const created = createDefaultPrinting({
      label: `Printing ${printings.length + 1}`,
      setId: activePrinting.setId,
      collectorNumber: nextNum,
      finish: activePrinting.finish,
      frameAccent: activePrinting.frameAccent,
      frameStyle: activePrinting.frameStyle ?? "modern",
      borderColor: activePrinting.borderColor ?? "black",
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
    const next = printings.filter((p) => p.id !== id);
    setPrintings(next);
    if (activePrintingId === id && next[0]) {
      setActivePrintingId(next[0].id);
    }
    setIsDirty(true);
  };

  const handleSave = async (options?: {
    skipRedirect?: boolean;
  }): Promise<string | null> => {
    setIsSaving(true);
    const primaryPrinting = printings[0]!;
    const res = await source.saveCard({
      cardId,
      expectedRevisionId: revisionId,
      layout,
      rarity,
      faces: faces.map((f) => ({
        name: f.name.trim() || "Untitled Card",
        manaCost: f.manaCost,
        typeLine: f.typeLine.trim() || "Card",
        oracleText: f.oracleText,
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
      visualFrameAccents: faces.map(
        (f, idx) => (idx === 0 ? primaryPrinting.frameAccent : f.frameAccent),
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
    });
    setIsSaving(false);

    if (!res.ok) {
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
    setIsDirty(false);
    toast.success("Custom card saved.");
    if (!existingCard && !options?.skipRedirect) {
      void navigate(`/open-play/custom-cards/${res.cardId}`, { replace: true });
    }
    return res.revisionId;
  };

  const leave = () => {
    if (isDirty) setLeaveConfirmOpen(true);
    else void navigate("/open-play/custom-cards");
  };

  const playable = compileReport?.stage2Playable ?? false;
  const diagnostics = compileReport?.diagnostics ?? [];
  const engineState = isCompiling
    ? "compiling"
    : playable
      ? "playable"
      : "blocked";
  const isCreature = activeFace.typeLine.toLowerCase().includes("creature");
  const isPlaneswalker =
    layout === "planeswalker" ||
    activeFace.typeLine.toLowerCase().includes("planeswalker");

  return (
    <section className={builderCss.page} aria-label="Custom card builder">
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
        <span
          className={s.headerPlayabilityBadge}
          data-state={engineState}
          role="status"
          aria-live="polite"
        >
          {isCompiling
            ? "Checking…"
            : playable
              ? "Playable"
              : "Not playable"}
        </span>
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
      </TaskHeader>

      <div className={builderCss.workbench}>
        <div className={builderCss.panes}>
          {/* Left Pane — exact DeckBuilderPage / CubeBuilderPage inspector layout */}
          <aside
            className={`${builderCss.pane} ${builderCss.inspectorPane}`}
            aria-label="Card preview and printings"
          >
            <SplitStageBackdrop artUrl={resolvedArtUrl} />
            <div className={builderCss.inspector}>
              <div className={builderCss.inspectorCardMotion}>
                <CardPreviewStage
                  url={previewUrl}
                  name={activeFace.name || "Untitled Card"}
                  finish={activePrinting.finish}
                  flipped={faceIndex === 1}
                  size="builder"
                />
                {isTwoFaced && (
                  <ActionButton
                    treatment="compact-form"
                    icon={<RefreshCw />}
                    onClick={() => setFaceIndex((idx) => (idx === 0 ? 1 : 0))}
                  >
                    Flip card
                  </ActionButton>
                )}
                <div style={{ width: "100%", maxWidth: "286px" }}>
                  <SelectMenu
                    label="Printing"
                    size="compact"
                    value={activePrinting.id}
                    options={[
                      ...printings.map((p) => {
                        const pSet =
                          customSets.find((entry) => entry.id === p.setId) ??
                          null;
                        const setPart = pSet ? pSet.name : p.label || "Original";
                        const finishPart =
                          p.finish !== "Nonfoil" ? p.finish : "Nonfoil";
                        return {
                          value: p.id,
                          label: `${setPart} · ${finishPart}`,
                          ...(pSet
                            ? {
                                leading: (
                                  <img
                                    src={customSetIconDataUrl(pSet)}
                                    alt=""
                                    width={16}
                                    height={16}
                                    style={{ objectFit: "contain" }}
                                  />
                                ),
                              }
                            : {}),
                        };
                      }),
                      {
                        value: ADD_PRINTING_VALUE,
                        label: "Add new printing",
                        leading: <Plus size={14} />,
                        dividerBefore: true,
                      },
                    ]}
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
          <section className={builderCss.pane} aria-label="Card rules">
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
                      Front
                    </ActionButton>
                    <ActionButton
                      treatment="compact-form"
                      emphasis={faceIndex === 1 ? "primary" : "neutral"}
                      onClick={() => setFaceIndex(1)}
                    >
                      Back
                    </ActionButton>
                  </div>
                )}
              </div>

              <div className={s.editorScroll}>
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
                      <TextField
                        id="cc-mana"
                        label="Mana cost"
                        hideLabel
                        treatment="compact-form"
                        placeholder="{2}{W}{U}"
                        value={activeFace.manaCost ?? ""}
                        onFocus={() => {
                          lastFocusedFieldRef.current = "mana";
                        }}
                        onValueChange={(val) =>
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
                        value={layout}
                        options={CUSTOM_CARD_LAYOUTS.map((value) => ({
                          value,
                          label: LAYOUT_LABELS[value],
                        }))}
                        onValueChange={(val) => {
                          setLayout(val as CustomCardLayout);
                          setIsDirty(true);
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
                        placeholder="Creature — Drake"
                        value={activeFace.typeLine}
                        onValueChange={(typeLine) => updateFace({ typeLine })}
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

                  {(isCreature || isPlaneswalker) && (
                    <div className={s.fieldRow2}>
                      {isCreature && (
                        <div className={s.fieldGroup}>
                          <span className={s.fieldLabel}>Power / Toughness</span>
                          <div className={s.ptRow}>
                            <TextField
                              label="Power"
                              hideLabel
                              treatment="compact-form"
                              placeholder="Power"
                              value={activeFace.power ?? ""}
                              onValueChange={(val) =>
                                updateFace({ power: val || null })
                              }
                            />
                            <TextField
                              label="Toughness"
                              hideLabel
                              treatment="compact-form"
                              placeholder="Toughness"
                              value={activeFace.toughness ?? ""}
                              onValueChange={(val) =>
                                updateFace({ toughness: val || null })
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
                          <TextField
                            id="cc-loyalty"
                            label="Starting loyalty"
                            hideLabel
                            treatment="compact-form"
                            placeholder="4"
                            value={activeFace.loyalty ?? ""}
                            onValueChange={(val) =>
                              updateFace({ loyalty: val || null })
                            }
                          />
                        </div>
                      )}
                    </div>
                  )}

                  <div className={s.formSectionDivider} />

                  <div className={s.fieldGroup}>
                    <div className={s.fieldLabelRow}>
                      <label className={s.fieldLabel} htmlFor="cc-rules">
                        Rules text
                      </label>
                      <div className={s.quietInlineRow}>
                        <ActionMenu
                          label="Insert symbol"
                          className={s.symbolMenu}
                          commands={QUICK_SYMBOLS.map(({ token, label }) => {
                            const iconSrc = manaSymbolDataUrl(token.slice(1, -1));
                            return {
                              id: token,
                              label,
                              ...(iconSrc
                                ? {
                                    leading: (
                                      <img
                                        src={iconSrc}
                                        alt=""
                                        width={16}
                                        height={16}
                                        style={{ display: "block" }}
                                      />
                                    ),
                                  }
                                : {}),
                            };
                          })}
                          onCommand={(token) => insertSymbol(token)}
                          trigger={
                            <ActionButton
                              treatment="compact-form"
                              icon={<Plus />}
                            >
                              Insert symbol
                            </ActionButton>
                          }
                        />
                        {standardizedOracleTexts && (
                          <ActionButton
                            treatment="compact-form"
                            icon={<Sparkles />}
                            onClick={handleStandardize}
                          >
                            Standardize phrasing
                          </ActionButton>
                        )}
                      </div>
                    </div>
                    <textarea
                      ref={rulesTextareaRef}
                      id="cc-rules"
                      className={s.rulesTextarea}
                      placeholder="Flying, vigilance&#10;When this creature enters, draw a card."
                      value={activeFace.oracleText}
                      onFocus={() => {
                        lastFocusedFieldRef.current = "rules";
                      }}
                      onChange={(e) =>
                        updateFace({ oracleText: e.target.value })
                      }
                    />
                    {!isCompiling && !playable && diagnostics.length > 0 && (
                      <div
                        className={s.diagnosticsList}
                        role="alert"
                        aria-label="Card rules issues"
                      >
                        {diagnostics.map((d, idx) => {
                          const formatted = formatCustomCardDiagnostic(d);
                          return (
                            <div
                              key={`${d.code}-${idx}`}
                              className={s.diagnosticItem}
                            >
                              <p className={s.diagnosticSummary}>
                                {formatted.summary}
                              </p>
                              {formatted.clause && (
                                <p className={s.diagnosticClause}>
                                  “{formatted.clause}”
                                </p>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </div>
              </div>
          </section>

          {/* Right Pane — Printing & artwork editor (same width/proportions as Deck & Cube Builder right pane) */}
          <section className={builderCss.pane} aria-label="Card printing">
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
                  <h3 className={s.formSectionTitle}>Release</h3>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Set</span>
                      <SelectMenu
                        label="Custom Set"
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
                                  label: `Edit ${activeSet.name}`,
                                  leading: <Pencil size={14} />,
                                  dividerBefore: true,
                                },
                              ]
                            : []),
                          {
                            value: CREATE_SET_VALUE,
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
                            updateActivePrinting({
                              setId: val === NO_SET_VALUE ? null : val,
                            });
                          }
                        }}
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <label className={s.fieldLabel} htmlFor="cc-collector-num">
                        Collector number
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

                <div className={s.formSectionDivider} />

                <div className={s.formSection}>
                  <h3 className={s.formSectionTitle}>Frame &amp; Finish</h3>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Frame style</span>
                      <SelectMenu
                        label="Frame style"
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
                  </div>

                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Frame color</span>
                      <SelectMenu
                        label="Frame color"
                        value={activePrinting.frameAccent}
                        options={CUSTOM_CARD_FRAME_ACCENTS.map((value) => ({
                          value,
                          label: ACCENT_LABELS[value],
                        }))}
                        onValueChange={(val) =>
                          updateActivePrinting({
                            frameAccent: val as CustomCardFrameAccent,
                          })
                        }
                      />
                    </div>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Foil &amp; finish</span>
                      <SelectMenu
                        label="Foil and finish"
                        value={activePrinting.finish}
                        options={CUSTOM_FOIL_FINISHES.map((item) => ({
                          value: item.value,
                          label: item.label,
                        }))}
                        onValueChange={(finish) =>
                          updateActivePrinting({ finish })
                        }
                      />
                    </div>
                  </div>
                </div>

                <div className={s.formSectionDivider} />

                <div className={s.formSection}>
                  <h3 className={s.formSectionTitle}>Illustration &amp; Flavor</h3>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Artwork</span>
                      <div className={s.quietInlineRow}>
                        {resolvedArtUrl && (
                          <img
                            src={resolvedArtUrl}
                            alt=""
                            className={s.artThumb}
                          />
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
                    <textarea
                      id="cc-flavor"
                      className={s.rulesTextarea}
                      style={{ minHeight: "76px" }}
                      placeholder="Optional italic flavor text…"
                      value={activePrinting.flavorTexts[faceIndex] ?? ""}
                      onChange={(e) => {
                        const nextFlavor: [string, string] = [
                          ...activePrinting.flavorTexts,
                        ];
                        nextFlavor[faceIndex] = e.target.value;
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

      {/* Create / Edit Custom Set Dialog (larger built-in icons OR monochrome-masked upload) */}
      <Dialog
        open={newSetOpen}
        title={editingSetId ? "Edit custom set" : "New custom set"}
        onClose={() => {
          setNewSetOpen(false);
          setEditingSetId(null);
        }}
        actions={
          <>
            <ActionButton
              treatment="compact-form"
              onClick={() => {
                setNewSetOpen(false);
                setEditingSetId(null);
              }}
            >
              Cancel
            </ActionButton>
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              onClick={handleSaveCustomSet}
            >
              {editingSetId ? "Save set" : "Create set"}
            </ActionButton>
          </>
        }
      >
        <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
          <div className={s.fieldRow2}>
            <div className={s.fieldGroup}>
              <label className={s.fieldLabel} htmlFor="cs-name">
                Set name
              </label>
              <TextField
                id="cs-name"
                label="Set name"
                hideLabel
                treatment="compact-form"
                placeholder="Quzzar's Horizons"
                value={newSetName}
                onValueChange={setNewSetName}
              />
            </div>
            <div className={s.fieldGroup}>
              <label className={s.fieldLabel} htmlFor="cs-code">
                Set code
              </label>
              <TextField
                id="cs-code"
                label="Set code"
                hideLabel
                treatment="compact-form"
                placeholder="QZH"
                value={newSetCode}
                onValueChange={(v) => setNewSetCode(v.toUpperCase().slice(0, 5))}
              />
            </div>
          </div>

          <div className={s.fieldGroup}>
            <span className={s.fieldLabel}>Set symbol</span>
            <div className={s.iconPickerGrid}>
              {BUILTIN_SET_ICONS.map((icon) => {
                const selected =
                  newSetIconKind === "builtin" && newSetBuiltinIcon === icon.id;
                return (
                  <button
                    key={icon.id}
                    type="button"
                    className={s.iconChoice}
                    data-selected={selected}
                    title={icon.label}
                    aria-label={icon.label}
                    onClick={() => {
                      setNewSetIconKind("builtin");
                      setNewSetBuiltinIcon(icon.id);
                    }}
                  >
                    <svg
                      viewBox="0 0 24 24"
                      width={24}
                      height={24}
                      fill="#e8dcc4"
                      aria-hidden="true"
                    >
                      <path d={icon.svgPath} fillRule="evenodd" />
                    </svg>
                  </button>
                );
              })}
            </div>
          </div>

          <div className={s.fieldGroup}>
            <span className={s.fieldLabel}>Custom icon</span>
            <div className={s.customSymbolCard}>
              <div className={s.customSymbolPreviewGroup}>
                <div className={s.customSymbolSwatch} aria-hidden="true">
                  {newSetIconKind === "upload" && newSetUploadedIcon ? (
                    <img
                      src={newSetUploadedIcon}
                      alt=""
                      width={26}
                      height={26}
                      style={{ objectFit: "contain", display: "block" }}
                    />
                  ) : (
                    <svg
                      viewBox="0 0 24 24"
                      width={24}
                      height={24}
                      fill="#e8dcc4"
                    >
                      <path
                        fillRule="evenodd"
                        d={
                          (
                            BUILTIN_SET_ICONS.find(
                              (entry) => entry.id === newSetBuiltinIcon,
                            ) ?? BUILTIN_SET_ICONS[0]!
                          ).svgPath
                        }
                      />
                    </svg>
                  )}
                </div>
                <div className={s.rarityPreviewRow} aria-label="Rarity preview">
                  {(
                    [
                      { key: "common", fill: "#1b1d22", bg: "rgba(255,255,255,0.72)" },
                      { key: "uncommon", fill: "#9eb2c7", bg: "rgba(255,255,255,0.06)" },
                      { key: "rare", fill: "#d4ab48", bg: "rgba(255,255,255,0.06)" },
                      { key: "mythic", fill: "#dc5e28", bg: "rgba(255,255,255,0.06)" },
                    ] as const
                  ).map((r) => (
                    <span
                      key={r.key}
                      className={s.rarityPreviewChip}
                      style={{ background: r.bg }}
                      title={r.key}
                    >
                      {newSetIconKind === "upload" && newSetUploadedIcon ? (
                        <span
                          style={{
                            width: "16px",
                            height: "16px",
                            backgroundColor: r.fill,
                            WebkitMaskImage: `url("${newSetUploadedIcon}")`,
                            maskImage: `url("${newSetUploadedIcon}")`,
                            WebkitMaskRepeat: "no-repeat",
                            maskRepeat: "no-repeat",
                            WebkitMaskPosition: "center",
                            maskPosition: "center",
                            WebkitMaskSize: "contain",
                            maskSize: "contain",
                            display: "block",
                          }}
                        />
                      ) : (
                        <svg
                          viewBox="0 0 24 24"
                          width={16}
                          height={16}
                          fill={r.fill}
                        >
                          <path
                            fillRule="evenodd"
                            d={
                              (
                                BUILTIN_SET_ICONS.find(
                                  (entry) => entry.id === newSetBuiltinIcon,
                                ) ?? BUILTIN_SET_ICONS[0]!
                              ).svgPath
                            }
                          />
                        </svg>
                      )}
                    </span>
                  ))}
                </div>
              </div>
              <input
                ref={setIconInputRef}
                type="file"
                accept="image/svg+xml,image/png,image/webp"
                hidden
                onChange={(e) => void handleSetIconUpload(e)}
              />
              <ActionButton
                treatment="compact-form"
                icon={<Upload />}
                onClick={() => setIconInputRef.current?.click()}
              >
                Upload
              </ActionButton>
            </div>
          </div>
        </div>
      </Dialog>

      <UnsavedChangesDialog
        open={leaveConfirmOpen}
        itemName={faces[0]?.name.trim() || "Untitled"}
        isSaving={isSaving}
        onClose={() => setLeaveConfirmOpen(false)}
        onDiscard={() => void navigate("/open-play/custom-cards")}
        onSave={() =>
          void handleSave({ skipRedirect: true }).then((revId) =>
            revId
              ? void navigate("/open-play/custom-cards")
              : setLeaveConfirmOpen(false),
          )
        }
      />
    </section>
  );
}
