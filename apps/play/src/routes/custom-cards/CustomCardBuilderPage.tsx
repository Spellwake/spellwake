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
  Copy,
  ImagePlus,
  LoaderCircle,
  MoreVertical,
  Pencil,
  PenNib,
  Plus,
  RefreshCw,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  Dialog,
  SelectMenu,
  SplitStageBackdrop,
  TextField,
  Tooltip,
  renderCardFrameToPngBytes,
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
  type CustomCardFileV1,
  type CustomCardFrameAccent,
  type CustomCardLayout,
  type CustomCardRarity,
} from "@spellwake/application-contracts";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { UnsavedChangesDialog } from "../../components/UnsavedChangesDialog";
import { visibleFinishLabel } from "../../cosmetics/card-foils";
import { embedMetadataInPng } from "../../custom-cards/codec";
import {
  createEmptyDraftFace,
  type StudioDraftFace,
  type VaultCard,
} from "../../custom-cards/studio-draft";
import { normalizeTypeLine } from "../../custom-cards/type-line";
import * as builderCss from "../builder/builder.css";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { CustomCardArtworkModal } from "./CustomCardArtworkModal";
import {
  CardRichTextEditor,
  ManaCostEditor,
  stripCardRichMarkup,
} from "./CardRichTextEditor";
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
    useState<BuiltinSetIconId>("sparkles");
  const [newSetUploadedIcon, setNewSetUploadedIcon] = useState<string | null>(
    null,
  );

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
        typeLine: normalizeTypeLine(f.typeLine) || "Card",
        oracleText: stripCardRichMarkup(f.oracleText),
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

  const hasRulesText = faces.some((f) => f.oracleText.trim().length > 0);

  const handleStandardize = async () => {
    if (isStandardizing || !hasRulesText) return;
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
      if (!data.changed) {
        if (data.compileReport) {
          setCompileReport(data.compileReport);
        }
        toast.info("Rules phrasing is already standardized.");
        return;
      }
      if (data.compileReport) {
        setCompileReport(data.compileReport);
      }
      setFaces((prev) =>
        prev.map((face, idx) => {
          const updated = data.faces[idx];
          if (!updated) return face;
          return {
            ...face,
            oracleText: updated.oracleText,
          };
        }),
      );
      setIsDirty(true);
      toast.success("Standardized rules phrasing.");
    } finally {
      setIsStandardizing(false);
    }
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
        typeLine: normalizeTypeLine(f.typeLine) || "Card",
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

  const buildCardFile = (): CustomCardFileV1 => {
    const primaryPrinting = printings[0] ?? activePrinting;
    return {
      schema: "spellwake-custom-card-v1",
      layout,
      rarity,
      collectorNote: activeSet
        ? `${activeSet.code.toUpperCase()} #${primaryPrinting.collectorNumber}`
        : null,
      faces: faces.map((f, idx) => ({
        name: f.name.trim() || "Untitled Card",
        manaCost: f.manaCost,
        typeLine: normalizeTypeLine(f.typeLine) || "Card",
        oracleText: f.oracleText,
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
        flavorText:
          (primaryPrinting.flavorTexts[idx] || f.flavorText || "").trim() ||
          null,
        frameAccent: idx === 0 ? primaryPrinting.frameAccent : f.frameAccent,
        art: null,
      })),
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
        oracleText: f.oracleText,
        power: f.power,
        toughness: f.toughness,
        loyalty: f.loyalty,
        defense: f.defense,
        colorIndicator: f.colorIndicator,
      })),
      visualFrameAccents: faces.map((f, idx) =>
        idx === 0 ? primaryPrinting.frameAccent : f.frameAccent,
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
    });
    if (!res.ok) {
      toast.error(res.message);
      return;
    }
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
    toast.success("Card duplicated.");
    void navigate(`/open-play/custom-cards/${res.cardId}`);
  };

  const handleExport = async () => {
    const slug = (faces[0]?.name.trim() || "custom-card")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-");
    try {
      const pngBytes = await renderCardFrameToPngBytes(frameInput, {
        width: 745,
      });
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
      toast.success("Card exported.");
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
    setPrintingsMap((prev) => {
      const next = { ...prev };
      delete next[cardId];
      return next;
    });
    setIsDirty(false);
    toast.success(result === "deleted" ? "Card deleted." : "Card archived.");
    void navigate("/open-play/custom-cards", { replace: true });
  };

  const leave = () => {
    if (isDirty) setLeaveConfirmOpen(true);
    else void navigate("/open-play/custom-cards");
  };

  const hasCompileReport = compileReport !== null;
  const playable = compileReport?.stage2Playable ?? false;
  const diagnostics = compileReport?.diagnostics ?? [];
  const engineState = showCompileSpinner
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
        {(() => {
          const statusLabel = playable ? "Playable" : "Unplayable";
          const diagnosticSummary =
            !showCompileSpinner && hasCompileReport && !playable && diagnostics[0]
              ? formatCustomCardDiagnostic(diagnostics[0]).summary
              : null;
          const tooltipText = showCompileSpinner
            ? null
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
                <span>{statusLabel}</span>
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
                <div className={s.printingPickerWrap}>
                  <SelectMenu
                    label="Printing"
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

                  {(isCreature || isPlaneswalker) && (
                    <div className={s.fieldRow2}>
                      {isCreature && (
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
                    <label className={s.fieldLabel} htmlFor="cc-rules">
                      Rules text
                    </label>
                    <CardRichTextEditor
                      id="cc-rules"
                      ariaLabel="Rules text"
                      placeholder="Flying, vigilance"
                      value={activeFace.oracleText}
                      toolbarRightExtra={
                        isStandardizing ||
                        (hasCompileReport &&
                          !playable &&
                          diagnostics.length > 0 &&
                          hasRulesText) ? (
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
                    {hasCompileReport && !playable && diagnostics.length > 0 && (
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
                            {diagnostics.length === 1
                              ? "1 issue"
                              : `${diagnostics.length} issues`}
                          </span>
                          <span
                            className={s.sectionCutTail}
                            aria-hidden="true"
                          />
                        </div>
                        <ul className={s.diagnosticsList}>
                          {diagnostics.map((d, idx) => {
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
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Release</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
                  </div>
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

                <div className={s.formSection}>
                  <div className={s.sectionHeader}>
                    <span className={s.sectionCutLead} aria-hidden="true" />
                    <h3 className={s.formSectionTitle}>Frame &amp; Finish</h3>
                    <span className={s.sectionCutTail} aria-hidden="true" />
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
              {editingSetId ? "Save" : "Create"}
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
