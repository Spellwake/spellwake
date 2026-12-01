import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  Circle,
  Grip,
  Lock,
  Settings,
  Sparkles,
  Swords,
  Wrench,
} from "@spellwake/ui/icons";
import { useAtom } from "jotai";
import {
  parseHarnessScreenshotRequest,
  registerWindowSceneHarness,
  type CameraEventCue,
  type LiveCameraTuning,
  type LiveMatchCosmeticsUpdate,
  type LiveMatchSceneHandle,
  type SceneEffectEvent,
  type SceneHarnessBridge,
  type SceneMetrics,
} from "@spellwake/game-scene";
import type {
  PlayerDecision,
  PlayerObject,
  PlayerTarget,
  PlayerTurn,
} from "@spellwake/application-contracts";
import {
  ActionButton,
  ConfirmationDialog,
  designPixels,
  EmptyState,
  FeedbackMessages,
  LoadingShape,
  LoadingState,
  PlayerIdentity,
  TextField,
  type MatchPhase,
} from "@spellwake/ui";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import * as frame from "../../components/shell/frames.css";
import type { MatchSource, ReadyMatch } from "../../match/match-sources";
import {
  DOCK_MARGIN,
  handShownHeight,
  seatBoard,
  type TableView,
} from "../../match/table-model";
import { CombatLines, useCombat, type CombatUi } from "./combat";
import {
  CastPrompt,
  CastSource,
  ModeChoice,
  useCasting,
} from "./casting";
import { DamagePills, DamageSources, useDamage } from "./damage";
import { partitionStackEntries } from "../../match/stack-layout";
import { MatchStack, useStackReading } from "./stack";
import { evaluateConnectionHeartbeat } from "../../match/connection-heartbeat";
import {
  applyPriorityShortcut,
  createInitialPriorityState,
  isEditableTarget,
  resetYieldsOnNewTurn,
  resolvePriorityShortcut,
  shouldAutoPassPriority,
  type PriorityShortcutState,
} from "../../match/priority-shortcuts";
import { ConcedeConfirmation, MatchSettings, TableChat } from "./TablePanels";
import {
  devSceneOptionsAtom,
  hasUnseen,
  isDeveloperToolsEnabled,
  matchPreferences,
  readPreferences,
} from "../../match/table-panels";
import {
  resolveRoomMountRequest,
  useRoomCatalog,
} from "../../match/scene-rooms";
import {
  buildFeedbackPlan,
  normalizeAudioSettings,
  playTabletopAudioCue,
  type TabletopEventKind,
} from "../../match/tabletop-feedback";
import { BUILT_ANSWERS, DecisionAnswer } from "./DecisionAnswers";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { MatchTable } from "./MatchTable";

/**
 * DEMO_DATA_MUST_DELETE: DEV-only 3D match director panel. Tree-shaken out of
 * production builds because `import.meta.env.DEV` is statically `false`.
 */
const MatchDevDirector = import.meta.env.DEV
  ? lazy(async () => ({
      default: (await import("./MatchDevDirector")).MatchDevDirector,
    }))
  : null;
import { TurnPhaseRail } from "./TurnPhaseRail";
import { GameEndBand, GameEndPanel } from "./GameEnd";
import { CardInspectOverlay } from "./CardInspectOverlay";
import {
  FoldedStackBrowser,
  type StackBrowserCard,
} from "./FoldedStackBrowser";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { Portrait } from "../../account/Portrait";
import { SeatPortrait } from "./SeatPortrait";
import * as overlay from "./card-overlays.css";
import * as table from "./match-table.css";
import * as s from "./match.css";

const ICON = designPixels(20);

export const PHASE_MAP: Record<
  PlayerTurn["phase"],
  { phase: MatchPhase; label: string }
> = {
  beginning: { phase: "beginning", label: "Beginning" },
  "precombat-main": { phase: "first-main", label: "First main" },
  combat: { phase: "combat", label: "Combat" },
  "postcombat-main": { phase: "second-main", label: "Second main" },
  ending: { phase: "end", label: "Ending" },
};

const MANA_SHORT: Record<string, string> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
  colourless: "C",
};

function objectName(obj: PlayerObject): string {
  return obj.identity.kind === "known"
    ? obj.identity.characteristics.name
    : "Face-down card";
}

function targetLabel(
  target: PlayerTarget,
  objects: ReadonlyMap<string, PlayerObject>,
  seatNames: ReadonlyMap<string, string>,
): string {
  if (target.kind === "seat") return seatNames.get(target.seatId) ?? "Player";
  if (target.kind === "object") {
    const obj = objects.get(target.handle);
    return obj ? objectName(obj) : target.handle;
  }
  return `Stack ${target.handle}`;
}

