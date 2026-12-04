import {
  useEffect,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import {
  Camera,
  ChevronRight,
  Dices,
  FastForward,
  Layers,
  Palette,
  Play,
  RotateCcw,
  Sparkles,
  Wrench,
  X,
} from "@spellwake/ui/icons";
import {
  ALL_COSMETIC_DICE_3D_SPECS,
  type CameraAngleMode,
  type CameraEventCue,
  type GraphicsQuality,
  type LiveCameraSnapshot,
  type LiveCameraTuning,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type RoomCatalogEntry,
  type SceneEffectEvent,
  type SceneMetrics,
  type TabletopDeckBoxColor,
  type TabletopDiceStyle,
} from "@spellwake/game-scene";
import { ALL_PLAYMATS } from "spellwake-renderer-benchmark/playmats";
import {
  PLAYMAT_EFFECTS,
  type PlaymatEffectId,
} from "spellwake-renderer-benchmark/playmat-effects";
import {
  MAGIC_CARD_BACK_URL,
  resolveSleeveFinish,
} from "../../cosmetics/card-backs";
import {
  LOCKED_SLEEVE_AND_BACK_SPECS,
  resolveSleeve3DSpec,
} from "../../cosmetics/sleeve-catalog";
import {
  DEV_MATCH_SCENARIOS,
  type DevMatchControls,
  type DevPodSize,
} from "../../match/dev-scenarios";
import { isEditableTarget } from "../../match/priority-shortcuts";
import type {
  DevSceneOptions,
  MatchPreferences,
} from "../../match/table-panels";
import type { TableView } from "../../match/table-model";

type DevTab = "scenarios" | "assets" | "camera" | "events";

const CAMERA_CUES: readonly (CameraEventCue | "auto")[] = [
  "auto",
  "idle",
  "mulligan",
  "casting",
  "stack",
  "combat-attackers",
  "combat-blockers",
  "damage",
  "inspect",
  "victory",
  "defeat",
];

const GRAPHICS_TIERS: readonly GraphicsQuality[] = [
  "ultra",
  "high",
  "medium",
  "potato",
];

const DECK_BOX_PRESETS: readonly {
  id: string;
  label: string;
  colors: readonly TabletopDeckBoxColor[];
}[] = [
  { id: "colorless", label: "Oiled Dark", colors: [] },
  { id: "red", label: "Crimson (R)", colors: ["R"] },
  { id: "dimir", label: "Dimir (U/B)", colors: ["U", "B"] },
  { id: "golgari", label: "Golgari (B/G)", colors: ["B", "G"] },
  { id: "wubrg", label: "5-Color Gold", colors: ["W", "U", "B", "R", "G"] },
];

const DICE_STYLES: readonly { id: TabletopDiceStyle; label: string }[] =
  ALL_COSMETIC_DICE_3D_SPECS.map((spec) => ({
    id: spec.id,
    label: spec.name.replace(/\s*\(Full Set\)|\s*Full Set/i, ""),
  }));

const panelStyle: CSSProperties = {
  position: "fixed",
  top: 66,
  left: 16,
  width: 344,
  maxHeight: "calc(100vh - 82px)",
  display: "flex",
  flexDirection: "column",
  background: "rgba(11, 14, 21, 0.92)",
  backdropFilter: "blur(14px)",
  border: "1px solid rgba(212, 179, 106, 0.34)",
  borderRadius: 12,
  boxShadow: "0 18px 46px rgba(0, 0, 0, 0.7)",
  color: "#ece4d6",
  fontFamily: '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif',
  fontSize: 12,
  zIndex: 70,
  overflow: "hidden",
};

const chipStyle = (active: boolean): CSSProperties => ({
  padding: "5px 9px",
  borderRadius: 7,
  border: active
    ? "1px solid #e2bc6b"
    : "1px solid rgba(255, 255, 255, 0.14)",
  background: active
    ? "rgba(226, 188, 107, 0.22)"
    : "rgba(255, 255, 255, 0.04)",
  color: active ? "#fff6e1" : "#d4cbbd",
  fontSize: 11,
  fontWeight: 600,
  cursor: "pointer",
  display: "inline-flex",
  alignItems: "center",
  gap: 5,
});

const selectStyle: CSSProperties = {
  width: "100%",
  padding: "6px 8px",
  borderRadius: 7,
  border: "1px solid rgba(212, 179, 106, 0.28)",
  background: "rgba(9, 11, 17, 0.95)",
  color: "#f5ebd6",
  fontSize: 12,
};

const sectionHeadStyle: CSSProperties = {
  fontSize: 10,
  fontWeight: 700,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: "#c9b383",
  margin: "2px 0 6px",
};

/**
 * Studio Developer Director mounted directly onto the REAL production MatchPage.
 * Strictly gated behind `isDeveloperToolsEnabled()` (`import.meta.env.DEV`);
 * dead-code-eliminated in production builds.
 */
export function MatchDevDirector({
  devControls,
  devOptions,
  setDevOptions,
  preferences,
  onPreferenceChange,
  rooms,
  tableView,
  onTableViewChange,
  viewerSeatId,
  cosmeticsOverride,
  onCosmeticsOverrideChange,
  cameraCueOverride,
  onCameraCueOverrideChange,
  cameraTuning,
  onCameraTuningChange,
  sceneHandle,
  sceneMetrics,
  onPassAction,
  onTriggerVfx,
}: {
  devControls?: DevMatchControls | undefined;
  devOptions: DevSceneOptions;
  setDevOptions: (updater: (curr: DevSceneOptions) => DevSceneOptions) => void;
  preferences: MatchPreferences;
  onPreferenceChange: (patch: Partial<MatchPreferences>) => void;
  rooms: readonly RoomCatalogEntry[];
  tableView: TableView;
  onTableViewChange: (next: TableView) => void;
  viewerSeatId: string;
  cosmeticsOverride: LiveMatchCosmeticsUpdate | null;
  onCosmeticsOverrideChange: (next: LiveMatchCosmeticsUpdate | null) => void;
  cameraCueOverride: CameraEventCue | "auto";
  onCameraCueOverrideChange: (cue: CameraEventCue | "auto") => void;
  cameraTuning: LiveCameraTuning;
  onCameraTuningChange: (next: LiveCameraTuning) => void;
  sceneHandle: LiveMatchSceneHandle | null;
  sceneMetrics: SceneMetrics | null;
  onPassAction: () => void;
  onTriggerVfx: (event: SceneEffectEvent) => void;
}): ReactElement | null {
  const [tab, setTab] = useState<DevTab>("scenarios");
  const [lastPropResult, setLastPropResult] = useState<string | null>(null);
  const [camSnapshot, setCamSnapshot] = useState<LiveCameraSnapshot | null>(
    null,
  );
  const [selectedSleeveId, setSelectedSleeveId] = useState<string>(
    cosmeticsOverride?.sleeveSpec?.id ?? "preview-sleeve-classic",
  );
  const [selectedPlaymatSlug, setSelectedPlaymatSlug] = useState<string>(
    cosmeticsOverride?.playmatId ?? "obsidian-and-brass",
  );
  const [selectedPlaymatEffect, setSelectedPlaymatEffect] =
    useState<PlaymatEffectId>(cosmeticsOverride?.playmatEffect?.id ?? "clean");
  const [selectedDeckBoxId, setSelectedDeckBoxId] =
    useState<string>("colorless");
  const [selectedDiceStyle, setSelectedDiceStyle] =
    useState<TabletopDiceStyle>("cream");

  // Backtick (`) toggles the Dev Director open/closed cleanly outside text inputs.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (
        event.key !== "`" ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        isEditableTarget(event.target)
      ) {
        return;
      }
      event.preventDefault();
      setDevOptions((curr) => ({ ...curr, directorOpen: !curr.directorOpen }));
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setDevOptions]);

  // Poll camera readout gently only while the Camera tab is visible.
  useEffect(() => {
    if (!devOptions.directorOpen || tab !== "camera" || !sceneHandle) return;
    const read = () => setCamSnapshot(sceneHandle.getCameraState());
    read();
    const timer = window.setInterval(read, 250);
    return () => window.clearInterval(timer);
  }, [devOptions.directorOpen, tab, sceneHandle]);

  const applyCosmeticsPatch = (patch: LiveMatchCosmeticsUpdate): void => {
    onCosmeticsOverrideChange({
      ...(cosmeticsOverride ?? {}),
      ...patch,
    });
  };

  if (!devOptions.directorOpen) {
    return null;
  }

  return (
    <aside
      style={panelStyle}
      role="region"
      aria-label="Developer Match Director"
    >
      {/* Header */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "10px 12px",
          borderBottom: "1px solid rgba(212, 179, 106, 0.2)",
          background: "rgba(24, 21, 16, 0.65)",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
          <Wrench size={14} color="#e2bc6b" aria-hidden="true" />
          <strong style={{ fontSize: 12, color: "#f6ebd4", letterSpacing: "0.03em" }}>
            DEV DIRECTOR
          </strong>
          <span style={{ fontSize: 10, color: "#9c9486" }}>(` to toggle)</span>
        </div>
        <button
          type="button"
          aria-label="Close Dev Director"
          onClick={() =>
            setDevOptions((curr) => ({ ...curr, directorOpen: false }))
          }
          style={{
            background: "transparent",
            border: "none",
            color: "#b9b09f",
            cursor: "pointer",
            padding: 3,
            display: "grid",
            placeItems: "center",
          }}
        >
          <X size={15} />
        </button>
      </div>

      {/* Tabs */}
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "repeat(4, 1fr)",
          gap: 4,
          padding: "8px 10px",
          borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
        }}
      >
        {(
          [
            ["scenarios", "Game", Layers],
            ["assets", "Assets", Palette],
            ["camera", "Camera", Camera],
            ["events", "VFX", Sparkles],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            type="button"
            style={{
              ...chipStyle(tab === id),
              justifyContent: "center",
              padding: "6px 4px",
            }}
            onClick={() => setTab(id)}
          >
            <Icon size={12} aria-hidden="true" />
            <span>{label}</span>
          </button>
        ))}
      </div>

      {/* Body */}
      <div
        style={{
          padding: "10px 12px 12px",
          overflowY: "auto",
          display: "flex",
          flexDirection: "column",
          gap: 12,
        }}
      >
        {tab === "scenarios" && (
          <>
            <div>
              <div style={sectionHeadStyle}>Pod Size (Real Seats &amp; 3D Room Chairs)</div>
              <div style={{ display: "flex", gap: 6 }}>
                {([2, 4, 6] as readonly DevPodSize[]).map((count) => {
                  const active = (devControls?.podSize ?? devOptions.previewSeatCount ?? 6) === count;
                  return (
                    <button
                      key={count}
                      type="button"
                      style={{ ...chipStyle(active), flex: 1, justifyContent: "center" }}
                      onClick={() => {
                        setDevOptions((curr) => ({
                          ...curr,
                          previewSeatCount: count,
                        }));
                        devControls?.setPodSize(count);
                      }}
                    >
                      {count}P Table
                    </button>
                  );
                })}
              </div>
            </div>

            {devControls ? (
              <>
                <div>
                  <div style={sectionHeadStyle}>Top-Level State Injection (Real Engine)</div>
                  <div
                    style={{
                      display: "grid",
                      gridTemplateColumns: "1fr 1fr",
                      gap: 6,
                    }}
                  >
                    {DEV_MATCH_SCENARIOS.map((sc) => (
                      <button
                        key={sc.id}
                        type="button"
                        title={sc.description}
                        style={{
                          ...chipStyle(devControls.activeScenario === sc.id),
                          justifyContent: "space-between",
                        }}
                        onClick={() => devControls.loadScenario(sc.id)}
                      >
                        <span>{sc.label}</span>
                        <ChevronRight size={11} aria-hidden="true" />
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={sectionHeadStyle}>Step &amp; Bot Actions</div>
                  <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                    <button
                      type="button"
                      style={chipStyle(false)}
                      onClick={onPassAction}
                    >
                      <Play size={11} /> Step / Pass
                    </button>
                    <button
                      type="button"
                      style={chipStyle(false)}
                      onClick={devControls.triggerOpponentCast}
                    >
                      <Sparkles size={11} /> Bot Cast Spell
                    </button>
                    <button
                      type="button"
                      style={chipStyle(false)}
                      onClick={devControls.resolveTopStack}
                    >
                      Resolve Top
                    </button>
                    <button
                      type="button"
                      style={chipStyle(false)}
                      onClick={devControls.fastForwardTurn}
                    >
                      <FastForward size={11} /> Next Turn
                    </button>
                    <button
                      type="button"
                      style={chipStyle(false)}
                      onClick={devControls.resetTable}
                    >
                      <RotateCcw size={11} /> Reset
                    </button>
                  </div>
                </div>
              </>
            ) : (
              <p style={{ margin: 0, color: "#a49b8d", lineHeight: 1.45 }}>
                Connected server match active. Use the Assets, Camera, and VFX tabs to inspect the live 3D engine without mutating server state.
              </p>
            )}
          </>
        )}

        {tab === "assets" && (
          <>
            <div>
              <div style={sectionHeadStyle}>
                Live 3D Sleeves &amp; Backs (37 Locked, Zero Reload)
              </div>
              <select
                aria-label="Sleeve or card back"
                style={selectStyle}
                value={selectedSleeveId}
                onChange={(e) => {
                  const id = e.currentTarget.value;
                  setSelectedSleeveId(id);
                  const spec = resolveSleeve3DSpec(id);
                  applyCosmeticsPatch({
                    sleeveSpec: spec,
                    sleeveFinish: resolveSleeveFinish(id),
                    sleeveFallbackUrl: MAGIC_CARD_BACK_URL,
                  });
                }}
              >
                {LOCKED_SLEEVE_AND_BACK_SPECS.map((spec) => (
                  <option key={spec.id} value={spec.id}>
                    {spec.name} ({spec.price})
                  </option>
                ))}
              </select>
            </div>

            <div>
              <div style={sectionHeadStyle}>Viewer 3D Playmat ({ALL_PLAYMATS.length})</div>
              <select
                aria-label="Playmat"
                style={selectStyle}
                value={selectedPlaymatSlug}
                onChange={(e) => {
                  const slug = e.currentTarget.value;
                  setSelectedPlaymatSlug(slug);
                  applyCosmeticsPatch({ playmatId: slug });
                }}
              >
                {ALL_PLAYMATS.map((mat) => (
                  <option key={mat.slug} value={mat.slug}>
                    {mat.name} ({mat.priceLabel})
                  </option>
                ))}
              </select>
            </div>

            <div>
              <div style={sectionHeadStyle}>Playmat Surface Effect</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
                {PLAYMAT_EFFECTS.map((fx) => (
                  <button
                    key={fx.id}
                    type="button"
                    style={chipStyle(selectedPlaymatEffect === fx.id)}
                    onClick={() => {
                      setSelectedPlaymatEffect(fx.id);
                      applyCosmeticsPatch({
                        playmatEffect: { id: fx.id, seed: 418 },
                      });
                    }}
                  >
                    {fx.name}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div style={sectionHeadStyle}>3D Leather Deck Box &amp; Dice</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 5, marginBottom: 8 }}>
                {DECK_BOX_PRESETS.map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    style={chipStyle(selectedDeckBoxId === preset.id)}
                    onClick={() => {
                      setSelectedDeckBoxId(preset.id);
                      applyCosmeticsPatch({ deckBoxColors: preset.colors });
                    }}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
                {DICE_STYLES.map((d) => (
                  <button
                    key={d.id}
                    type="button"
                    style={chipStyle(selectedDiceStyle === d.id)}
                    onClick={() => {
                      setSelectedDiceStyle(d.id);
                      applyCosmeticsPatch({ diceStyle: d.id });
                    }}
                  >
                    {d.label}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div style={sectionHeadStyle}>3D Room, Lighting &amp; Quality</div>
              <select
                aria-label="3D Room"
                style={{ ...selectStyle, marginBottom: 8 }}
                value={preferences.roomId}
                onChange={(e) =>
                  onPreferenceChange({ roomId: e.currentTarget.value })
                }
              >
                <option value="auto">Auto (Default Room)</option>
                {rooms.map((room) => (
                  <option key={room.id} value={room.id}>
                    {room.name}
                  </option>
                ))}
              </select>
              <div style={{ display: "flex", gap: 6, marginBottom: 8 }}>
                {(["baked", "raw"] as const).map((mode) => (
                  <button
                    key={mode}
                    type="button"
                    style={{
                      ...chipStyle(devOptions.lightingMode === mode),
                      flex: 1,
                      justifyContent: "center",
                    }}
                    onClick={() =>
                      setDevOptions((curr) => ({ ...curr, lightingMode: mode }))
                    }
                  >
                    {mode === "baked" ? "Cycles Baked" : "Raw Unbaked"}
                  </button>
                ))}
              </div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 5, marginBottom: 8 }}>
                {GRAPHICS_TIERS.map((q) => (
                  <button
                    key={q}
                    type="button"
                    style={chipStyle(preferences.graphicsQuality === q)}
                    onClick={() => onPreferenceChange({ graphicsQuality: q })}
                  >
                    {q.toUpperCase()}
                  </button>
                ))}
              </div>
              <button
                type="button"
                style={chipStyle(devOptions.foilAllCards)}
                onClick={() =>
                  setDevOptions((curr) => ({
                    ...curr,
                    foilAllCards: !curr.foilAllCards,
                  }))
                }
              >
                <Sparkles size={11} /> Foil Shimmer All Cards:{" "}
                {devOptions.foilAllCards ? "ON" : "Legendary Only"}
              </button>
            </div>
          </>
        )}

        {tab === "camera" && (
          <>
            <div>
              <div style={sectionHeadStyle}>Camera Angle &amp; View Mode</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                {(["room", "classic"] as readonly CameraAngleMode[]).map(
                  (angle) => (
                    <button
                      key={angle}
                      type="button"
                      style={chipStyle(
                        !devOptions.freeLook &&
                          tableView.kind === "seat" &&
                          preferences.cameraAngle === angle,
                      )}
                      onClick={() => {
                        setDevOptions((curr) => ({ ...curr, freeLook: false }));
                        onTableViewChange({ kind: "seat", seatId: viewerSeatId });
                        onPreferenceChange({ cameraAngle: angle });
                      }}
                    >
                      {angle === "room" ? "Room Angle" : "Classic Angle"}
                    </button>
                  ),
                )}
                <button
                  type="button"
                  style={chipStyle(
                    !devOptions.freeLook && tableView.kind === "overview",
                  )}
                  onClick={() => {
                    setDevOptions((curr) => ({ ...curr, freeLook: false }));
                    onTableViewChange({ kind: "overview" });
                  }}
                >
                  Overview
                </button>
                <button
                  type="button"
                  style={chipStyle(devOptions.freeLook)}
                  onClick={() =>
                    setDevOptions((curr) => ({
                      ...curr,
                      freeLook: !curr.freeLook,
                    }))
                  }
                >
                  Free-Look (F)
                </button>
              </div>
            </div>

            <div>
              <div style={sectionHeadStyle}>Event Camera Choreography Cue</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
                {CAMERA_CUES.map((cue) => (
                  <button
                    key={cue}
                    type="button"
                    style={chipStyle(cameraCueOverride === cue)}
                    onClick={() => onCameraCueOverrideChange(cue)}
                  >
                    {cue}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <div style={sectionHeadStyle}>Live Camera Framing Tuning</div>
                <button
                  type="button"
                  style={{ ...chipStyle(false), padding: "2px 6px", fontSize: 10 }}
                  onClick={() => onCameraTuningChange({})}
                >
                  Reset
                </button>
              </div>
              <label style={{ display: "block", marginBottom: 6 }}>
                <span>
                  Pitch Offset:{" "}
                  {Math.round(((cameraTuning.pitchOffsetRad ?? 0) * 180) / Math.PI)}°
                </span>
                <input
                  type="range"
                  min={-20}
                  max={20}
                  step={1}
                  value={Math.round(
                    ((cameraTuning.pitchOffsetRad ?? 0) * 180) / Math.PI,
                  )}
                  onChange={(e) =>
                    onCameraTuningChange({
                      ...cameraTuning,
                      pitchOffsetRad: (Number(e.currentTarget.value) * Math.PI) / 180,
                    })
                  }
                  style={{ width: "100%" }}
                />
              </label>
              <label style={{ display: "block", marginBottom: 6 }}>
                <span>
                  Zoom Scale: {(cameraTuning.distScaleMult ?? 1).toFixed(2)}x
                </span>
                <input
                  type="range"
                  min={0.75}
                  max={1.35}
                  step={0.02}
                  value={cameraTuning.distScaleMult ?? 1}
                  onChange={(e) =>
                    onCameraTuningChange({
                      ...cameraTuning,
                      distScaleMult: Number(e.currentTarget.value),
                    })
                  }
                  style={{ width: "100%" }}
                />
              </label>
              <label style={{ display: "block", marginBottom: 6 }}>
                <span>FOV: {Math.round(cameraTuning.fovDeg ?? 36)}°</span>
                <input
                  type="range"
                  min={26}
                  max={52}
                  step={1}
                  value={Math.round(cameraTuning.fovDeg ?? 36)}
                  onChange={(e) =>
                    onCameraTuningChange({
                      ...cameraTuning,
                      fovDeg: Number(e.currentTarget.value),
                    })
                  }
                  style={{ width: "100%" }}
                />
              </label>
              <label style={{ display: "block", marginBottom: 6 }}>
                <span>Look Z Offset: {(cameraTuning.lookZOffset ?? 0).toFixed(1)}</span>
                <input
                  type="range"
                  min={-10}
                  max={10}
                  step={0.5}
                  value={cameraTuning.lookZOffset ?? 0}
                  onChange={(e) =>
                    onCameraTuningChange({
                      ...cameraTuning,
                      lookZOffset: Number(e.currentTarget.value),
                    })
                  }
                  style={{ width: "100%" }}
                />
              </label>
            </div>

            <div>
              <div style={sectionHeadStyle}>In-Scene UI &amp; Telemetry Overlays</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                <button
                  type="button"
                  style={chipStyle(devOptions.showAnchorDebug)}
                  onClick={() =>
                    setDevOptions((curr) => ({
                      ...curr,
                      showAnchorDebug: !curr.showAnchorDebug,
                    }))
                  }
                >
                  3D-to-2D Anchors
                </button>
                <button
                  type="button"
                  style={chipStyle(devOptions.showEdgeZones)}
                  onClick={() =>
                    setDevOptions((curr) => ({
                      ...curr,
                      showEdgeZones: !curr.showEdgeZones,
                    }))
                  }
                >
                  Edge Pan Zones
                </button>
                <button
                  type="button"
                  style={chipStyle(devOptions.showPerfHud)}
                  onClick={() =>
                    setDevOptions((curr) => ({
                      ...curr,
                      showPerfHud: !curr.showPerfHud,
                    }))
                  }
                >
                  Perf HUD
                </button>
                <button
                  type="button"
                  style={chipStyle(preferences.spikeFastMode)}
                  onClick={() =>
                    onPreferenceChange({
                      spikeFastMode: !preferences.spikeFastMode,
                    })
                  }
                >
                  Spike Fast Mode
                </button>
              </div>
              {camSnapshot && (
                <div
                  style={{
                    marginTop: 8,
                    padding: "6px 8px",
                    borderRadius: 7,
                    background: "rgba(0, 0, 0, 0.35)",
                    fontFamily: '"IBM Plex Mono", ui-monospace, monospace',
                    fontSize: 10.5,
                    color: "#c8d4e0",
                    lineHeight: 1.5,
                  }}
                >
                  pitch={camSnapshot.pitchDeg}° · dist={camSnapshot.distScale} · fov={camSnapshot.fovDeg}°
                  <br />
                  look=({camSnapshot.lookX}, {camSnapshot.lookZ}) · cue={camSnapshot.cue}
                  {sceneMetrics && (
                    <>
                      <br />
                      {sceneMetrics.fps} FPS · {sceneMetrics.drawCalls} calls ·{" "}
                      {Math.round(sceneMetrics.triangles / 1000)}k tris
                    </>
                  )}
                </div>
              )}
            </div>
          </>
        )}

        {tab === "events" && (
          <>
            <div>
              <div style={sectionHeadStyle}>3D Gameplay VFX &amp; Camera Impulses</div>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({ kind: "mana-tap", at: { x: -3.2, z: 7.4 }, colorHex: 0xef8f52 })
                  }
                >
                  Mana Tap
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({
                      kind: "card-play",
                      at: { x: 0, z: 5.5 },
                      impactTier: "standard",
                    })
                  }
                >
                  Card Play
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({
                      kind: "card-play",
                      at: { x: 0.4, z: 4.5 },
                      colorHex: 0xffd57c,
                      impactTier: "epic",
                    })
                  }
                >
                  Epic Finisher
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({
                      kind: "spell-cast",
                      from: { x: 0, z: 8.5 },
                      to: { x: 0.8, z: -4.8 },
                      colorHex: 0x7fe9e0,
                      impactTier: "heavy",
                    })
                  }
                >
                  Spell Cast Arc
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({ kind: "counterspell", at: { x: 0.5, z: 0.5 } })
                  }
                >
                  Counterspell
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({ kind: "stack-resolve", at: { x: 0.2, z: 1.2 } })
                  }
                >
                  Stack Resolve
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({
                      kind: "combat-strike",
                      from: { x: -1.6, z: 4.8 },
                      to: { x: 1.2, z: -4.2 },
                      amount: 6,
                    })
                  }
                >
                  Combat Strike
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({
                      kind: "damage-hit",
                      at: { x: 0, z: -5.2 },
                      amount: 8,
                      impactTier: "epic",
                    })
                  }
                >
                  Heavy Damage (8)
                </button>
                <button
                  type="button"
                  style={chipStyle(false)}
                  onClick={() =>
                    onTriggerVfx({ kind: "turn-start", at: { x: 0, z: 6.2 } })
                  }
                >
                  Turn Start Sweep
                </button>
              </div>
            </div>

            <div>
              <div style={sectionHeadStyle}>Real 3D Tabletop Dice &amp; Coin</div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  style={{ ...chipStyle(false), flex: 1, justifyContent: "center" }}
                  onClick={() => {
                    if (!sceneHandle) return;
                    const rolled = sceneHandle.rollDice();
                    setLastPropResult(`d20 rolled: ${rolled}`);
                  }}
                >
                  <Dices size={12} /> Roll 3D d20
                </button>
                <button
                  type="button"
                  style={{ ...chipStyle(false), flex: 1, justifyContent: "center" }}
                  onClick={() => {
                    if (!sceneHandle) return;
                    const side = sceneHandle.flipCoin();
                    setLastPropResult(`d2 Coin: ${side.toUpperCase()}`);
                  }}
                >
                  Flip 3D Coin
                </button>
              </div>
              {lastPropResult && (
                <div
                  style={{
                    marginTop: 8,
                    padding: "6px 10px",
                    borderRadius: 7,
                    background: "rgba(226, 188, 107, 0.14)",
                    border: "1px solid rgba(226, 188, 107, 0.3)",
                    color: "#f7e5bc",
                    fontWeight: 600,
                    textAlign: "center",
                  }}
                >
                  {lastPropResult}
                </div>
              )}
            </div>
          </>
        )}
      </div>
    </aside>
  );
}
