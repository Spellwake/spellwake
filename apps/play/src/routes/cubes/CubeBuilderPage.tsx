import { useMemo, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import {
  ActionButton,
  Dialog,
  SettingSwitch,
  TextField,
  toast,
} from "@spellwake/ui";
import { ChevronLeft, Download, Plus, Save, Upload } from "@spellwake/ui/icons";
import type { CubeMode, CubeRules } from "@spellwake/application-contracts";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { useFrameMode } from "../frame-mode";
import {
  DEFAULT_COMMANDER_RULES,
  DEFAULT_STANDARD_RULES,
  DEMO_CUSTOM_CARDS,
  DEMO_SEARCH_CATALOG,
  type CubeBuilderCard,
  type CubeWorkspaceItem,
} from "./cube-demo-data";
import * as s from "./cubes.css";

const MIN_PLAYABLE_CARDS = 180;

export interface CubeBuilderPageProps {
  initialCubes: CubeWorkspaceItem[];
  initialCubeId?: string | undefined;
  hasCustomCardsTier: boolean;
  onSaveRevision?: ((cube: CubeWorkspaceItem) => Promise<{ ok: boolean; message?: string }>) | undefined;
  onCreateCube?: ((input: {
    name: string;
    mode: CubeMode;
    isCommanderCube: boolean;
    description: string | null;
  }) => Promise<{ ok: boolean; cubeId?: string; message?: string }>) | undefined;
}

function CardCostIcons({ cost }: { cost: readonly string[] }): ReactElement {
  return (
    <span className={s.cost}>
      {cost.map((sym, idx) => (
        <img key={`${sym}-${idx}`} src={manaSymbolUrl(sym)} alt={sym} />
      ))}
    </span>
  );
}

export function CubeBuilderPage({
  initialCubes,
  initialCubeId,
  hasCustomCardsTier,
  onSaveRevision,
  onCreateCube,
}: CubeBuilderPageProps): ReactElement {
  const navigate = useNavigate();
  const frameMode = useFrameMode();
  const [cubes, setCubes] = useState<CubeWorkspaceItem[]>(initialCubes);
  const [activeId, setActiveId] = useState<string>(
    initialCubeId && initialCubes.some((c) => c.id === initialCubeId)
      ? initialCubeId
      : (initialCubes[0]?.id ?? ""),
  );
  const activeCube =
    cubes.find((c) => c.id === activeId) ??
    cubes[0] ?? {
      id: "empty-cube",
      mode: "open" as CubeMode,
      name: "Untitled Cube",
      description: null,
      faceCardId: null,
      rules: DEFAULT_STANDARD_RULES,
      entries: [],
      updatedAt: new Date().toISOString(),
    };

  const [leftTab, setLeftTab] = useState<"inspector" | "rules" | "custom">("inspector");
  const [selectedCardId, setSelectedCardId] = useState<string | null>(
    activeCube?.entries[0]?.id ?? null,
  );
  const [listFilter, setListFilter] = useState("");
  const [tagFilter, setTagFilter] = useState<string>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [newTagText, setNewTagText] = useState("");
  const [isSaving, setIsSaving] = useState(false);

  // Dialogs
  const [showCreateDialog, setShowCreateDialog] = useState(false);
  const [newCubeName, setNewCubeName] = useState("");
  const [newCubeMode, setNewCubeMode] = useState<CubeMode>("open");
  const [newCubeCommander, setNewCubeCommander] = useState(false);
  const [newCubeDesc, setNewCubeDesc] = useState("");

  const [showImportExport, setShowImportExport] = useState(false);
  const [ioTab, setIoTab] = useState<"import" | "export">("import");
  const [importText, setImportText] = useState("");

  const updateActiveCube = (updater: (cube: CubeWorkspaceItem) => CubeWorkspaceItem): void => {
    setCubes((prev) => prev.map((c) => (c.id === activeCube.id ? updater(c) : c)));
  };

  const totalCards = useMemo(
    () => activeCube.entries.reduce((sum, e) => sum + e.quantity, 0),
    [activeCube.entries],
  );
  const isPlayable = totalCards >= MIN_PLAYABLE_CARDS;
  const meterPct = Math.min(100, Math.round((totalCards / MIN_PLAYABLE_CARDS) * 100));

  const allTags = useMemo(() => {
    const counts = new Map<string, number>();
    for (const entry of activeCube.entries) {
      for (const tag of entry.tags) {
        counts.set(tag, (counts.get(tag) ?? 0) + entry.quantity);
      }
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  }, [activeCube.entries]);

  const filteredEntries = useMemo(() => {
    const q = listFilter.trim().toLowerCase();
    return activeCube.entries.filter((entry) => {
      if (tagFilter !== "all" && !entry.tags.includes(tagFilter)) return false;
      if (q && !entry.name.toLowerCase().includes(q) && !entry.tags.some((t) => t.includes(q))) {
        return false;
      }
      return true;
    });
  }, [activeCube.entries, listFilter, tagFilter]);

  const groupedEntries = useMemo(() => {
    const order = [
      "White",
      "Blue",
      "Black",
      "Red",
      "Green",
      "Multicolor",
      "Colorless",
      "Land",
    ] as const;
    return order
      .map((group) => ({
        group,
        items: filteredEntries.filter((e) => e.colorGroup === group),
      }))
      .filter((g) => g.items.length > 0);
  }, [filteredEntries]);

  const selectedCard =
    activeCube.entries.find((e) => e.id === selectedCardId) ?? activeCube.entries[0] ?? null;

  const searchResults = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return DEMO_SEARCH_CATALOG.filter((card) => {
      if (activeCube.mode === "collection" && (card.ownedQty ?? 0) < 1) return false;
      if (!q) return true;
      return (
        card.name.toLowerCase().includes(q) ||
        card.typeLine.toLowerCase().includes(q) ||
        card.oracleText.toLowerCase().includes(q)
      );
    });
  }, [searchQuery, activeCube.mode]);

  const slotSum = useMemo(() => {
    if (activeCube.rules.collationMode !== "tagged_slots" || !activeCube.rules.collationSlots) {
      return activeCube.rules.packSize;
    }
    return activeCube.rules.collationSlots.reduce((acc, sl) => acc + sl.count, 0);
  }, [activeCube.rules]);

  const exportText = useMemo(
    () =>
      activeCube.entries
        .flatMap((e) =>
          Array.from({ length: Math.min(e.quantity, 4) }, () =>
            e.tags.length > 0
              ? `${e.name} ${e.tags.map((t) => `#${t}`).join(" ")}`
              : e.name,
          ),
        )
        .join("\n"),
    [activeCube.entries],
  );

  const handleAddCard = (card: Omit<CubeBuilderCard, "id" | "quantity" | "tags">): void => {
    updateActiveCube((cube) => {
      const existing = cube.entries.find((e) => e.name === card.name);
      if (existing) {
        return {
          ...cube,
          entries: cube.entries.map((e) =>
            e.id === existing.id ? { ...e, quantity: Math.min(99, e.quantity + 1) } : e,
          ),
        };
      }
      const next: CubeBuilderCard = {
        ...card,
        id: `entry-${crypto.randomUUID().slice(0, 8)}`,
        quantity: 1,
        tags: card.isCustom ? ["custom"] : [],
      };
      setSelectedCardId(next.id);
      return { ...cube, entries: [next, ...cube.entries] };
    });
    toast.success(`Added ${card.name}`);
  };

  const handleAddTag = (): void => {
    const clean = newTagText.trim().toLowerCase().replace(/^#/, "");
    if (!clean || !selectedCard) return;
    if (clean.length > 32) {
      toast.error("Tags must be 32 characters or fewer.");
      return;
    }
    updateActiveCube((cube) => ({
      ...cube,
      entries: cube.entries.map((e) =>
        e.id === selectedCard.id && !e.tags.includes(clean)
          ? { ...e, tags: [...e.tags, clean] }
          : e,
      ),
    }));
    setNewTagText("");
  };

  const handleRemoveTag = (cardId: string, tag: string): void => {
    updateActiveCube((cube) => ({
      ...cube,
      entries: cube.entries.map((e) =>
        e.id === cardId ? { ...e, tags: e.tags.filter((t) => t !== tag) } : e,
      ),
    }));
  };

  const handleUpdateRules = (patch: Partial<CubeRules>): void => {
    updateActiveCube((cube) => ({
      ...cube,
      rules: { ...cube.rules, ...patch },
    }));
  };

  const handleToggleCommanderCube = (enabled: boolean): void => {
    handleUpdateRules(enabled ? DEFAULT_COMMANDER_RULES : DEFAULT_STANDARD_RULES);
  };

  const handleSave = async (): Promise<void> => {
    if (
      activeCube.rules.collationMode === "tagged_slots" &&
      slotSum !== activeCube.rules.packSize
    ) {
      toast.error(`Tagged slots sum to ${slotSum}, must equal pack size (${activeCube.rules.packSize}).`);
      return;
    }
    setIsSaving(true);
    try {
      if (onSaveRevision) {
        const res = await onSaveRevision(activeCube);
        if (!res.ok) {
          toast.error(res.message ?? "Could not save cube revision.");
          return;
        }
      }
      toast.success(`Saved revision for ${activeCube.name}`);
    } finally {
      setIsSaving(false);
    }
  };

  const handleCreate = async (): Promise<void> => {
    const name = newCubeName.trim();
    if (!name) {
      toast.error("Enter a cube name.");
      return;
    }
    let createdId = `cube-${crypto.randomUUID().slice(0, 8)}`;
    if (onCreateCube) {
      const res = await onCreateCube({
        name,
        mode: newCubeMode,
        isCommanderCube: newCubeCommander,
        description: newCubeDesc.trim() || null,
      });
      if (!res.ok) {
        toast.error(res.message ?? "Could not create cube.");
        return;
      }
      if (res.cubeId) createdId = res.cubeId;
    }
    const created: CubeWorkspaceItem = {
      id: createdId,
      mode: newCubeMode,
      name,
      description: newCubeDesc.trim() || null,
      faceCardId: null,
      rules: newCubeCommander ? DEFAULT_COMMANDER_RULES : DEFAULT_STANDARD_RULES,
      entries: [],
      updatedAt: new Date().toISOString(),
    };
    setCubes((prev) => [created, ...prev]);
    setActiveId(created.id);
    setSelectedCardId(null);
    setShowCreateDialog(false);
    setNewCubeName("");
    setNewCubeDesc("");
    toast.success(`Created ${name}`);
  };

  const handleImportCubeCobra = (): void => {
    const lines = importText
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith("//") && !l.toLowerCase().startsWith("name,"));
    if (lines.length === 0) {
      toast.error("Paste at least one card name.");
      return;
    }
    const imported: CubeBuilderCard[] = lines.map((line, idx) => {
      const rawName = (line.includes(",") ? (line.split(",")[0] ?? line) : line)
        .replace(/^"|"$/g, "")
        .trim();
      const tokens = rawName.split(/\s+/);
      const tags = tokens
        .filter((tok) => tok.startsWith("#"))
        .map((tok) => tok.slice(1).toLowerCase());
      const cleanName = tokens.filter((tok) => !tok.startsWith("#")).join(" ");
      return {
        id: `imp-${idx}-${Date.now()}`,
        definitionId: `33333333-3333-4333-8333-${String(idx + 1).padStart(12, "0")}`,
        customCardRevisionId: null,
        name: cleanName || rawName,
        cost: ["2"],
        colorGroup: "Colorless",
        typeLine: "Imported Cube Card",
        oracleText: "Imported from CubeCobra list.",
        quantity: 1,
        tags,
      };
    });
    updateActiveCube((cube) => ({ ...cube, entries: [...imported, ...cube.entries] }));
    setImportText("");
    setShowImportExport(false);
    toast.success(`Imported ${imported.length} cards from CubeCobra`);
  };

  return (
    <section className={s.page} aria-label="Cube Builder">
      <header className={s.header}>
        <div className={s.headerLeft}>
          {frameMode === "focus" && (
            <ActionButton
              emphasis="neutral"
              icon={<ChevronLeft size={16} />}
              onClick={() =>
                navigate(
                  activeCube.mode === "collection"
                    ? "/collection/decks"
                    : "/open-play/decks",
                )
              }
            >
              Back
            </ActionButton>
          )}
          <div className={s.titleBlock}>
            <h1 className={s.pageTitle}>Cube Builder</h1>
          </div>
          <div className={s.cubeSelectWrap}>
            <select
              aria-label="Select cube"
              className={s.selectInput}
              style={{ width: "100%" }}
              value={activeCube.id}
              onChange={(e) => {
                const next = cubes.find((c) => c.id === e.target.value);
                setActiveId(e.target.value);
                setSelectedCardId(next?.entries[0]?.id ?? null);
                setTagFilter("all");
              }}
            >
              {cubes.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          <span className={s.modeBadge} data-mode={activeCube.mode}>
            {activeCube.mode === "open" ? "Open Play" : "Collection Play"}
          </span>
          <span
            className={s.meterPill}
            data-playable={isPlayable ? "true" : "false"}
            title="Cubes require at least 180 cards to host an event"
          >
            <span>
              {totalCards} / {MIN_PLAYABLE_CARDS}
            </span>
            <span className={s.meterTrack} aria-hidden="true">
              <span className={s.meterFill} style={{ width: `${meterPct}%` }} />
            </span>
            <span>{isPlayable ? "Playable" : `Need ${MIN_PLAYABLE_CARDS - totalCards}`}</span>
          </span>
        </div>

        <div className={s.headerRight}>
          <ActionButton
            treatment="compact-form"
            icon={<Plus />}
            onClick={() => setShowCreateDialog(true)}
          >
            New cube
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            icon={<Upload />}
            onClick={() => {
              setIoTab("import");
              setShowImportExport(true);
            }}
          >
            CubeCobra
          </ActionButton>
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            icon={<Save />}
            pending={isSaving}
            onClick={() => void handleSave()}
          >
            Save revision
          </ActionButton>
        </div>
      </header>

      <div className={s.workbench}>
        <div className={s.panes}>
          {/* Left Pane: Inspector / Pack & Draft Rules / Custom Cards */}
          <aside className={s.inspectorPane} aria-label="Cube configuration and inspector">
            <div className={s.paneTabs} role="tablist">
              <button
                type="button"
                role="tab"
                className={s.paneTab}
                aria-selected={leftTab === "inspector"}
                onClick={() => setLeftTab("inspector")}
              >
                Inspector
              </button>
              <button
                type="button"
                role="tab"
                className={s.paneTab}
                aria-selected={leftTab === "rules"}
                onClick={() => setLeftTab("rules")}
              >
                Pack & Draft
              </button>
              <button
                type="button"
                role="tab"
                className={s.paneTab}
                aria-selected={leftTab === "custom"}
                onClick={() => setLeftTab("custom")}
              >
                Custom Cards
              </button>
            </div>

            <div className={s.scroll}>
              {leftTab === "inspector" && selectedCard && (
                <div className={s.inspectorCardBox}>
                  <div className={s.cardFrame}>
                    <div className={s.cardArt}>
                      <div className={s.cardArtScrim} />
                      <div className={s.cardArtTitleRow}>
                        <h2 className={s.cardArtName}>{selectedCard.name}</h2>
                        <CardCostIcons cost={selectedCard.cost} />
                      </div>
                    </div>
                    <div className={s.cardBody}>
                      <p className={s.cardTypeLine}>{selectedCard.typeLine}</p>
                      <p className={s.cardOracle}>{selectedCard.oracleText}</p>
                    </div>
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>
                      Showcase card
                      <span className={s.ruleSub}>Displayed on cube box & event header</span>
                    </span>
                    <ActionButton
                      treatment="compact-form"
                      emphasis={activeCube.faceCardId === selectedCard.id ? "primary" : "neutral"}
                      onClick={() => {
                        updateActiveCube((cube) => ({ ...cube, faceCardId: selectedCard.id }));
                        toast.success(`${selectedCard.name} set as showcase card`);
                      }}
                    >
                      {activeCube.faceCardId === selectedCard.id ? "★ Showcase" : "Set face"}
                    </ActionButton>
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>Copies in cube</span>
                    <input
                      type="number"
                      aria-label="Copies in cube"
                      min={1}
                      max={99}
                      className={s.numInput}
                      value={selectedCard.quantity}
                      onChange={(e) => {
                        const qty = Math.max(1, Math.min(99, Number(e.target.value) || 1));
                        updateActiveCube((cube) => ({
                          ...cube,
                          entries: cube.entries.map((entry) =>
                            entry.id === selectedCard.id ? { ...entry, quantity: qty } : entry,
                          ),
                        }));
                      }}
                    />
                  </div>

                  <div>
                    <p className={s.sectionLabel}>Card Tags</p>
                    <div className={s.tagRow}>
                      {selectedCard.tags.length === 0 ? (
                        <span className={s.ruleSub}>No tags assigned</span>
                      ) : (
                        selectedCard.tags.map((tag) => (
                          <span
                            key={tag}
                            className={s.tagChip}
                            data-custom={tag === "custom" ? "true" : undefined}
                          >
                            #{tag}
                            <button
                              type="button"
                              className={s.tagRemove}
                              aria-label={`Remove ${tag} tag`}
                              onClick={() => handleRemoveTag(selectedCard.id, tag)}
                            >
                              ×
                            </button>
                          </span>
                        ))
                      )}
                    </div>
                  </div>

                  <div className={s.addTagRow}>
                    <TextField
                      label="Add tag"
                      hideLabel
                      treatment="compact-form"
                      placeholder="Add tag (commander, land…)"
                      value={newTagText}
                      onValueChange={setNewTagText}
                    />
                    <ActionButton treatment="compact-form" onClick={handleAddTag}>
                      Add
                    </ActionButton>
                  </div>
                </div>
              )}

              {leftTab === "rules" && (
                <div className={s.ruleStack}>
                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>
                      Draft mode
                      <span className={s.ruleSub}>Booster draft or sealed pool</span>
                    </span>
                    <select
                      aria-label="Draft mode"
                      className={s.selectInput}
                      value={activeCube.rules.draftMethod}
                      onChange={(e) =>
                        handleUpdateRules({
                          draftMethod: e.target.value as CubeRules["draftMethod"],
                        })
                      }
                    >
                      <option value="booster_draft">Booster Draft</option>
                      <option value="sealed">Sealed Cube</option>
                    </select>
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>
                      Commander Cube
                      <span className={s.ruleSub}>60-card min, 40 life, 20-card packs</span>
                    </span>
                    <SettingSwitch
                      label="Commander Cube"
                      checked={activeCube.rules.isCommanderCube}
                      onCheckedChange={handleToggleCommanderCube}
                    />
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>Packs per player</span>
                    <input
                      type="number"
                      aria-label="Packs per player"
                      min={1}
                      max={12}
                      className={s.numInput}
                      value={activeCube.rules.packCount}
                      onChange={(e) =>
                        handleUpdateRules({
                          packCount: Math.max(1, Math.min(12, Number(e.target.value) || 3)),
                        })
                      }
                    />
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>Pack size</span>
                    <input
                      type="number"
                      aria-label="Pack size"
                      min={5}
                      max={30}
                      className={s.numInput}
                      value={activeCube.rules.packSize}
                      onChange={(e) =>
                        handleUpdateRules({
                          packSize: Math.max(5, Math.min(30, Number(e.target.value) || 15)),
                        })
                      }
                    />
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>Picks / Burns per pass</span>
                    <div style={{ display: "flex", gap: "6px" }}>
                      <input
                        type="number"
                        aria-label="Picks per pass"
                        min={1}
                        max={4}
                        className={s.numInput}
                        style={{ width: "54px" }}
                        value={activeCube.rules.picksPerPass}
                        onChange={(e) =>
                          handleUpdateRules({
                            picksPerPass: Math.max(1, Math.min(4, Number(e.target.value) || 1)),
                          })
                        }
                      />
                      <input
                        type="number"
                        aria-label="Burns per pass"
                        min={0}
                        max={4}
                        className={s.numInput}
                        style={{ width: "54px" }}
                        value={activeCube.rules.burnsPerPass}
                        onChange={(e) =>
                          handleUpdateRules({
                            burnsPerPass: Math.max(0, Math.min(4, Number(e.target.value) || 0)),
                          })
                        }
                      />
                    </div>
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>
                      Unlimited basic lands
                      <span className={s.ruleSub}>Disable for Desert Cubes</span>
                    </span>
                    <SettingSwitch
                      label="Unlimited basic lands"
                      checked={activeCube.rules.unlimitedBasicLands}
                      onCheckedChange={(checked) => handleUpdateRules({ unlimitedBasicLands: checked })}
                    />
                  </div>

                  <div className={s.ruleRow}>
                    <span className={s.ruleLabel}>Collation mode</span>
                    <select
                      aria-label="Collation mode"
                      className={s.selectInput}
                      value={activeCube.rules.collationMode}
                      onChange={(e) => {
                        const mode = e.target.value as CubeRules["collationMode"];
                        handleUpdateRules({
                          collationMode: mode,
                          collationSlots:
                            mode === "tagged_slots"
                              ? activeCube.rules.collationSlots ?? [
                                  { tag: "commander", count: 2 },
                                  { tag: null, count: Math.max(1, activeCube.rules.packSize - 2) },
                                ]
                              : null,
                        });
                      }}
                    >
                      <option value="random">Random Shuffle</option>
                      <option value="tagged_slots">Tagged Slots</option>
                    </select>
                  </div>

                  {activeCube.rules.collationMode === "tagged_slots" &&
                    activeCube.rules.collationSlots && (
                      <div className={s.slotBox}>
                        <div className={s.listTopRow}>
                          <span className={s.sectionLabel} style={{ margin: 0 }}>
                            Pack Collation Recipe
                          </span>
                          <span
                            className={s.slotStatus}
                            data-invalid={slotSum !== activeCube.rules.packSize ? "true" : undefined}
                          >
                            {slotSum} / {activeCube.rules.packSize} cards
                          </span>
                        </div>
                        {activeCube.rules.collationSlots.map((slot, idx) => (
                          <div key={idx} className={s.slotRow}>
                            <input
                              type="text"
                              className={s.selectInput}
                              placeholder="Any remaining (fallback)"
                              value={slot.tag ?? ""}
                              onChange={(e) => {
                                const next = [...(activeCube.rules.collationSlots ?? [])];
                                const cur = next[idx];
                                if (!cur) return;
                                next[idx] = {
                                  tag: e.target.value.trim() || null,
                                  count: cur.count,
                                };
                                handleUpdateRules({ collationSlots: next });
                              }}
                            />
                            <input
                              type="number"
                              min={1}
                              max={30}
                              className={s.numInput}
                              style={{ width: "64px" }}
                              value={slot.count}
                              onChange={(e) => {
                                const next = [...(activeCube.rules.collationSlots ?? [])];
                                const cur = next[idx];
                                if (!cur) return;
                                next[idx] = {
                                  tag: cur.tag,
                                  count: Math.max(1, Math.min(30, Number(e.target.value) || 1)),
                                };
                                handleUpdateRules({ collationSlots: next });
                              }}
                            />
                            <button
                              type="button"
                              className={s.filterPill}
                              aria-label="Remove slot"
                              onClick={() => {
                                const next = (activeCube.rules.collationSlots ?? []).filter(
                                  (_, i) => i !== idx,
                                );
                                handleUpdateRules({ collationSlots: next });
                              }}
                            >
                              ×
                            </button>
                          </div>
                        ))}
                        <ActionButton
                          treatment="compact-form"
                          onClick={() =>
                            handleUpdateRules({
                              collationSlots: [
                                ...(activeCube.rules.collationSlots ?? []),
                                { tag: "land", count: 1 },
                              ],
                            })
                          }
                        >
                          + Add slot
                        </ActionButton>
                      </div>
                    )}
                </div>
              )}

              {leftTab === "custom" && (
                <div className={s.ruleStack}>
                  {activeCube.mode === "collection" ? (
                    <div className={s.gateCard}>
                      <h3 className={s.gateTitle}>Open Play only</h3>
                      <p className={s.gateText}>
                        Collection Play cubes use owned printed cards exclusively.
                      </p>
                    </div>
                  ) : !hasCustomCardsTier ? (
                    <div className={s.gateCard}>
                      <h3 className={s.gateTitle}>Adept+ Supporter Feature</h3>
                      <p className={s.gateText}>
                        Link an Adept, Mage, Archmage, or Benefactor Patreon tier to include
                        custom cards in Open Play cubes.
                      </p>
                    </div>
                  ) : (
                    <>
                      <p className={s.sectionLabel}>Your Compiled Custom Cards</p>
                      {DEMO_CUSTOM_CARDS.map((card) => (
                        <div key={card.customCardRevisionId} className={s.searchRow}>
                          <div>
                            <span className={s.cardRowName}>{card.name}</span>
                            <span className={s.searchCardMeta}>{card.typeLine}</span>
                          </div>
                          <CardCostIcons cost={card.cost} />
                          <button
                            type="button"
                            className={s.miniAddBtn}
                            onClick={() => handleAddCard(card)}
                          >
                            + Add
                          </button>
                        </div>
                      ))}
                    </>
                  )}
                </div>
              )}
            </div>
          </aside>

          {/* Center Pane: Cube Card List */}
          <section className={s.pane} aria-label="Cube card list">
            <div className={s.listHead}>
              <div className={s.listTopRow}>
                <h2 className={s.paneHeading}>
                  Cube List
                  <span className={s.mutedCount}>{totalCards} cards</span>
                </h2>
                <div style={{ width: "220px" }}>
                  <TextField
                    label="Filter list"
                    hideLabel
                    treatment="compact-form"
                    placeholder="Filter cards or #tags..."
                    value={listFilter}
                    onValueChange={setListFilter}
                  />
                </div>
              </div>
              <div className={s.filterPills}>
                <button
                  type="button"
                  className={s.filterPill}
                  aria-pressed={tagFilter === "all"}
                  onClick={() => setTagFilter("all")}
                >
                  All
                </button>
                {allTags.slice(0, 8).map(([tag, count]) => (
                  <button
                    key={tag}
                    type="button"
                    className={s.filterPill}
                    aria-pressed={tagFilter === tag}
                    onClick={() => setTagFilter(tag)}
                  >
                    #{tag} · {count}
                  </button>
                ))}
              </div>
            </div>

            <div className={s.scroll}>
              {groupedEntries.map(({ group, items }) => {
                const groupCount = items.reduce((sum, i) => sum + i.quantity, 0);
                return (
                  <div key={group}>
                    <div className={s.groupHeader}>
                      <span>{group}</span>
                      <span>{groupCount}</span>
                    </div>
                    {items.map((entry) => (
                      <div
                        key={entry.id}
                        className={s.cardRow}
                        data-selected={selectedCard?.id === entry.id ? "true" : undefined}
                        onClick={() => {
                          setSelectedCardId(entry.id);
                          setLeftTab("inspector");
                        }}
                      >
                        <span className={s.qtyPill}>{entry.quantity}</span>
                        <span className={s.cardRowMain}>
                          <span className={s.cardRowName}>{entry.name}</span>
                          {activeCube.faceCardId === entry.id && (
                            <span className={s.showcaseStar} title="Showcase card">
                              ★
                            </span>
                          )}
                          {entry.tags.slice(0, 2).map((tag) => (
                            <span
                              key={tag}
                              className={s.tagChip}
                              data-custom={tag === "custom" ? "true" : undefined}
                            >
                              {tag}
                            </span>
                          ))}
                        </span>
                        <CardCostIcons cost={entry.cost} />
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
          </section>

          {/* Right Pane: Card Search */}
          <section className={s.pane} aria-label="Card search">
            <div className={s.listHead}>
              <h2 className={s.paneHeading}>
                {activeCube.mode === "collection" ? "Collection Search" : "Card Search"}
              </h2>
              <TextField
                label="Search cards"
                hideLabel
                treatment="compact-form"
                placeholder="Search by name, type, or text..."
                value={searchQuery}
                onValueChange={setSearchQuery}
              />
            </div>
            <div className={s.scroll}>
              {searchResults.map((card) => (
                <div
                  key={card.definitionId ?? card.name}
                  className={s.searchRow}
                  onClick={() => handleAddCard(card)}
                >
                  <div style={{ minWidth: 0 }}>
                    <span className={s.cardRowName}>{card.name}</span>
                    <span className={s.searchCardMeta}>
                      {card.typeLine}
                      {activeCube.mode === "collection" && card.ownedQty
                        ? ` · Owned ×${card.ownedQty}`
                        : ""}
                    </span>
                  </div>
                  <CardCostIcons cost={card.cost} />
                  <button
                    type="button"
                    className={s.miniAddBtn}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleAddCard(card);
                    }}
                  >
                    + Add
                  </button>
                </div>
              ))}
            </div>
          </section>
        </div>
      </div>

      {/* Create Cube Dialog */}
      {showCreateDialog && (
        <Dialog
          open
          title="New cube"
          onClose={() => setShowCreateDialog(false)}
          actions={
            <>
              <ActionButton onClick={() => setShowCreateDialog(false)}>Cancel</ActionButton>
              <ActionButton emphasis="primary" onClick={() => void handleCreate()}>
                Create cube
              </ActionButton>
            </>
          }
        >
          <div className={s.ruleStack}>
            <TextField
              label="Cube name"
              placeholder="Vintage Powered Cube"
              value={newCubeName}
              onValueChange={setNewCubeName}
            />
            <div className={s.ruleRow}>
              <span className={s.ruleLabel}>Play mode</span>
              <select
                aria-label="Play mode"
                className={s.selectInput}
                value={newCubeMode}
                onChange={(e) => setNewCubeMode(e.target.value as CubeMode)}
              >
                <option value="open">Open Play (any card)</option>
                <option value="collection">Collection Play (owned cards)</option>
              </select>
            </div>
            <div className={s.ruleRow}>
              <span className={s.ruleLabel}>
                Commander Cube preset
                <span className={s.ruleSub}>20-card packs, 2 picks/pass, 60-card decks</span>
              </span>
              <SettingSwitch
                label="Commander Cube preset"
                checked={newCubeCommander}
                onCheckedChange={setNewCubeCommander}
              />
            </div>
            <TextField
              label="Notes"
              placeholder="Optional description"
              value={newCubeDesc}
              onValueChange={setNewCubeDesc}
            />
          </div>
        </Dialog>
      )}

      {/* CubeCobra Import / Export Dialog */}
      {showImportExport && (
        <Dialog
          open
          title="CubeCobra Import / Export"
          onClose={() => setShowImportExport(false)}
          actions={
            ioTab === "import" ? (
              <>
                <ActionButton onClick={() => setShowImportExport(false)}>Cancel</ActionButton>
                <ActionButton emphasis="primary" onClick={handleImportCubeCobra}>
                  Import list
                </ActionButton>
              </>
            ) : (
              <>
                <ActionButton onClick={() => setShowImportExport(false)}>Close</ActionButton>
                <ActionButton
                  emphasis="primary"
                  icon={<Download />}
                  onClick={() => {
                    void navigator.clipboard.writeText(exportText);
                    toast.success("Copied CubeCobra list");
                  }}
                >
                  Copy list
                </ActionButton>
              </>
            )
          }
        >
          <div className={s.ruleStack}>
            <div className={s.filterPills}>
              <button
                type="button"
                className={s.filterPill}
                aria-pressed={ioTab === "import"}
                onClick={() => setIoTab("import")}
              >
                Import
              </button>
              <button
                type="button"
                className={s.filterPill}
                aria-pressed={ioTab === "export"}
                onClick={() => setIoTab("export")}
              >
                Export
              </button>
            </div>
            {ioTab === "import" ? (
              <textarea
                aria-label="CubeCobra list input"
                className={s.textarea}
                placeholder={"Paste CubeCobra plain text or CSV...\nLightning Bolt #aggro\nSwords to Plowshares #removal"}
                value={importText}
                onChange={(e) => setImportText(e.target.value)}
              />
            ) : (
              <textarea
                aria-label="CubeCobra export"
                className={s.textarea}
                readOnly
                value={exportText}
              />
            )}
          </div>
        </Dialog>
      )}
    </section>
  );
}