function DecisionPanel({
  decision,
  objects,
  seatNames,
  pool,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  objects: ReadonlyMap<string, PlayerObject>;
  seatNames: ReadonlyMap<string, string>;
  /** The answering player's unspent mana, for a cost paid from it. */
  pool: readonly { color: string; amount: number }[];
  pending: boolean;
  onChoose: (
    response: Extract<
      Parameters<ReadyMatch["sendAction"]>[0],
      { kind: "choose" }
    >["response"],
  ) => void;
}): ReactElement {
  const [selectedHandles, setSelectedHandles] = useState<string[]>([]);
  const [selectedAttackers, setSelectedAttackers] = useState<
    Record<string, PlayerTarget>
  >({});
  const [selectedBlockers, setSelectedBlockers] = useState<
    Record<string, string[]>
  >({});
  const [chosenNumber, setChosenNumber] = useState<string>("0");

  const d = decision.domain;

  if (BUILT_ANSWERS.has(d.kind))
    return (
      <DecisionAnswer
        decision={decision}
        pool={pool}
        nameOf={(handle) => {
          const object = objects.get(handle);
          return object ? objectName(object) : "Card";
        }}
        labelOf={(target) => targetLabel(target, objects, seatNames)}
        pending={pending}
        onChoose={onChoose}
      />
    );

  if (d.kind === "options") {
    return (
      <div className={s.decisionCard} role="region" aria-label="Decision">
        <p className={s.decisionTitle}>Choose an option ({decision.kind})</p>
        <div className={s.decisionRow}>
          {d.options.map((opt) => (
            <ActionButton
              key={opt.handle}
              disabled={pending}
              onClick={() => onChoose({ kind: "option", option: opt.handle })}
            >
              {opt.label}
            </ActionButton>
          ))}
        </div>
      </div>
    );
  }

  if (d.kind === "targets") {
    return (
      <div className={s.decisionCard} role="region" aria-label="Choose target">
        <p className={s.decisionTitle}>Choose a target</p>
        <div className={s.decisionRow}>
          {d.targets.map((t, idx) => (
            <ActionButton
              key={idx}
              disabled={pending}
              onClick={() => onChoose({ kind: "target", target: t })}
            >
              {targetLabel(t, objects, seatNames)}
            </ActionButton>
          ))}
        </div>
      </div>
    );
  }

  if (d.kind === "objects") {
    const min = Number(d.minimum);
    const max = Number(d.maximum);
    const toggle = (handle: string) => {
      setSelectedHandles((curr) => {
        if (curr.includes(handle)) return curr.filter((h) => h !== handle);
        if (curr.length >= max) return [...curr.slice(1), handle];
        return [...curr, handle];
      });
    };
    const valid =
      selectedHandles.length >= min && selectedHandles.length <= max;
    return (
      <div className={s.decisionCard} role="region" aria-label="Choose cards">
        <p className={s.decisionTitle}>
          Select {min === max ? min : `${min}–${max}`} card(s) ({decision.kind})
        </p>
        <div className={s.decisionRow}>
          {d.objects.map((handle) => {
            const obj = objects.get(handle);
            const active = selectedHandles.includes(handle);
            return (
              <ActionButton
                key={handle}
                disabled={pending}
                onClick={() => toggle(handle)}
              >
                {active ? "✓ " : ""}
                {obj ? objectName(obj) : handle}
              </ActionButton>
            );
          })}
          <ActionButton
            disabled={pending || !valid}
            onClick={() =>
              onChoose({ kind: "objects", objects: selectedHandles })
            }
          >
            Confirm ({selectedHandles.length})
          </ActionButton>
        </div>
      </div>
    );
  }

  if (d.kind === "attackers") {
    const toggleAttacker = (attacker: string, defender: PlayerTarget) => {
      setSelectedAttackers((curr) => {
        if (curr[attacker]) {
          const next = { ...curr };
          delete next[attacker];
          return next;
        }
        return { ...curr, [attacker]: defender };
      });
    };
    const assignments = Object.entries(selectedAttackers).map(
      ([attacker, defender]) => ({ attacker, defender }),
    );
    return (
      <div
        className={s.decisionCard}
        role="region"
        aria-label="Declare attackers"
      >
        <p className={s.decisionTitle}>Declare attackers</p>
        <div className={s.decisionRow}>
          {d.choices.map((choice) => {
            const obj = objects.get(choice.attacker);
            const def = choice.defenders[0]!;
            const active = Boolean(selectedAttackers[choice.attacker]);
            return (
              <ActionButton
                key={choice.attacker}
                disabled={pending}
                onClick={() => toggleAttacker(choice.attacker, def)}
              >
                <Swords size={16} aria-hidden="true" />
                {active ? "Attacking: " : ""}
                {obj ? objectName(obj) : choice.attacker} →{" "}
                {targetLabel(def, objects, seatNames)}
              </ActionButton>
            );
          })}
          <ActionButton
            disabled={pending}
            onClick={() => onChoose({ kind: "attackers", assignments })}
          >
            {assignments.length > 0
              ? `Attack with ${assignments.length}`
              : "No attacks"}
          </ActionButton>
        </div>
      </div>
    );
  }

  if (d.kind === "blockers") {
    const toggleBlocker = (blocker: string, attacker: string) => {
      setSelectedBlockers((curr) => {
        const list = curr[blocker] ?? [];
        const nextList = list.includes(attacker)
          ? list.filter((a) => a !== attacker)
          : [...list, attacker];
        const next = { ...curr };
        if (nextList.length === 0) delete next[blocker];
        else next[blocker] = nextList;
        return next;
      });
    };
    const assignments = Object.entries(selectedBlockers).map(
      ([blocker, attackers]) => ({ blocker, attackers }),
    );
    return (
      <div
        className={s.decisionCard}
        role="region"
        aria-label="Declare blockers"
      >
        <p className={s.decisionTitle}>Declare blockers</p>
        <div className={s.decisionRow}>
          {d.choices.map((choice) => {
            const blockerObj = objects.get(choice.blocker);
            return choice.attackers.map((attacker) => {
              const attObj = objects.get(attacker);
              const active = (selectedBlockers[choice.blocker] ?? []).includes(
                attacker,
              );
              return (
                <ActionButton
                  key={`${choice.blocker}-${attacker}`}
                  disabled={pending}
                  onClick={() => toggleBlocker(choice.blocker, attacker)}
                >
                  {active ? "✓ " : ""}
                  {blockerObj
                    ? objectName(blockerObj)
                    : choice.blocker} blocks{" "}
                  {attObj ? objectName(attObj) : attacker}
                </ActionButton>
              );
            });
          })}
          <ActionButton
            disabled={pending}
            onClick={() => onChoose({ kind: "blockers", assignments })}
          >
            {assignments.length > 0
              ? `Block (${assignments.length})`
              : "No blocks"}
          </ActionButton>
        </div>
      </div>
    );
  }

  if (d.kind === "payment") {
    return (
      <div className={s.decisionCard} role="region" aria-label="Payment">
        <p className={s.decisionTitle}>Pay cost ({d.total} total)</p>
        <div className={s.decisionRow}>
          <ActionButton
            disabled={pending}
            onClick={() =>
              onChoose({ kind: "pay", payment: { spend: d.minimumSpend } })
            }
          >
            Pay cost
          </ActionButton>
          {d.allowDecline && (
            <ActionButton
              disabled={pending}
              onClick={() => onChoose({ kind: "decline" })}
            >
              Decline
            </ActionButton>
          )}
        </div>
      </div>
    );
  }

  if (d.kind === "library-search") {
    return (
      <div className={s.decisionCard} role="region" aria-label="Library search">
        <p className={s.decisionTitle}>Choose from library</p>
        <div className={s.decisionRow}>
          {d.eligible.map((opt) => (
            <ActionButton
              key={opt.handle}
              disabled={pending}
              onClick={() =>
                onChoose({ kind: "objects", objects: [opt.handle] })
              }
            >
              {opt.label}
            </ActionButton>
          ))}
          {!d.required && (
            <ActionButton
              disabled={pending}
              onClick={() => onChoose({ kind: "objects", objects: [] })}
            >
              Fail to find
            </ActionButton>
          )}
        </div>
      </div>
    );
  }

  if (d.kind === "number") {
    const val = Number(chosenNumber);
    const min = Number(d.minimum);
    const max = Number(d.maximum);
    const valid = Number.isInteger(val) && val >= min && val <= max;
    return (
      <div className={s.decisionCard} role="region" aria-label="Choose number">
        <p className={s.decisionTitle}>
          Choose a number ({d.minimum} to {d.maximum})
        </p>
        <div className={s.decisionRow}>
          <TextField
            label="Chosen number"
            hideLabel
            type="number"
            treatment="compact-form"
            min={min}
            max={max}
            value={chosenNumber}
            onValueChange={setChosenNumber}
            style={{ width: 96 }}
          />
          <ActionButton
            disabled={pending || !valid}
            onClick={() => onChoose({ kind: "number", value: String(val) })}
          >
            Confirm
          </ActionButton>
        </div>
      </div>
    );
  }

  if (d.kind === "legend") {
    const first = d.conflicts[0]!;
    return (
      <div className={s.decisionCard} role="region" aria-label="Legend rule">
        <p className={s.decisionTitle}>
          Choose which legendary permanent to keep
        </p>
        <div className={s.decisionRow}>
          {first.objects.map((handle) => {
            const obj = objects.get(handle);
            return (
              <ActionButton
                key={handle}
                disabled={pending}
                onClick={() =>
                  onChoose({
                    kind: "legend",
                    conflict: first.conflict,
                    keep: handle,
                  })
                }
              >
                Keep {obj ? objectName(obj) : handle}
              </ActionButton>
            );
          })}
        </div>
      </div>
    );
  }

  return (
    <div className={s.decisionCard} role="region" aria-label="Decision">
      <p className={s.decisionTitle}>Pending decision: {decision.kind}</p>
      <div className={s.decisionRow}>
        <ActionButton
          disabled={pending}
          onClick={() => onChoose({ kind: "decline" })}
        >
          Decline / Continue
        </ActionButton>
      </div>
    </div>
  );
}

/**
 * Where the turn panel docks along the lower edge (an upright phone or
 * tablet), the hand shows beneath it and the board stays above it. Measured
 * from the frame, so the table follows the shell's own layout.
 */
