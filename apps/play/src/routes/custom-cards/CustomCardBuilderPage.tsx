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
  Play,
  Plus,
  RefreshCw,
  Sparkles,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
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
import { processFaceArtFile } from "../../custom-cards/art-processor";
import {
  createEmptyDraftFace,
  type StudioDraftFace,
  type VaultCard,
} from "../../custom-cards/studio-draft";
import * as builderCss from "../builder/builder.css";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { PatreonSupportModal } from "./PatreonSupportModal";
import type { ImportedStudioCardPayload } from "./ImportCardModal";
import {
  BUILTIN_SET_ICONS,
  CUSTOM_BORDER_COLORS,
  CUSTOM_FOIL_FINISHES,
  CUSTOM_FRAME_STYLES,
  buildCustomCardFrameInput,
  createDefaultPrinting,
  customCardPrintingsAtom,
  customSetIconDataUrl,
  customSetsAtom,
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

const QUICK_SYMBOLS = [
  "{W}",
  "{U}",
  "{B}",
  "{R}",
  "{G}",
  "{C}",
  "{X}",
  "{T}",
  "{Q}",
  "{E}",
] as const;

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
  const [editorTab, setEditorTab] = useState<"rules" | "printing">("rules");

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
  const [isStandardizing, setIsStandardizing] = useState(false);
  const [isLaunchingTest, setIsLaunchingTest] = useState(false);
  const [compileReport, setCompileReport] =
    useState<CustomCardCompileResult | null>(null);
  const [patreonOpen, setPatreonOpen] = useState(false);
  const [leaveConfirmOpen, setLeaveConfirmOpen] = useState(false);

  // New Custom Set modal state
  const [newSetOpen, setNewSetOpen] = useState(false);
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
  const artFileInputRef = useRef<HTMLInputElement | null>(null);
  const setIconInputRef = useRef<HTMLInputElement | null>(null);

  const activePrinting =
    printings.find((p) => p.id === activePrintingId) ?? printings[0]!;
  const activeSet =
    customSets.find((entry) => entry.id === activePrinting.setId) ?? null;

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
  const resolvedArtUrl =
    activePrinting.artDataUrls[faceIndex] ??
    resolvedFaces[faceIndex]?.artUrl ??
    null;

  const frameInput = useMemo(
    () =>
      buildCustomCardFrameInput({
        layout,
        rarity,
        faces: resolvedFaces,
        faceIndex,
        printing: activePrinting,
        setCode: activeSet?.code ?? null,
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

  const handleStandardize = async () => {
    setIsStandardizing(true);
    const res = await source.standardize(
      faces.map((f) => ({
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
    );
    setIsStandardizing(false);
    if (!res) {
      toast.error("Could not standardize phrasing right now.");
      return;
    }
    if (!res.changed) {
      toast.success("Phrasing already matches canonical MTG wording.");
      return;
    }
    setFaces((prev) =>
      prev.map((face, idx) => ({
        ...face,
        oracleText: res.faces[idx]?.oracleText ?? face.oracleText,
      })),
    );
    setIsDirty(true);
    toast.success("Standardized rules phrasing.");
  };

  const handleArtUpload = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      const processed = await processFaceArtFile(file);
      const nextUrls: [string | null, string | null] = [
        ...activePrinting.artDataUrls,
      ];
      nextUrls[faceIndex] = processed.dataUrl;
      updateActivePrinting({ artDataUrls: nextUrls });
      updateFace({
        artUrl: processed.dataUrl,
        artMimeType: processed.mimeType,
        artBase64: processed.base64,
        copyFromRevisionId: null,
      });
      toast.success("Artwork updated.");
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not process artwork file.",
      );
    }
  };

  const handleSetIconUpload = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        setNewSetUploadedIcon(reader.result);
        setNewSetIconKind("upload");
      }
    };
    reader.readAsDataURL(file);
  };

  const handleCreateCustomSet = () => {
    const trimmedName = newSetName.trim();
    const trimmedCode = newSetCode
      .trim()
      .toUpperCase()
      .replace(/[^A-Z0-9]/g, "")
      .slice(0, 5);
    if (!trimmedName || !trimmedCode) {
      toast.error("Enter a set name and 3-letter set code.");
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
    setCustomSets((prev) => [...prev, created]);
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
    setEditorTab("printing");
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
    setPrintingsMap((prev) => ({
      ...prev,
      [res.cardId]: printings,
    }));
    setIsDirty(false);
    toast.success("Custom card saved.");
    if (!existingCard && !options?.skipRedirect) {
      void navigate(`/open-play/custom-cards/${res.cardId}`, { replace: true });
    }
    return res.revisionId;
  };

  const handleQuickTest = async () => {
    if (!source.isPatron) {
      setPatreonOpen(true);
      return;
    }
    let revToTest = revisionId;
    if (isDirty || !revToTest) {
      revToTest = await handleSave();
      if (!revToTest) return;
    }
    setIsLaunchingTest(true);
    const res = await source.quickTest(revToTest, false);
    setIsLaunchingTest(false);
    if (res.ok) {
      void navigate(`/match/${res.roomId}`);
    } else {
      toast.error(res.message);
    }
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
        <ActionButton
          treatment="compact-form"
          icon={<Play />}
          pending={isLaunchingTest}
          disabled={!playable || isLaunchingTest}
          onClick={() => void handleQuickTest()}
        >
          Quick test
        </ActionButton>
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
        <div className={s.builderPanes}>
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
                  size="builder"
                />
                {isTwoFaced && (
                  <ActionButton
                    treatment="compact-form"
                    icon={<RefreshCw />}
                    onClick={() => setFaceIndex((idx) => (idx === 0 ? 1 : 0))}
                  >
                    {faceIndex === 0 ? "Show back face" : "Show front face"}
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

          {/* Right Pane — Quiet hairline-divided Rules & Printing editor */}
          <div className={builderCss.pane}>
            <div className={s.editorPaneBody}>
              <div className={s.editorTabs}>
                <div className={s.tabStrip} role="tablist" aria-label="Editor sections">
                  <button
                    type="button"
                    role="tab"
                    aria-selected={editorTab === "rules"}
                    className={s.tabButton}
                    onClick={() => setEditorTab("rules")}
                  >
                    Rules
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={editorTab === "printing"}
                    className={s.tabButton}
                    onClick={() => setEditorTab("printing")}
                  >
                    Printing ({activePrinting.label})
                  </button>
                </div>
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

              {editorTab === "rules" ? (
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

                  <div className={s.fieldGroup}>
                    <span className={s.fieldLabel}>Insert symbol</span>
                    <div className={s.symbolBar}>
                      {QUICK_SYMBOLS.map((sym) => {
                        const iconSrc = manaSymbolDataUrl(sym.slice(1, -1));
                        return (
                          <button
                            key={sym}
                            type="button"
                            className={s.symbolBtn}
                            title={`Insert ${sym}`}
                            aria-label={`Insert ${sym}`}
                            onClick={() => insertSymbol(sym)}
                          >
                            {iconSrc ? (
                              <img
                                src={iconSrc}
                                alt={sym}
                                className={s.symbolImg}
                                draggable={false}
                              />
                            ) : (
                              <span>{sym.slice(1, -1)}</span>
                            )}
                          </button>
                        );
                      })}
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

                  <div className={s.fieldGroup}>
                    <div className={s.fieldLabelRow}>
                      <label className={s.fieldLabel} htmlFor="cc-rules">
                        Rules text
                      </label>
                      <ActionButton
                        treatment="compact-form"
                        icon={<Sparkles />}
                        pending={isStandardizing}
                        disabled={
                          isStandardizing || !activeFace.oracleText.trim()
                        }
                        onClick={() => void handleStandardize()}
                      >
                        Standardize phrasing
                      </ActionButton>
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
                  </div>

                  <div className={s.engineCard} data-state={engineState}>
                    <div className={s.engineCardHead}>
                      <span className={s.engineTitle}>Rules engine</span>
                      <span className={s.engineStatus} data-state={engineState}>
                        {isCompiling
                          ? "Checking…"
                          : playable
                            ? "Playable"
                            : "Not playable"}
                      </span>
                    </div>
                    {!isCompiling && !playable && diagnostics.length > 0 && (
                      <div className={s.engineIssues}>
                        {diagnostics.slice(0, 2).map((d, idx) => (
                          <p
                            key={`${d.code}-${idx}`}
                            className={s.engineIssueText}
                          >
                            {d.message}
                          </p>
                        ))}
                      </div>
                    )}
                  </div>
                </div>
              ) : (
                <div className={s.editorScroll}>
                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <div className={s.fieldLabelRow}>
                        <label className={s.fieldLabel} htmlFor="cc-print-label">
                          Printing label
                        </label>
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
                      <TextField
                        id="cc-print-label"
                        label="Printing label"
                        hideLabel
                        treatment="compact-form"
                        placeholder="Borderless Foil"
                        value={activePrinting.label}
                        onValueChange={(label) =>
                          updateActivePrinting({ label })
                        }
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

                  <div className={s.fieldRow2}>
                    <div className={s.fieldGroup}>
                      <span className={s.fieldLabel}>Custom Set</span>
                      <div className={s.quietInlineRow}>
                        <div style={{ flex: 1, minWidth: 160 }}>
                          <SelectMenu
                            label="Custom Set"
                            value={activePrinting.setId ?? NO_SET_VALUE}
                            options={[
                              { value: NO_SET_VALUE, label: "No set" },
                              ...customSets.map((set) => ({
                                value: set.id,
                                label: `${set.name} (${set.code.toUpperCase()})`,
                              })),
                            ]}
                            onValueChange={(val) =>
                              updateActivePrinting({
                                setId: val === NO_SET_VALUE ? null : val,
                              })
                            }
                          />
                        </div>
                        <ActionButton
                          treatment="compact-form"
                          icon={<Plus />}
                          onClick={() => setNewSetOpen(true)}
                        >
                          New set
                        </ActionButton>
                      </div>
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
                      <span className={s.fieldLabel}>Frame accent</span>
                      <SelectMenu
                        label="Frame accent"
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
                    <div className={s.fieldLabelRow}>
                      <span className={s.fieldLabel}>Artwork</span>
                      {resolvedArtUrl &&
                        (activeFace.zoom !== 1 ||
                          activeFace.cropX !== 0 ||
                          activeFace.cropY !== 0) && (
                          <ActionButton
                            treatment="compact-form"
                            onClick={() =>
                              updateFace({ zoom: 1, cropX: 0, cropY: 0 })
                            }
                          >
                            Reset framing
                          </ActionButton>
                        )}
                    </div>
                    <div className={s.quietInlineRow}>
                      {resolvedArtUrl && (
                        <img
                          src={resolvedArtUrl}
                          alt=""
                          className={s.artThumb}
                        />
                      )}
                      <input
                        ref={artFileInputRef}
                        type="file"
                        accept="image/png,image/jpeg,image/webp"
                        hidden
                        onChange={(e) => void handleArtUpload(e)}
                      />
                      <ActionButton
                        treatment="compact-form"
                        icon={<ImagePlus />}
                        onClick={() => artFileInputRef.current?.click()}
                      >
                        {resolvedArtUrl ? "Replace artwork" : "Upload artwork"}
                      </ActionButton>
                      {resolvedArtUrl && (
                        <ActionButton
                          treatment="compact-form"
                          onClick={() => {
                            const nextUrls: [string | null, string | null] = [
                              ...activePrinting.artDataUrls,
                            ];
                            nextUrls[faceIndex] = null;
                            updateActivePrinting({ artDataUrls: nextUrls });
                            updateFace({
                              artUrl: null,
                              artBase64: null,
                              artMimeType: null,
                              copyFromRevisionId: null,
                            });
                          }}
                        >
                          Remove art
                        </ActionButton>
                      )}
                    </div>
                    {resolvedArtUrl && (
                      <div className={s.artFramingGrid}>
                        <label className={s.fieldGroup}>
                          <span className={s.sliderLabelRow}>
                            <span>Zoom</span>
                            <span>{Math.round((activeFace.zoom || 1) * 100)}%</span>
                          </span>
                          <input
                            type="range"
                            min={1}
                            max={2.4}
                            step={0.05}
                            value={activeFace.zoom || 1}
                            className={s.rangeSlider}
                            onChange={(e) =>
                              updateFace({ zoom: Number(e.target.value) })
                            }
                          />
                        </label>
                        <label className={s.fieldGroup}>
                          <span className={s.sliderLabelRow}>
                            <span>Horizontal</span>
                            <span>{Math.round((activeFace.cropX || 0) * 100)}%</span>
                          </span>
                          <input
                            type="range"
                            min={-1}
                            max={1}
                            step={0.05}
                            value={activeFace.cropX || 0}
                            className={s.rangeSlider}
                            onChange={(e) =>
                              updateFace({ cropX: Number(e.target.value) })
                            }
                          />
                        </label>
                        <label className={s.fieldGroup}>
                          <span className={s.sliderLabelRow}>
                            <span>Vertical</span>
                            <span>{Math.round((activeFace.cropY || 0) * 100)}%</span>
                          </span>
                          <input
                            type="range"
                            min={-1}
                            max={1}
                            step={0.05}
                            value={activeFace.cropY || 0}
                            className={s.rangeSlider}
                            onChange={(e) =>
                              updateFace({ cropY: Number(e.target.value) })
                            }
                          />
                        </label>
                      </div>
                    )}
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
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Create Custom Set Dialog (built-in icon picker OR SVG/PNG upload) */}
      <Dialog
        open={newSetOpen}
        title="New custom set"
        onClose={() => setNewSetOpen(false)}
        actions={
          <>
            <ActionButton
              treatment="compact-form"
              onClick={() => setNewSetOpen(false)}
            >
              Cancel
            </ActionButton>
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              onClick={handleCreateCustomSet}
            >
              Create set
            </ActionButton>
          </>
        }
      >
        <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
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
                      width={18}
                      height={18}
                      fill="#e8dcc4"
                      aria-hidden="true"
                    >
                      <path d={icon.svgPath} />
                    </svg>
                  </button>
                );
              })}
            </div>
            <div className={s.quietInlineRow} style={{ marginTop: "6px" }}>
              <input
                ref={setIconInputRef}
                type="file"
                accept="image/svg+xml,image/png,image/webp"
                hidden
                onChange={handleSetIconUpload}
              />
              <ActionButton
                treatment="compact-form"
                icon={<Upload />}
                onClick={() => setIconInputRef.current?.click()}
              >
                Upload custom icon
              </ActionButton>
              {newSetIconKind === "upload" && newSetUploadedIcon && (
                <img
                  src={newSetUploadedIcon}
                  alt="Uploaded set icon"
                  width={22}
                  height={22}
                  style={{ objectFit: "contain" }}
                />
              )}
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

      <PatreonSupportModal
        open={patreonOpen}
        previewCard={frameInput}
        onClose={() => setPatreonOpen(false)}
        onConnectPatreon={async () => {
          setPatreonOpen(false);
          void navigate("/collection/decks?account=supporter");
        }}
      />
    </section>
  );
}