export function useLowerDock(): { trayHeight: number; clearBottom: number } {
  const [dock, setDock] = useState({ trayHeight: 0, clearBottom: 0 });
  const measure = useCallback(() => {
    const panel = document.querySelector('[data-frame="hud-side"]');
    const stage = { width: window.innerWidth, height: window.innerHeight };
    const box = panel?.getBoundingClientRect();
    const top = box?.top ?? 0;
    // Docked along the lower edge, the panel spans the stage; beside the
    // table it is a narrow column. Its width does not change with what it
    // holds or with the tray, so this answer cannot flip as either grows.
    const docked = !!box && box.width > stage.width * 0.6;
    const rootSize = parseFloat(
      getComputedStyle(document.documentElement).fontSize,
    );
    const next = docked
      ? {
          // The frame reserves its tray in design pixels.
          trayHeight: (handShownHeight(stage) * 16) / rootSize,
          clearBottom: stage.height - top + DOCK_MARGIN,
        }
      : { trayHeight: 0, clearBottom: 0 };
    setDock((current) =>
      Math.abs(current.trayHeight - next.trayHeight) < 1 &&
      Math.abs(current.clearBottom - next.clearBottom) < 1
        ? current
        : next,
    );
  }, []);
  // The frame reserves the tray this hook reports, which lifts the panel
  // without resizing it. No observer reports that move, so the panel is read
  // again once the tray it asked for is in place.
  useLayoutEffect(measure, [measure, dock.trayHeight]);
  useEffect(() => {
    const panel = document.querySelector('[data-frame="hud-side"]');
    const observer = new ResizeObserver(measure);
    if (panel) observer.observe(panel);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [measure]);
  return dock;
}

function LiveMatch({ source }: { source: ReadyMatch }): ReactElement {
  const dock = useLowerDock();
  const { snapshot, seatNames, seatBadges, artByPrintingId } = source;
  // Once the game is over nothing more is asked or offered at this table.
  const result = source.result ?? null;
  const series = (result && source.series) ?? null;
  // Between the games of a match there is still a match to walk away from.
  const matchGoesOn = series !== null && series.next.kind !== "over";
  // The band lifts so the finished table can be seen.
  const [resultRaised, setResultRaised] = useState(true);

  const [view, setView] = useState<TableView>({
    kind: "seat",
    seatId: snapshot.viewerSeatId,
  });
  // A seat that has left the game cannot stay the camera's subject.
  const viewedSeat =
    view.kind === "seat" &&
    snapshot.players.some((player) => player.seatId === view.seatId)
      ? view.seatId
      : null;
  const tableView: TableView =
    view.kind === "overview"
      ? view
      : { kind: "seat", seatId: viewedSeat ?? snapshot.viewerSeatId };

  const [inspectedHandle, setInspectedHandle] = useState<string | null>(null);
  const [pileView, setPileView] = useState<{
    title: string;
    cards: StackBrowserCard[];
  } | null>(null);
  const openStackBrowser = useCallback(
    (title: string, cards: StackBrowserCard[]) => {
      setChatOpen(false);
      setPileView({ title, cards });
    },
    [],
  );
  const [chatOpen, setChatOpen] = useState(false);
  const [chatDraft, setChatDraft] = useState("");
  // The newest table message this player has actually had on screen.
  const [chatSeen, setChatSeen] = useState<string | null>(null);
  const seeChat = useCallback((id: string) => setChatSeen(id), []);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [conceding, setConceding] = useState<
    "closed" | "asking" | "sending" | "failed"
  >("closed");
  const [leaveOpen, setLeaveOpen] = useState(false);
  const [leavingMatch, setLeavingMatch] = useState(false);
  const [priorityShortcuts, setPriorityShortcuts] =
    useState<PriorityShortcutState>(() => createInitialPriorityState());
  const lastAutoPassedSeqRef = useRef<string | null>(null);
  const passInFlightRef = useRef<boolean>(false);
  const ctrlModifierChordRef = useRef<{
    ctrlDown: boolean;
    shiftSeen: boolean;
    otherKeyPressed: boolean;
  }>({ ctrlDown: false, shiftSeen: false, otherKeyPressed: false });
  const currentTurnNumber = snapshot.turn?.number ?? null;
  const lastTurnNumberRef = useRef<string | null>(currentTurnNumber);

  useEffect(() => {
    setPriorityShortcuts(createInitialPriorityState());
    lastAutoPassedSeqRef.current = null;
    passInFlightRef.current = false;
  }, [source.gameId]);

  useEffect(() => {
    if (currentTurnNumber !== lastTurnNumberRef.current) {
      lastTurnNumberRef.current = currentTurnNumber;
      setPriorityShortcuts((current) => resetYieldsOnNewTurn(current));
    }
  }, [currentTurnNumber]);

  useEffect(() => {
    if (source.commandError) {
      lastAutoPassedSeqRef.current = null;
      passInFlightRef.current = false;
      setPriorityShortcuts((current) =>
        current.yieldMode === "none" ? current : { ...current, yieldMode: "none" },
      );
    }
  }, [source.commandError]);
  const [storedPrefs, storePrefs] = useAtom(matchPreferences);
  const preferences = readPreferences(storedPrefs);
  const [devOptions, setDevOptions] = useAtom(devSceneOptionsAtom);
  const devEnabled = import.meta.env.DEV && isDeveloperToolsEnabled();
  const {
    catalog: roomCatalog,
    assetBaseUrl: roomAssetBaseUrl,
    isLoading: roomCatalogLoading,
  } = useRoomCatalog();
  const roomRequest = useMemo(
    () =>
      resolveRoomMountRequest(
        preferences.roomId,
        roomCatalog,
        roomAssetBaseUrl,
      ),
    [preferences.roomId, roomCatalog, roomAssetBaseUrl],
  );
  const sceneHandleRef = useRef<LiveMatchSceneHandle | null>(null);
  const [sceneHandleState, setSceneHandleState] =
    useState<LiveMatchSceneHandle | null>(null);
  const [sceneMetrics, setSceneMetrics] = useState<SceneMetrics | null>(null);
  const [tableReady, setTableReady] = useState(false);
  const [viewerLoadProgress, setViewerLoadProgress] = useState(0.14);
  const handleLoadProgress = useCallback((fraction: number) => {
    setViewerLoadProgress((curr) =>
      Math.max(curr, 0.16 + Math.min(1, Math.max(0, fraction)) * 0.78),
    );
  }, []);
  const handleTableReady = useCallback(() => {
    setViewerLoadProgress(1);
    setTableReady(true);
  }, []);
  const handleSceneHandle = useCallback((handle: LiveMatchSceneHandle | null) => {
    sceneHandleRef.current = handle;
    setSceneHandleState(handle);
  }, []);

  const [devCosmeticsOverride, setDevCosmeticsOverride] =
    useState<LiveMatchCosmeticsUpdate | null>(null);
  const [devCameraCueOverride, setDevCameraCueOverride] = useState<
    CameraEventCue | "auto"
  >("auto");
  const [devCameraTuning, setDevCameraTuning] = useState<LiveCameraTuning>({});
  const audioCtxRef = useRef<AudioContext | null>(null);

  useEffect(() => {
    return () => {
      const ctx = audioCtxRef.current;
      audioCtxRef.current = null;
      if (ctx && ctx.state !== "closed") {
        void ctx.close().catch(() => {});
      }
    };
  }, []);

  const triggerTabletopEffect = useCallback(
    (event: SceneEffectEvent): void => {
      sceneHandleRef.current?.triggerEffect(event);
      try {
        if (typeof AudioContext !== "undefined") {
          if (!audioCtxRef.current) {
            audioCtxRef.current = new AudioContext();
          }
          if (audioCtxRef.current.state === "suspended") {
            void audioCtxRef.current.resume().catch(() => {});
          }
          const mapKind = (): { kind: TabletopEventKind; magnitude: number } => {
            switch (event.kind) {
              case "mana-tap":
                return { kind: "card_tap", magnitude: 1 };
              case "card-play":
                return {
                  kind:
                    event.impactTier === "epic" ? "mythic_enter" : "land_play",
                  magnitude: event.impactTier === "heavy" ? 6 : 2,
                };
              case "spell-cast":
                return {
                  kind: "spell_cast",
                  magnitude: event.impactTier === "heavy" ? 6 : 3,
                };
              case "counterspell":
                return { kind: "counterspell", magnitude: 4 };
              case "combat-strike":
                return { kind: "damage", magnitude: event.amount ?? 3 };
              case "damage-hit":
                return { kind: "damage", magnitude: event.amount };
              case "stack-resolve":
                return { kind: "spell_cast", magnitude: 3 };
              case "turn-start":
                return { kind: "turn_pass", magnitude: 1 };
            }
          };
          const mapped = mapKind();
          const audioSettings = normalizeAudioSettings({
            masterVolume: preferences.master / 100,
            sfxVolume: preferences.effects / 100,
            ambienceVolume: preferences.music / 100,
            spikeFastMode: preferences.spikeFastMode,
          });
          const plan = buildFeedbackPlan(
            mapped.kind,
            audioSettings,
            mapped.magnitude,
          );
          playTabletopAudioCue(audioCtxRef.current, plan);
        }
      } catch {
        // Ignore audio playback errors in headless/restricted contexts.
      }
    },
    [
      preferences.master,
      preferences.effects,
      preferences.music,
      preferences.spikeFastMode,
    ],
  );

  const effectiveFreeLook = devEnabled && devOptions.freeLook;
  const effectiveLightingMode = devEnabled ? devOptions.lightingMode : "baked";
  const effectiveSeatCountOverride = devEnabled
    ? devOptions.previewSeatCount
    : null;
  const showDevPerfHud = devEnabled && devOptions.showPerfHud;

  // Non-prod keyboard shortcut: press F to toggle Free-Look camera inspection.
  useEffect(() => {
    if (!devEnabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== "f" || event.ctrlKey || event.metaKey || event.altKey) {
        return;
      }
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      setDevOptions((current) => ({ ...current, freeLook: !current.freeLook }));
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [devEnabled, setDevOptions]);

  const objectByHandle = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );

  const zoneByType = useMemo(() => {
    const find = (type: string, ownerSeatId: string | null) =>
      snapshot.zones.find(
        (z) => z.zoneType === type && z.ownerSeatId === ownerSeatId,
      );
    return {
      battlefield: find("battlefield", null),
      exile: find("exile", null),
      command: find("command", null),
      viewerHand: find("hand", snapshot.viewerSeatId),
      viewerGraveyard: find("graveyard", snapshot.viewerSeatId),
    };
  }, [snapshot.zones, snapshot.viewerSeatId]);

  const objectsIn = (zone: typeof zoneByType.battlefield): PlayerObject[] => {
    if (!zone || zone.visibility === "hidden") return [];
    return zone.objects
      .map((h) => objectByHandle.get(h))
      .filter((o): o is PlayerObject => Boolean(o));
  };

  const exileObjects = objectsIn(zoneByType.exile);
  const commandObjects = objectsIn(zoneByType.command);

  const viewerPlayer = snapshot.players.find(
    (p) => p.seatId === snapshot.viewerSeatId,
  );

  // Out of the game, a player stays at the table and watches.
  const watching = viewerPlayer?.eliminated ?? false;
  const { commandPending, commandError, dismissCommandError } = source;
  useEffect(() => {
    if (conceding !== "sending" || commandPending) return;
    if (watching) setConceding("closed");
    else if (commandError) {
      // The confirmation says so itself, in place.
      dismissCommandError();
      setConceding("failed");
    }
  }, [conceding, commandPending, commandError, watching, dismissCommandError]);
  const shownNames = useMemo(
    () =>
      new Map(
        snapshot.players.map((player) => {
          const name = seatNames.get(player.seatId) ?? "Player";
          return [
            player.seatId,
            player.eliminated
              ? `${name} · ${player.seatId === snapshot.viewerSeatId ? "Conceded" : "Out"}`
              : name,
          ] as const;
        }),
      ),
    [snapshot.players, snapshot.viewerSeatId, seatNames],
  );

  const hasPriority =
    !watching &&
    !result &&
    (snapshot.turn?.prioritySeatIds.includes(snapshot.viewerSeatId) ?? false);
  const isViewerTurn =
    snapshot.turn?.activeSeatIds.includes(snapshot.viewerSeatId) ?? false;

  const activeDecision = result
    ? undefined
    : snapshot.decisions.find((d) =>
        d.respondingSeatIds.includes(snapshot.viewerSeatId),
      );

  const combat = useCombat(activeDecision ?? null, source);

  const phaseInfo = snapshot.turn
    ? PHASE_MAP[snapshot.turn.phase]
    : { phase: "beginning" as MatchPhase, label: "Opening" };

  const turnLabel = snapshot.turn
    ? isViewerTurn
      ? "Your turn"
      : `${seatNames.get(snapshot.turn.activeSeatIds[0] ?? "") ?? "Opponent"}’s turn`
    : "Preparing game";

  const artFor = (obj: PlayerObject): string | undefined =>
    obj.identity.kind !== "known"
      ? undefined
      : ((obj.identity.customCardRevisionId
          ? ((obj.transformFace?.backFaceUp
              ? source.customFaceByRevisionId?.get(
                  `${obj.identity.customCardRevisionId}:1`,
                )
              : undefined) ??
            source.customFaceByRevisionId?.get(
              obj.identity.customCardRevisionId,
            ))
          : undefined) ??
        (obj.identity.printingId
          ? artByPrintingId.get(obj.identity.printingId)
          : undefined) ??
        source.faceByName?.get(obj.identity.characteristics.name));

  const damage = useDamage(activeDecision ?? null, source, (handle) => {
    const object = objectByHandle.get(handle);
    return {
      name: object ? objectName(object) : "Card",
      face: object ? artFor(object) : undefined,
    };
  });
  const castCancelBlocked =
    inspectedHandle !== null ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    pileView !== null;
  // A spell is cast only while nothing else is asked and the player may act.
  const casting = useCasting(
    source,
    hasPriority && !activeDecision && !source.chooseOpening,
    (handle) => {
      const object = objectByHandle.get(handle);
      if (!object) return null;
      const name = objectName(object);
      const src = artFor(object);
      const rulesText =
        object.identity.kind === "known"
          ? object.identity.characteristics.rulesText
          : undefined;
      const printed = source.printedModesByName?.get(name) ?? null;
      return { name, src, rulesText, printed };
    },
    (target) =>
      target.kind === "seat"
        ? (seatNames.get(target.seatId) ?? "Player")
        : target.kind === "object"
          ? ((object) => (object ? objectName(object) : "Card"))(
              objectByHandle.get(target.handle),
            )
          : "Spell",
    castCancelBlocked,
  );
  // What is being declared, assigned or cast on the table, if anything.
  const declaring: CombatUi | null = combat.ui ?? damage ?? casting.ui;
  const reading = useStackReading(snapshot);
  const follow = `${tableView.kind === "seat" ? tableView.seatId : "table"}:${snapshot.throughEventSequence}:${dock.clearBottom}`;

  const inspected = inspectedHandle
    ? (objectByHandle.get(inspectedHandle) ?? null)
    : null;

  // Automatic event-driven camera choreography derived from real match state.
  const derivedCameraCue: CameraEventCue = result
    ? result.outcome === "won"
      ? "victory"
      : "defeat"
    : activeDecision?.kind === "mulligan"
      ? "mulligan"
      : damage !== null
        ? "damage"
        : activeDecision?.domain.kind === "attackers"
          ? "combat-attackers"
          : activeDecision?.domain.kind === "blockers"
            ? "combat-blockers"
            : casting.prompt !== null || casting.ui !== null
              ? "casting"
              : snapshot.stack.length > 0
                ? "stack"
                : inspected !== null
                  ? "inspect"
                  : "idle";
  const effectiveCameraCue: CameraEventCue =
    devEnabled && devCameraCueOverride !== "auto"
      ? devCameraCueOverride
      : derivedCameraCue;

  const activateAbility = (
    obj: PlayerObject,
    ab: PlayerObject["abilities"][number],
  ) => {
    if (ab.kind === "mana") {
      const worldPos = sceneHandleRef.current?.getCardWorldPosition(
        `card:${obj.handle}`,
      );
      if (worldPos) {
        triggerTabletopEffect({ kind: "mana-tap", at: worldPos });
      }
      void source.sendAction({
        kind: "activate-mana",
        source: obj.handle,
        ability: ab.handle,
      });
    } else if (ab.kind === "cycling") {
      void source.sendAction({
        kind: "cycle",
        source: obj.handle,
        ability: ab.handle,
        payment: null,
      });
    } else {
      void source.sendAction({
        kind: "activate-untargeted-ability",
        source: obj.handle,
        ability: ab.handle,
        payment: null,
      });
    }
  };

  // Left-click: directly cast/play from hand, target/declare if prompted, or activate
  // a permanent's ability (opening the on-card ability picker when it has multiple).
  const handleCardAction = (
    obj: PlayerObject,
    zoneKind: "hand" | "battlefield",
  ) => {
    if (zoneKind === "battlefield" && declaring?.onCard(obj)) return;
    if (!hasPriority || source.commandPending) return;
    if (zoneKind === "hand") {
      if (casting.playable.has(obj.handle)) {
        // Capture the card's current hand screen center so click-to-cast glides
        // straight out of your hand into center stage instead of popping in.
        const stageEl = document.querySelector<HTMLElement>("[data-match-table]");
        const cardEl = document.querySelector<HTMLElement>(
          `[data-anchor="card:${CSS.escape(obj.handle)}"]`,
        );
        if (stageEl && cardEl) {
          const sb = stageEl.getBoundingClientRect();
          const cb = cardEl.getBoundingClientRect();
          setCastOrigin({
            x: cb.left - sb.left + cb.width / 2,
            y: cb.top - sb.top + cb.height / 2,
          });
        } else {
          setCastOrigin(null);
        }
        casting.begin(obj.handle);
        return;
      }
      const isLand = obj.publicProperties?.cardTypes.includes("land");
      if (isLand) {
        triggerTabletopEffect({
          kind: "card-play",
          at: { x: 0, z: 6.2 },
          impactTier: "subtle",
        });
        void source.sendAction({ kind: "play-land", source: obj.handle });
        return;
      }
      if (source.castOffers === undefined) {
        void source.sendAction({
          kind: "cast-untargeted",
          source: obj.handle,
          payment: null,
        });
      }
      return;
    }
    const mine =
      (obj.controllerSeatId ?? obj.ownerSeatId) === snapshot.viewerSeatId;
    if (!mine) return;
    const activatable = obj.abilities.filter(
      (ab) => ab.kind !== "mana" || !obj.tapped,
    );
    if (activatable.length === 1) {
      activateAbility(obj, activatable[0]!);
      return;
    }
    if (activatable.length > 1) {
      setInspectedHandle(obj.handle);
    }
  };

  // Dragging a card out of hand onto the table casts/plays it immediately,
  // gliding smoothly from the exact drop point into center stage.
  const [castOrigin, setCastOrigin] = useState<{ x: number; y: number } | null>(
    null,
  );
  const handleCardPlay = (
    obj: PlayerObject,
    releasePos?: { x: number; y: number },
  ) => {
    if (!hasPriority || source.commandPending) return;
    if (casting.playable.has(obj.handle)) {
      setCastOrigin(releasePos ?? null);
      casting.begin(obj.handle);
      return;
    }
    const isLand = obj.publicProperties?.cardTypes.includes("land");
    if (isLand) {
      void source.sendAction({ kind: "play-land", source: obj.handle });
      return;
    }
    if (source.castOffers === undefined) {
      void source.sendAction({
        kind: "cast-untargeted",
        source: obj.handle,
        payment: null,
      });
    }
  };

  useEffect(() => {
    if (!casting.activeSource) setCastOrigin(null);
  }, [casting.activeSource]);

  // Right-click on any card (hand or battlefield): open close-up card inspection.
  const handleCardInspect = (obj: PlayerObject) => {
    setInspectedHandle(obj.handle);
  };

  const handleLeaveTable = () => {
    if (matchGoesOn) setLeavingMatch(true);
    else if (watching || result) source.onLeave();
    else setLeaveOpen(true);
  };

  const viewingOtherSeat =
    tableView.kind === "seat" && tableView.seatId !== snapshot.viewerSeatId;

  const openZoneCards = (
    title: string,
    objects: readonly PlayerObject[],
  ) => {
    openStackBrowser(
      title,
      objects.map((object) => ({
        id: object.handle,
        object,
        faceUp: object.identity.kind === "known",
      })),
    );
  };

  // The dot clears only once the newest message has been on screen.
  const unreadChat = !chatOpen && hasUnseen(source.chat.messages, chatSeen);

  // MTGO-grade priority shortcuts (Space/Enter, F6, Shift+F6, Ctrl, Shift+Ctrl, Esc).
  const modalBlockingShortcuts =
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    Boolean(pileView) ||
    Boolean(inspectedHandle) ||
    Boolean(casting.modeChoice) ||
    Boolean(source.chooseOpening) ||
    Boolean(result);

  useEffect(() => {
    if (watching) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Control") {
        if (
          !event.repeat &&
          !event.altKey &&
          !event.metaKey &&
          !isEditableTarget(event.target)
        ) {
          ctrlModifierChordRef.current = {
            ctrlDown: true,
            shiftSeen: event.shiftKey,
            otherKeyPressed: false,
          };
        }
        return;
      }
      if (ctrlModifierChordRef.current.ctrlDown) {
        if (event.key === "Shift") {
          ctrlModifierChordRef.current.shiftSeen = true;
          return;
        }
        ctrlModifierChordRef.current.otherKeyPressed = true;
        return;
      }

      const command = resolvePriorityShortcut(event, {
        modalOpen: modalBlockingShortcuts,
      });
      if (!command) return;
      if (command.kind === "cancel_yields" && chatOpen) {
        return;
      }
      if (command.kind === "pass_or_resolve") {
        if (event.key === " " || event.code === "Space") {
          event.preventDefault();
        }
        if (
          hasPriority &&
          !source.commandPending &&
          !passInFlightRef.current &&
          !declaring &&
          !activeDecision &&
          !casting.dividing
        ) {
          event.preventDefault();
          lastAutoPassedSeqRef.current = snapshot.throughEventSequence;
          passInFlightRef.current = true;
          setPriorityShortcuts((current) =>
            applyPriorityShortcut(current, command),
          );
          void source.sendAction({ kind: "pass" }).finally(() => {
            passInFlightRef.current = false;
          });
        }
        return;
      }
      if (
        command.kind === "toggle_smart_yield_eot" ||
        command.kind === "toggle_hard_yield_eot"
      ) {
        event.preventDefault();
      }
      setPriorityShortcuts((current) => applyPriorityShortcut(current, command));
    };

    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key !== "Control" || !ctrlModifierChordRef.current.ctrlDown) {
        return;
      }
      const chord = ctrlModifierChordRef.current;
      ctrlModifierChordRef.current = {
        ctrlDown: false,
        shiftSeen: false,
        otherKeyPressed: false,
      };
      if (
        chord.otherKeyPressed ||
        modalBlockingShortcuts ||
        event.altKey ||
        event.metaKey ||
        isEditableTarget(event.target)
      ) {
        return;
      }
      setPriorityShortcuts((current) =>
        applyPriorityShortcut(
          current,
          chord.shiftSeen
            ? { kind: "toggle_full_control" }
            : { kind: "arm_full_control_once" },
        ),
      );
    };

    const onWindowBlur = () => {
      ctrlModifierChordRef.current = {
        ctrlDown: false,
        shiftSeen: false,
        otherKeyPressed: false,
      };
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onWindowBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onWindowBlur);
    };
  }, [
    watching,
    modalBlockingShortcuts,
    chatOpen,
    hasPriority,
    source,
    snapshot.throughEventSequence,
    declaring,
    activeDecision,
    casting.dividing,
  ]);

  // Execute auto-pass once per accepted event sequence when yielding priority.
  useEffect(() => {
    if (watching || result || source.commandPending || passInFlightRef.current) {
      return;
    }
    const topStackItem = snapshot.stack[snapshot.stack.length - 1] ?? null;
    const opponentActedOnStack =
      topStackItem !== null &&
      topStackItem.controllerSeatId !== snapshot.viewerSeatId;
    const stackTopSourceKey =
      topStackItem?.sourceObject ?? topStackItem?.handle ?? null;
    const autoPass = shouldAutoPassPriority(priorityShortcuts, {
      hasPriority,
      stackTopSourceKey,
      opponentActedOnStack,
      blockersRequired: Boolean(declaring),
      mandatoryChoicePending:
        Boolean(activeDecision) ||
        Boolean(casting.dividing) ||
        Boolean(casting.modeChoice) ||
        Boolean(source.chooseOpening),
    });
    if (
      autoPass &&
      lastAutoPassedSeqRef.current !== snapshot.throughEventSequence
    ) {
      lastAutoPassedSeqRef.current = snapshot.throughEventSequence;
      passInFlightRef.current = true;
      void source.sendAction({ kind: "pass" }).finally(() => {
        passInFlightRef.current = false;
      });
    }
  }, [
    watching,
    result,
    source,
    snapshot.stack,
    snapshot.viewerSeatId,
    snapshot.throughEventSequence,
    priorityShortcuts,
    hasPriority,
    declaring,
    activeDecision,
    casting.dividing,
    casting.modeChoice,
  ]);

  const priorityStatusNote = priorityShortcuts.fullControl
    ? "Full Control (Shift+Ctrl)"
    : priorityShortcuts.holdFullControlOnce
      ? "Full Control (next action)"
      : priorityShortcuts.yieldMode === "hard_eot"
        ? "Hard Yield EOT (Esc to cancel)"
        : priorityShortcuts.yieldMode === "smart_eot"
          ? "Yield EOT (Esc to cancel)"
          : null;
  const stackPartition = useMemo(() => {
    const stackZone = snapshot.zones.find((z) => z.zoneType === "stack");
    const spellHandles = new Set(
      stackZone?.visibility === "visible" ? stackZone.objects : [],
    );
    return partitionStackEntries(snapshot.stack, spellHandles, isViewerTurn);
  }, [snapshot.zones, snapshot.stack, isViewerTurn]);
  // Live server-clock heartbeat so a silent socket freeze never looks like opponent slow-play.
  const [lastServerSyncAtMs, setLastServerSyncAtMs] = useState<number>(() =>
    Date.now(),
  );
  const [heartbeatNowMs, setHeartbeatNowMs] = useState<number>(() =>
    Date.now(),
  );
  useEffect(() => {
    const now = Date.now();
    setLastServerSyncAtMs(now);
    setHeartbeatNowMs(now);
  }, [source.snapshot, source.connectionState]);
  useEffect(() => {
    if (result || source.connectionState === "ended") return;
    const timer = window.setInterval(() => {
      setHeartbeatNowMs(Date.now());
    }, 2000);
    return () => window.clearInterval(timer);
  }, [result, source.connectionState]);
  const heartbeat = evaluateConnectionHeartbeat(
    source.connectionState,
    lastServerSyncAtMs,
    heartbeatNowMs,
  );

  // The chat and the band want the same part of a small screen. The chat is
  // the one being used, so the result waits in the turn panel beside it.
  const bandShown = result !== null && resultRaised && !chatOpen;

  // Expose reusable seat-parity harness bridge (observation, PlayerCommand dispatch,
  // room/quality controls, VFX, and on-demand seat screenshots) in non-prod builds.
  const harnessStateRef = useRef({
    source,
    tableView,
    hasPriority,
    activeDecisionId: activeDecision?.decision ?? null,
    playableHandHandles: Array.from(casting.playable),
    roomId: roomRequest.roomId,
    rooms: roomCatalog.rooms,
    preferences,
    sceneMetrics,
  });
  harnessStateRef.current = {
    source,
    tableView,
    hasPriority,
    activeDecisionId: activeDecision?.decision ?? null,
    playableHandHandles: Array.from(casting.playable),
    roomId: roomRequest.roomId,
    rooms: roomCatalog.rooms,
    preferences,
    sceneMetrics,
  };

  useEffect(() => {
    if (!devEnabled) return;
    const bridge: SceneHarnessBridge = {
      version: "1",
      getObservation() {
        const cur = harnessStateRef.current;
        const names: Record<string, string> = {};
        for (const [id, name] of cur.source.seatNames) {
          names[id] = name;
        }
        return {
          matchId: cur.source.matchId,
          gameId: cur.source.gameId,
          viewerSeatId: cur.source.snapshot.viewerSeatId,
          view: cur.tableView,
          seatNames: names,
          snapshot: cur.source.snapshot,
          playableHandHandles: cur.playableHandHandles,
          hasPriority: cur.hasPriority,
          activeDecisionId: cur.activeDecisionId,
          activeRoomId: cur.roomId,
          graphicsQuality: cur.preferences.graphicsQuality,
          cameraAngle: cur.preferences.cameraAngle,
          metrics: cur.sceneMetrics,
        };
      },
      async dispatchAction(action) {
        try {
          await harnessStateRef.current.source.sendAction(action);
          return { status: "success", data: { accepted: true } };
        } catch (error: unknown) {
          return {
            status: "fail",
            reason:
              error instanceof Error ? error.message : "Action dispatch failed",
          };
        }
      },
      setView(nextView) {
        setView(nextView);
      },
      setGraphicsQuality(graphicsQuality) {
        const cur = harnessStateRef.current.preferences;
        storePrefs({ ...cur, graphicsQuality });
      },
      setCameraAngle(cameraAngle) {
        const cur = harnessStateRef.current.preferences;
        storePrefs({ ...cur, cameraAngle });
      },
      setRoom(roomId) {
        const cur = harnessStateRef.current.preferences;
        storePrefs({ ...cur, roomId });
      },
      listRooms() {
        return harnessStateRef.current.rooms;
      },
      setFreeLook(freeLook) {
        setDevOptions((current) => ({ ...current, freeLook }));
      },
      setLightingMode(lightingMode) {
        setDevOptions((current) => ({ ...current, lightingMode }));
      },
      triggerEffect(event) {
        return sceneHandleRef.current?.triggerEffect(event) ?? false;
      },
      captureScreenshot(request) {
        const parsed = parseHarnessScreenshotRequest(request);
        if (parsed.status === "fail") return parsed;
        const handle = sceneHandleRef.current;
        if (!handle) {
          return { status: "fail", reason: "3D scene handle not mounted" };
        }
        const shot = handle.captureScreenshot(parsed.data);
        if (shot.status === "fail") return shot;
        return {
          status: "success",
          data: {
            ...shot.data,
            view: harnessStateRef.current.tableView,
          },
        };
      },
    };
    return registerWindowSceneHarness(bridge);
  }, [devEnabled, setDevOptions, storePrefs]);

  return (
    <>
      <MatchLoadingScreen
        ready={tableReady}
        viewerLoadProgress={viewerLoadProgress}
        snapshot={snapshot}
        seatNames={seatNames}
        seatBadges={seatBadges}
      />
      <ImmersiveFrame
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <>
            <button
              type="button"
              className={`${frame.hudButton} ${s.circleHudButton}`}
              aria-label="Settings"
              aria-expanded={settingsOpen}
              onClick={() => {
                // Settings take the screen; the chat keeps its draft and place.
                setChatOpen(false);
                setSettingsOpen(true);
              }}
            >
              <Settings size={ICON} aria-hidden="true" />
            </button>
            <span className={s.chatButton}>
              <button
                type="button"
                className={`${frame.hudButton} ${s.circleHudButton}`}
                aria-label={
                  unreadChat ? "Table chat, unread messages" : "Table chat"
                }
                aria-expanded={chatOpen}
                onClick={() => {
                  // Opening the chat lifts the band for good and tucks the DEV drawer.
                  if (!chatOpen && result) setResultRaised(false);
                  if (!chatOpen && devOptions.directorOpen) {
                    setDevOptions((curr) => ({ ...curr, directorOpen: false }));
                  }
                  setChatOpen(!chatOpen);
                }}
              >
                <svg
                  xmlns="http://www.w3.org/2000/svg"
                  viewBox="0 0 640 640"
                  width={ICON}
                  height={ICON}
                  fill="currentColor"
                  aria-hidden="true"
                >
                  <path d="M416 208C416 305.2 330 384 224 384C197.3 384 171.9 379 148.8 370L67.2 413.2C57.9 418.1 46.5 416.4 39 409C31.5 401.6 29.8 390.1 34.8 380.8L70.4 313.6C46.3 284.2 32 247.6 32 208C32 110.8 118 32 224 32C330 32 416 110.8 416 208zM416 576C321.9 576 243.6 513.9 227.2 432C347.2 430.5 451.5 345.1 463 229.3C546.3 248.5 608 317.6 608 400C608 439.6 593.7 476.2 569.6 505.6L605.2 572.8C610.1 582.1 608.4 593.5 601 601C593.6 608.5 582.1 610.2 572.8 605.2L491.2 562C468.1 571 442.7 576 416 576z" />
                </svg>
              </button>
              {unreadChat && (
                <span className={s.unreadDot} aria-hidden="true" />
              )}
            </span>
            {devEnabled && (
              <button
                type="button"
                className={`${frame.hudButton} ${s.circleHudButton}`}
                aria-label="Developer tools"
                aria-expanded={devOptions.directorOpen}
                title="Dev Director (`)"
                onClick={() => {
                  const nextOpen = !devOptions.directorOpen;
                  if (nextOpen) setChatOpen(false);
                  setDevOptions((curr) => ({ ...curr, directorOpen: nextOpen }));
                }}
              >
                <Wrench size={ICON} aria-hidden="true" />
              </button>
            )}
          </>
        }
        players={
          <>
            <button
              type="button"
              className={`${frame.hudButton} ${s.circleHudButton}`}
              aria-label={
                tableView.kind === "overview"
                  ? "Return to your board"
                  : "View the whole table"
              }
              aria-pressed={tableView.kind === "overview"}
              onClick={() =>
                setView(
                  tableView.kind === "overview"
                    ? { kind: "seat", seatId: snapshot.viewerSeatId }
                    : { kind: "overview" },
                )
              }
            >
              {tableView.kind === "overview" ? (
                <Circle
                  size={designPixels(11)}
                  fill="currentColor"
                  aria-hidden="true"
                />
              ) : (
                <Grip size={ICON} aria-hidden="true" />
              )}
            </button>
            {snapshot.players.map((player, seatIndex) => {
              const name = seatNames.get(player.seatId) ?? "Player";
              const out = player.eliminated;
              const takingTurn =
                !result &&
                (snapshot.turn?.activeSeatIds.includes(player.seatId) ?? false);
              return (
                <span
                  key={player.seatId}
                  className={table.seatAnchor}
                  data-anchor={`seat:${player.seatId}`}
                  data-out={out || undefined}
                  data-recipient={(
                    declaring?.seatMarks ?? reading.seatMarks
                  ).get(player.seatId)}
                >
                  <PlayerIdentity
                    presentation="seat"
                    name={shownNames.get(player.seatId) ?? name}
                    {...(out ? {} : { life: Number(player.life) || 0 })}
                    actionLabel={
                      player.seatId === snapshot.viewerSeatId
                        ? "View your board"
                        : `View ${name}’s board`
                    }
                    onActivate={() => {
                      if (declaring?.onSeat(player.seatId)) return;
                      setView({ kind: "seat", seatId: player.seatId });
                    }}
                    takingTurn={takingTurn}
                    viewingOpponent={
                      tableView.kind === "seat" &&
                      tableView.seatId === player.seatId &&
                      player.seatId !== snapshot.viewerSeatId
                    }
                    portrait={
                      seatBadges?.get(player.seatId) ? (
                        <Portrait
                          portrait={seatBadges.get(player.seatId)!.portrait}
                          sealId={seatBadges.get(player.seatId)!.sealId}
                          diameter={32}
                        />
                      ) : (
                        <SeatPortrait name={name} index={seatIndex} />
                      )
                    }
                  />
                </span>
              );
            })}
          </>
        }
        trailing={
          <MatchGlobalTrailing
            iconSize={ICON}
            onLeaveTable={handleLeaveTable}
          />
        }
        side={
          <>
            {!result &&
              (exileObjects.length > 0 || commandObjects.length > 0) && (
                <div className={s.zoneCluster}>
                  {exileObjects.length > 0 && (
                    <button
                      type="button"
                      className={s.zonePill}
                      onClick={() => openZoneCards("Exile", exileObjects)}
                    >
                      Exile ({exileObjects.length})
                    </button>
                  )}
                  {commandObjects.length > 0 && (
                    <button
                      type="button"
                      className={s.zonePill}
                      onClick={() => openZoneCards("Command", commandObjects)}
                    >
                      Command ({commandObjects.length})
                    </button>
                  )}
                </div>
              )}
            {!result && (
              <span
                className={s.statusBadge}
                role="status"
                data-heartbeat={
                  heartbeat.isWarning
                    ? "warning"
                    : heartbeat.status === "live"
                      ? "live"
                      : "neutral"
                }
                title={
                  heartbeat.isWarning
                    ? "Server clock sync is delayed or reconnecting."
                    : "Connected to authoritative server match clock."
                }
              >
                <span className={s.heartbeatDot} aria-hidden="true" />
                {heartbeat.label}
              </span>
            )}
            {!result && viewerPlayer && viewerPlayer.manaPool.length > 0 && (
              <div className={s.manaBar} aria-label="Mana pool">
                <Sparkles size={13} aria-hidden="true" />
                {viewerPlayer.manaPool.map((m, idx) => (
                  <span key={m.color}>
                    {idx > 0 ? " · " : ""}
                    {m.amount}
                    {MANA_SHORT[m.color] ?? m.color}
                  </span>
                ))}
              </div>
            )}
            {damage && <DamageSources sources={damage.sources} />}
            <div className={s.sideDecisions}>
              {source.chooseOpening && !result && (
                <div className={s.decisionCard}>
                  <p className={s.decisionTitle}>Choose play or draw</p>
                  <div className={s.decisionRow}>
                    <ActionButton
                      disabled={source.commandPending}
                      onClick={() => void source.chooseOpening?.(true)}
                    >
                      Play first
                    </ActionButton>
                    <ActionButton
                      disabled={source.commandPending}
                      onClick={() => void source.chooseOpening?.(false)}
                    >
                      Draw first
                    </ActionButton>
                  </div>
                </div>
              )}
              {activeDecision && !declaring && !casting.dividing && (
                <DecisionPanel
                  key={activeDecision.decision}
                  decision={activeDecision}
                  objects={objectByHandle}
                  seatNames={seatNames}
                  pool={(viewerPlayer?.manaPool ?? []).map((mana) => ({
                    color: mana.color,
                    amount: Number(mana.amount),
                  }))}
                  pending={source.commandPending}
                  onChoose={(response) =>
                    void source.sendAction({
                      kind: "choose",
                      decision: activeDecision.decision,
                      response,
                    })
                  }
                />
              )}
            </div>
            {result ? (
              !bandShown && (
                <GameEndPanel
                  result={result}
                  series={series}
                  onLeave={source.onLeave}
                />
              )
            ) : (
              <TurnPhaseRail
                turnLabel={turnLabel}
                phase={phaseInfo.phase}
                phaseLabel={phaseInfo.label}
                watching={watching}
                primary={
                  watching
                    ? null
                    : declaring
                      ? declaring.primary
                      : hasPriority
                        ? {
                            label: snapshot.stack.length > 0 ? "Resolve" : "Next",
                            pending: source.commandPending,
                            onActivate: () =>
                              void source.sendAction({ kind: "pass" }),
                          }
                        : null
                }
                secondary={declaring?.secondary ?? null}
                status={
                  declaring
                    ? declaring.status
                    : activeDecision
                      ? `Action required: ${activeDecision.kind}`
                      : priorityStatusNote
                        ? priorityStatusNote
                        : hasPriority && combat.note
                          ? combat.note
                          : null
                }
              />
            )}
          </>
        }
      >
        <MatchTable
          snapshot={snapshot}
          view={tableView}
          seatNames={shownNames}
          seatBadges={seatBadges}
          faceOf={artFor}
          marks={declaring?.marks ?? reading.marks}
          isPlayable={(object) => casting.playable.has(object.handle)}
          handTucked={
            casting.prompt !== null || combat.ui !== null || damage !== null
          }
          targetingActive={casting.prompt !== null || combat.ui !== null}
          seatSnapActive={
            casting.ui !== null ||
            combat.ui !== null ||
            snapshot.stack.length > 0
          }
          hiddenHandHandle={casting.activeSource}
          targetableSeats={
            casting.ui
              ? casting.targetSeats
              : combat.ui
                ? new Set(combat.ui.seatMarks.keys())
                : undefined
          }
          targetedSeats={
            casting.ui
              ? new Set(
                  casting.lockedTargets.flatMap((t) =>
                    t.kind === "seat" ? [t.seatId] : [],
                  ),
                )
              : combat.ui
                ? new Set(
                    [...combat.ui.seatMarks.entries()]
                      .filter(([, mark]) => mark === "assigned")
                      .map(([seatId]) => seatId),
                  )
                : undefined
          }
          onTargetSeat={
            casting.ui
              ? casting.chooseSeat
              : combat.ui
                ? (seatId) => void combat.ui?.onSeat(seatId)
                : undefined
          }
          clearBottom={dock.clearBottom}
          graphicsQuality={preferences.graphicsQuality}
          cameraAngle={preferences.cameraAngle}
          cameraCue={effectiveCameraCue}
          cameraTuning={devEnabled ? devCameraTuning : null}
          fastMode={preferences.spikeFastMode}
          cosmeticsOverride={devEnabled ? devCosmeticsOverride : null}
          showAnchorDebug={devEnabled && devOptions.showAnchorDebug}
          showEdgeZones={devEnabled && devOptions.showEdgeZones}
          foilAllCards={devEnabled && devOptions.foilAllCards}
          roomRequest={roomRequest}
          roomCatalogLoading={roomCatalogLoading}
          seatCountOverride={effectiveSeatCountOverride}
          freeLook={effectiveFreeLook}
          lightingMode={effectiveLightingMode}
          onMetrics={showDevPerfHud ? setSceneMetrics : undefined}
          onSceneHandle={handleSceneHandle}
          onTableReady={handleTableReady}
          onLoadProgress={handleLoadProgress}
          onSelectSeat={(seatId) => setView({ kind: "seat", seatId })}
          onCard={handleCardAction}
          onCardPlay={handleCardPlay}
          onCardInspect={handleCardInspect}
          onCancelTargeting={casting.activeSource ? casting.cancel : undefined}
          onPile={(pile, seatId) => {
            const owner =
              seatId === snapshot.viewerSeatId
                ? "Your"
                : `${seatNames.get(seatId) ?? "Player"}’s`;
            const board = seatBoard(snapshot, seatId);
            if (pile === "graveyard") {
              openZoneCards(`${owner} graveyard`, board.graveyard);
              return;
            }
            // Universal folded-fan stack browser also supports Library (mixed face-down + revealed cards).
            const libraryZone = snapshot.zones.find(
              (zone) => zone.zoneType === "library" && zone.ownerSeatId === seatId,
            );
            const cards: StackBrowserCard[] = [];
            if (libraryZone && libraryZone.visibility !== "hidden") {
              for (const handle of libraryZone.objects) {
                const obj = objectByHandle.get(handle) ?? null;
                cards.push({
                  id: handle,
                  object: obj,
                  faceUp: obj?.identity.kind === "known",
                });
              }
            } else {
              for (let i = 0; i < board.libraryCount; i += 1) {
                cards.push({
                  id: `lib:${seatId}:${i}`,
                  object: null,
                  faceUp: false,
                });
              }
            }
            openStackBrowser(`${owner} library`, cards);
          }}
        />
        {viewingOtherSeat && !result && (
          <div className={overlay.returnSeatWrap}>
            <button
              type="button"
              className={overlay.returnSeatButton}
              onClick={() =>
                setView({ kind: "seat", seatId: snapshot.viewerSeatId })
              }
            >
              Return to your board
            </button>
          </div>
        )}
        {devEnabled && MatchDevDirector && (
          <Suspense fallback={null}>
            <MatchDevDirector
              devControls={source.devControls}
              devOptions={devOptions}
              setDevOptions={setDevOptions}
              preferences={preferences}
              onPreferenceChange={(patch) =>
                storePrefs({ ...preferences, ...patch })
              }
              rooms={roomCatalog.rooms}
              tableView={tableView}
              onTableViewChange={setView}
              viewerSeatId={snapshot.viewerSeatId}
              cosmeticsOverride={devCosmeticsOverride}
              onCosmeticsOverrideChange={setDevCosmeticsOverride}
              cameraCueOverride={devCameraCueOverride}
              onCameraCueOverrideChange={setDevCameraCueOverride}
              cameraTuning={devCameraTuning}
              onCameraTuningChange={setDevCameraTuning}
              sceneHandle={sceneHandleState}
              sceneMetrics={sceneMetrics}
              onPassAction={() => void source.sendAction({ kind: "pass" })}
              onTriggerVfx={triggerTabletopEffect}
            />
          </Suspense>
        )}
        {devEnabled && (effectiveFreeLook || showDevPerfHud) && (
          <div className={s.devOverlayBar} role="region" aria-label="Developer scene status">
            {effectiveFreeLook && (
              <button
                type="button"
                className={s.devPillButton}
                onClick={() =>
                  setDevOptions((current) => ({ ...current, freeLook: false }))
                }
              >
                <Lock size={13} aria-hidden="true" />
                Lock camera (F)
              </button>
            )}
            {showDevPerfHud && sceneMetrics && (
              <span className={s.devPill}>
                {sceneMetrics.fps} FPS · {sceneMetrics.cpuMs.toFixed(1)} ms ·{" "}
                {sceneMetrics.drawCalls} calls ·{" "}
                {Math.round(sceneMetrics.triangles / 1000)}k tris ·{" "}
                {sceneMetrics.roomId} ({sceneMetrics.quality.toUpperCase()})
              </span>
            )}
          </div>
        )}
        <CombatLines lines={declaring?.lines ?? []} follow={follow} />
        <CastPrompt prompt={casting.prompt} />
        <DamagePills
          pills={damage?.pills ?? casting.pills}
          // A spell's shares stand above their cards, as approved (DC-02).
          prefer={damage ? "under" : "over"}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        <MatchStack
          snapshot={snapshot}
          seatNames={seatNames}
          faceOf={artFor}
          selectedId={reading.selectedId}
          onSelect={reading.select}
          pending={null}
          targets={
            casting.stackTargets.size > 0
              ? { ids: casting.stackTargets, choose: casting.chooseStack }
              : null
          }
          locked={casting.ui !== null}
          aside={casting.sourceFace !== null}
          isViewerTurn={isViewerTurn}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        <CastSource
          view={casting.sourceFace}
          stackCount={stackPartition.side.length}
          frontStackCount={stackPartition.front.length}
          isViewerTurn={isViewerTurn}
          showCursorArrow={casting.showCursorArrow}
          lockedTargets={casting.lockedTargets}
          castOrigin={castOrigin}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        {result && (
          <GameEndBand
            open={bandShown}
            result={result}
            series={series}
            onView={() => setResultRaised(false)}
            onLeave={source.onLeave}
          />
        )}
        <TableChat
          open={chatOpen}
          messages={source.chat.messages}
          send={source.chat.send}
          watching={watching}
          draft={chatDraft}
          setDraft={setChatDraft}
          onSeen={seeChat}
          onClose={() => setChatOpen(false)}
        />
      </ImmersiveFrame>

      <ModeChoice choice={casting.modeChoice} />
      <MatchSettings
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        rooms={roomCatalog.rooms}
        onConcede={
          watching || result
            ? undefined
            : () => {
                setSettingsOpen(false);
                setConceding("asking");
              }
        }
      />
      <ConcedeConfirmation
        open={conceding !== "closed"}
        pending={conceding === "sending"}
        failed={conceding === "failed"}
        onCancel={() => {
          // Back to the settings it came from, with every choice kept.
          setConceding("closed");
          setSettingsOpen(true);
        }}
        onConfirm={() => {
          setConceding("sending");
          void source.sendAction({ kind: "concede" });
        }}
      />

      {/* Direct Up-In-Your-Face Card Inspection (right-click any card; left-click multi-ability permanents) */}
      <CardInspectOverlay
        object={inspected}
        artUrl={inspected ? artFor(inspected) : undefined}
        hasPriority={hasPriority}
        commandPending={source.commandPending}
        onActivateAbility={activateAbility}
        onClose={() => setInspectedHandle(null)}
      />

      {/* Universal Folded-Fan Stack Browser (S1-06 Rev 2) */}
      <FoldedStackBrowser
        open={pileView !== null}
        title={pileView?.title ?? "Zone"}
        cards={pileView?.cards ?? []}
        faceOf={artFor}
        onSelectCard={(obj) => {
          setPileView(null);
          setInspectedHandle(obj.handle);
        }}
        onClose={() => setPileView(null)}
      />

      {/* Leave / Concede confirmation */}
      <ConfirmationDialog
        open={leaveOpen}
        appearance="match"
        title="Leave match?"
        description="Conceding ends the current game for your seat."
        confirmLabel="Concede & leave"
        cancelLabel="Stay at table"
        onCancel={() => setLeaveOpen(false)}
        onConfirm={() => {
          setLeaveOpen(false);
          void source.sendAction({ kind: "concede" }).finally(source.onLeave);
        }}
      />

      {/* Between games there is no game to concede, only a match to leave. */}
      <ConfirmationDialog
        open={leavingMatch}
        appearance="match"
        title="Leave match?"
        description="The match is not over. The next game starts without you."
        confirmLabel="Leave match"
        cancelLabel="Stay at table"
        onCancel={() => setLeavingMatch(false)}
        onConfirm={() => {
          setLeavingMatch(false);
          source.onLeave();
        }}
      />

      <FeedbackMessages
        label="Match messages"
        presentation="toast"
        items={
          source.commandError
            ? [
                {
                  id: "cmd-error",
                  text: source.commandError,
                  onDismiss: source.dismissCommandError,
                },
              ]
            : []
        }
      />
    </>
  );
}

export function MatchPage({ source }: { source: MatchSource }): ReactElement {
  if (source.status === "loading") {
    return (
      <section className={s.emptyShell} aria-label="Loading match">
        <LoadingState label="Connecting to table…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  if (source.status === "idle") {
    return (
      <section className={s.emptyShell} aria-label="No active match">
        <EmptyState
          title="No active match"
          description="Start a game from Open Play, Collection, or League."
        />
      </section>
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.emptyShell} aria-label="Match unavailable">
        <EmptyState
          title="Match unavailable"
          description="Sign in to join or resume a match."
        />
      </section>
    );
  }
  return <LiveMatch source={source} />;
}
