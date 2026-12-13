import { visiblePrint } from "../../match/match-prints";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  Comments,
  Lock,
  Settings,
  Swords,
} from "@spellwake/ui/icons";
import { useNavigate } from "react-router-dom";
import { useAtom, useAtomValue, useSetAtom } from "jotai";
import {
  parseHarnessScreenshotRequest,
  registerWindowSceneHarness,
  type CameraEventCue,
  type LiveMatchSceneHandle,
  type SceneHarnessBridge,
  type SceneMetrics,
} from "@spellwake/game-scene";
import type {
  PlayerDecision,
  PlayerObject,
  PlayerTarget,
} from "@spellwake/application-contracts";
import {
  ActionButton,
  ConfirmationDialog,
  designPixels,
  EmptyState,
  NotificationDot,
  useAllowsControlMotion,
  TextField,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import type { MatchSource, ReadyMatch } from "../../match/match-sources";
import {
  DOCK_MARGIN,
  handShownHeight,
  type TableView,
} from "../../match/table-model";
import type { CastOrigin } from "../../match/stack-layout";
import { CombatLines, useCombat, type CombatUi } from "./combat";
import {
  CastPrompt,
  CastSource,
  ModeChoice,
  useCasting,
} from "./casting";
import { DamagePills, DamageSources, useDamage } from "./damage";
import { MatchStack, useStackReading } from "./stack";
import { ManaFlight } from "./ManaFlight";
import { currentObject, sameStackPrefix } from "../../match/automatic-payment";
import { evaluateConnectionHeartbeat } from "../../match/connection-heartbeat";
import {
  applyPriorityShortcut,
  createInitialPriorityState,
  isEditableTarget,
  resetYieldsOnNewTurn,
  resolveControlChordCommand,
  resolvePriorityShortcut,
  shouldAutoPassPriority,
  togglePhaseStop,
  type PriorityShortcutState,
} from "../../match/priority-shortcuts";
import { matchControlsAtom, readMatchControls } from "../../match/controls";
import { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import { useMatchGamepad } from "../../match/use-match-gamepad";
import { ConcedeConfirmation, MatchSettings, TableChat } from "./TablePanels";
import {
  devSceneOptionsAtom,
  hasUnseen,
  isDeveloperToolsEnabled,
  matchPreferences,
} from "../../match/table-panels";
import { RequiredRoom, type TableRoom } from "./RequiredRoom";
import { BUILT_ANSWERS, DecisionAnswer } from "./DecisionAnswers";
import { DecisionOptions } from "./DecisionOptions";
import { DecisionStage } from "./DecisionStage";
import { parseRulesInteger } from "../../match/decision-drafts";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { MatchTable } from "./MatchTable";
import { PermanentActions, colorChoices, fixedColors, useAbilityTarget } from "./PermanentActions";
import { TurnPhaseRail } from "./TurnPhaseRail";
import { GameEndBand, GameEndPanel } from "./GameEnd";
import {
  buildCastFaceDownAction,
  buildDiscardSpecialAction,
  buildForetellAction,
  buildPlayLandAction,
  buildPlotAction,
  buildSuspendAction,
  buildTurnFaceUpAction,
  castPlayLabel,
  classifyAbility,
  detectSpecialActions,
  emblemLabel,
  inspectionAbilities,
  requiresSourceTap,
  singleBattlefieldAbility,
  isActivatableEmblem,
  isLandObject,
  canPlayNow,
  priorityWaitLabel,
  resolveObjectZoneType,
  type SpecialActionItem,
} from "../../match/action-wiring";
import { ActionSheet, type ActionSheetRequest } from "./ActionSheet";
import { CardInspectOverlay } from "./CardInspectOverlay";
import {
  FoldedStackBrowser,
  type StackBrowserCard,
} from "./FoldedStackBrowser";
import { browsePile, groupPile, type BrowsedPile } from "../../match/browsed-pile";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { MatchSeatBar } from "./MatchSeatBar";
import * as overlay from "./card-overlays.css";
import * as hud from "./match-hud.css";
import * as s from "./match.css";

import { OpeningHand } from "./OpeningHand";
import { OpeningTable } from "./OpeningRoll";
import type { TableRenderer } from "./use-table-renderer";
import { useTableOpening } from "../../match/table-lineup";

const ICON = designPixels(22);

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
  if (target.kind === "seat") return seatNames.get(target.seatId) ?? "";
  if (target.kind === "object") {
    const obj = objects.get(target.handle);
    return obj ? objectName(obj) : target.handle;
  }
  return `Stack ${target.handle}`;
}

function DecisionPanel({
  decision,
  subjectFace,
  faceOf,
  search,
  onMark,
  objects,
  seatNames,
  pool,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  subjectFace: string | undefined;
  faceOf: (obj: PlayerObject) => string | undefined;
  search: ReadyMatch["searchChoices"];
  onMark: (handle: string | null) => void;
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
  const [chosenNumber, setChosenNumber] = useState<string>(() =>
    decision.domain.kind === "number" ? decision.domain.minimum : "0",
  );

  const d = decision.domain;

  if (BUILT_ANSWERS.has(d.kind))
    return (
      <DecisionAnswer
        decision={decision}
        faceOf={(handle) => {
          const object = objects.get(handle);
          return object?.identity.kind === "known"
            ? { name: objectName(object), src: faceOf(object) } : null;
        }}
        pool={pool}
        nameOf={(handle) => {
          const object = objects.get(handle);
          return object ? objectName(object) : "";
        }}
        labelOf={(target) => targetLabel(target, objects, seatNames)}
        seatNameOf={(seatId) => seatNames.get(seatId) ?? ""}
        pending={pending}
        onChoose={onChoose}
      />
    );

  if (d.kind === "options") {
    if (decision.kind === "modes" && !d.query) {
      return (
        <DecisionStage
          title="Choose one"
          face={decision.subjectLabel ? { name: decision.subjectLabel, src: subjectFace } : null}
          choices={d.options.map(({ handle, label }) => ({ id: handle, label }))}
          pending={pending}
          onChoose={(option) => onChoose({ kind: "option", option })}
        />
      );
    }
    return <DecisionOptions decision={decision} domain={d} search={search} pending={pending} onChoose={onChoose} />;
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
    const countLabel = `${min === max ? min : `${min}–${max}`} ${max === 1 ? "card" : "cards"}`;
    const instructions: Partial<Record<PlayerDecision["kind"], string>> = {
      bottom: `Put ${countLabel} on the bottom of your library`,
      discard: `Discard ${countLabel}`,
      "entry-reveal": "Choose a card to reveal",
      "return-commanders": "Return commanders to the command zone",
      "trigger-target": `Choose ${countLabel} to target`,
    };
    const valid =
      selectedHandles.length >= min && selectedHandles.length <= max;
    return (
      <div className={s.decisionCard} role="region" aria-label="Choose cards">
        <p className={s.decisionTitle}>
          {d.priorVotes ? "Cast your vote" : instructions[decision.kind] ?? `Choose ${countLabel}`}
          {decision.subjectLabel && ` · ${decision.subjectLabel}`}
        </p>
        {[...(d.priorVotes ?? []), ...(d.priorChoices ?? [])].map(({ seatId, object }, index) => {
          const obj = objects.get(object);
          return (
            <span key={index} className={s.decisionLabel} style={{ flex: "none" }}>
              {seatNames.get(seatId) ?? "Player"} {index < (d.priorVotes?.length ?? 0) ? "voted for" : "chose"} {obj ? objectName(obj) : "a card"}
            </span>
          );
        })}
        <div className={s.decisionRow}>
          {d.objects.map((handle) => {
            const obj = objects.get(handle);
            const active = selectedHandles.includes(handle);
            return (
              <ActionButton
                key={handle}
                aria-pressed={active}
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

  if (d.kind === "number") {
    const parsed = parseRulesInteger(chosenNumber);
    const minBig = BigInt(d.minimum);
    const maxBig = BigInt(d.maximum);
    const min = Number(d.minimum);
    const max = Number(d.maximum);
    const valid = parsed !== null && parsed >= minBig && parsed <= maxBig;
    return (
      <div className={s.decisionCard} role="region" aria-label="Choose number">
        <p className={s.decisionTitle}>
          {d.manaSplit
            ? `Choose ${d.manaSplit[0]} / ${d.manaSplit[1]} split (${d.minimum} to ${d.maximum})`
            : `Choose a number (${d.minimum} to ${d.maximum})`}
        </p>
        <div className={s.decisionRow}>
          <TextField
            label="Chosen number"
            hideLabel
            type="number"
            treatment="compact-form"
            min={Number.isSafeInteger(min) ? min : undefined}
            max={Number.isSafeInteger(max) ? max : undefined}
            value={chosenNumber}
            onValueChange={setChosenNumber}
            style={{ width: 96 }}
          />
          <ActionButton
            disabled={pending || !valid}
            onClick={() =>
              parsed !== null &&
              onChoose({ kind: "number", value: parsed.toString() })
            }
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
          {first.objects.map((handle, index) => {
            const obj = objects.get(handle);
            const selected = selectedHandles[0] === handle;
            const details = [
              obj?.tapped ? "Tapped" : "Untapped",
              ...(obj?.counters.map(c => `${c.count} ${c.name}`) ?? []),
              obj && obj.damageMarked !== "0" && `${obj.damageMarked} damage`,
            ].filter(Boolean).join(" · ");
            return (
              <ActionButton
                key={handle}
                disabled={pending}
                aria-pressed={selected}
                onFocus={() => onMark(handle)}
                onBlur={() => onMark(selectedHandles[0] ?? null)}
                onMouseEnter={() => onMark(handle)}
                onMouseLeave={() => onMark(selectedHandles[0] ?? null)}
                onClick={() => {
                  setSelectedHandles([handle]);
                  onMark(handle);
                }}
              >
                {index + 1}. {obj ? objectName(obj) : "Permanent"} · {details}
              </ActionButton>
            );
          })}
          <ActionButton
            emphasis="primary"
            disabled={pending || !selectedHandles[0]}
            onClick={() => selectedHandles[0] && onChoose({
              kind: "legend", conflict: first.conflict, keep: selectedHandles[0],
            })}
          >
            Keep selected
          </ActionButton>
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
 * Measure the turn controls so the hand sits above a bottom dock or
 * beside a side rail. The fan and the board share the same clear area.
 */
export function useLowerDock() {
  const [dock, setDock] = useState({
    clearBottom: 0,
    handRightInset: 0,
  });
  const measure = useCallback(() => {
    const panel = document.querySelector('[data-frame="hud-side"]');
    const stage = { width: window.innerWidth, height: window.innerHeight };
    const box = panel?.getBoundingClientRect();
    const top = box?.top ?? 0;
    // Docked along the lower edge, the panel spans the stage; beside the
    // table it is a narrow column. Its width does not change with what it
    // holds or with the tray, so this answer cannot flip as either grows.
    const docked = !!box && box.height > 0 && box.width > stage.width * 0.6;
    const next = docked
      ? {
          clearBottom: stage.height - top + DOCK_MARGIN,
          handRightInset: 0,
        }
      : {
          clearBottom: 0,
          // Keep even partner commanders and long hands clear of the real action rail.
          handRightInset:
            box &&
            box.height > 0 &&
            box.bottom > stage.height - handShownHeight(stage)
              ? Math.max(0, stage.width - box.left + DOCK_MARGIN)
              : 0,
        };
    setDock((current) =>
      Math.abs(current.clearBottom - next.clearBottom) < 1 &&
      Math.abs(current.handRightInset - next.handRightInset) < 1
        ? current
        : next,
    );
  }, []);
  useLayoutEffect(measure, [measure]);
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
  // Hand cards render on the stage, leaving the frame's bottom tray empty.
  return { ...dock, trayHeight: 0 };
}

function LiveMatch({ source, room, prepared, onBoardReady, arrived = true }: {
  source: ReadyMatch;
  room: TableRoom;
  prepared?: TableRenderer;
  onBoardReady?: (ready: boolean) => void;
  arrived?: boolean;
}): ReactElement {
  const dock = useLowerDock();
  const { snapshot, seatNames, seatBadges, prints } = source;
  // Once the game is over nothing more is asked or offered at this table.
  const result = source.result ?? null;
  const series = (result && source.series) ?? null;
  // Between the games of a match there is still a match to walk away from.
  const matchGoesOn = series !== null && series.next.kind !== "over";
  // The band lifts so the finished table can be seen.
  const [resultRaised, setResultRaised] = useState(true);

  // A fresh game can show the whole pod until the player selects a seat or
  // establishes their own board. Clearing the board never resets the camera.
  // Holding a camera key restores the exact previous view on release. An
  // explicit visit to our own seat, by contrast, requests the close-up.
  const [entryView] = useState<TableView>({
    kind: "seat",
    seatId: snapshot.viewerSeatId,
  });
  const [view, setView] = useState<TableView>(entryView);
  // A seat that has left the game cannot stay the camera's subject.
  const viewedSeat =
    view.kind === "seat" &&
    snapshot.players.some((player) => player.seatId === view.seatId)
      ? view.seatId
      : null;
  const [previewView, setPreviewView] = useState<TableView | null>(null);
  const [pendingLand, setPendingLand] = useState<{
    handle: string;
    release: { x: number; y: number } | null;
  } | null>(null);
  const [pendingTappedHandles, setPendingTappedHandles] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const [pendingPass, setPendingPass] = useState(false);
  // Only yield to the stack the player saw. A new response or a decision stops it.
  const [resolveQueue, setResolveQueue] = useState<ReadyMatch["snapshot"] | null>(null);

  // Clear optimistic states the instant a fresh authoritative snapshot arrives.
  useEffect(() => {
    setPendingTappedHandles((prev) => (prev.size > 0 ? new Set() : prev));
    setPendingPass(false);
  }, [snapshot]);

  const tableSnapshot = useMemo(() => {
    if (pendingTappedHandles.size === 0) return snapshot;
    return {
      ...snapshot,
      visibleObjects: snapshot.visibleObjects.map((obj) =>
        pendingTappedHandles.has(obj.handle) && !obj.tapped
          ? { ...obj, tapped: true }
          : obj,
      ),
    };
  }, [snapshot, pendingTappedHandles]);
  const [landing, setLanding] = useState<string | null>(null);
  const tableView: TableView =
    previewView ??
    (view.kind === "overview" || viewedSeat
      ? view
      : { kind: "seat", seatId: snapshot.viewerSeatId });

  const [inspection, setInspection] = useState<{handle: string; rect?: DOMRect | undefined} | null>(null);
  const [activation, setActivation] = useState<{ handle: string; rect: DOMRect; revision: string; focusedAbility?: string } | null>(null);
  const [manaStart, setManaOrigin] = useState<{ handle: string; rect: DOMRect; view: typeof snapshot } | null>(null);
  const manaOrigin = useMemo(() => {
    if (!manaStart) return null;
    const card = currentObject(manaStart.view, snapshot, manaStart.handle);
    return { handle: card?.handle ?? manaStart.handle, rect: manaStart.rect };
  }, [manaStart, snapshot]);
  const [activationPayment, setActivationPayment] = useState<{source: string; paySources: readonly string[]} | null>(null);
  const [releaseHeld, setReleaseHeld] = useState<(() => void) | null>(null);
  const holdingChanged = useCallback((cancel: (() => void) | null) => setReleaseHeld(() => cancel), []);
  const inspectedHandle = inspection?.handle ?? null;
  const handleCardInspect = (obj: PlayerObject, rect?: DOMRect) => {
    setInspection({handle: obj.handle, rect});
  };
  const [actionSheet, setActionSheet] = useState<ActionSheetRequest | null>(
    null,
  );
  const [pile, setPile] = useState<BrowsedPile | null>(null);
  const openPile = (next: BrowsedPile) => {
    setChatOpen(false);
    setPile(next);
  };
  // Static groups belong to one projection. Ordinary zone views stay live.
  useEffect(() => {
    setPile((current) => (current && "cards" in current ? null : current));
  }, [snapshot.throughEventSequence]);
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
  const storePrefs = useSetAtom(matchPreferences);
  const { preferences, request: roomRequest, catalog: roomCatalog } = room;
  const availableRooms = useMemo(
    () => roomCatalog.rooms.filter((entry) => entry.maxSeats >= snapshot.players.length),
    [roomCatalog, snapshot.players.length],
  );
  const storedControls = useAtomValue(matchControlsAtom);
  const matchControls = useMemo(
    () => readMatchControls(storedControls),
    [storedControls],
  );
  const [devOptions, setDevOptions] = useAtom(devSceneOptionsAtom);
  const devEnabled = import.meta.env.DEV && isDeveloperToolsEnabled();
  const sceneHandleRef = useRef<LiveMatchSceneHandle | null>(null);
  const [sceneMetrics, setSceneMetrics] = useState<SceneMetrics | null>(null);
  const [loaded, setTableReady] = useState(false);
  const tableReady = loaded && arrived;
  const [deal, setDeal] = useState<{ back: string | undefined }>();
  const motion = useAllowsControlMotion();
  const [viewerLoadProgress, setViewerLoadProgress] = useState(0.14);
  useEffect(() => {
    setViewerLoadProgress(0.14);
  }, [roomRequest.manifestUrl]);
  const handleLoadProgress = useCallback((fraction: number) => {
    setViewerLoadProgress((curr) =>
      Math.max(curr, 0.16 + Math.min(1, Math.max(0, fraction)) * 0.78),
    );
  }, []);
  const handleSceneHandle = useCallback((handle: LiveMatchSceneHandle | null) => {
    sceneHandleRef.current = handle;
  }, []);


  const effectiveFreeLook = devEnabled && devOptions.freeLook;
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

  const openingFrame =
    view === entryView &&
    snapshot.players.length > 2 &&
    Number(snapshot.turn?.number ?? 0) <= snapshot.players.length &&
    !objectsIn(zoneByType.battlefield).some(
      (card) => (card.controllerSeatId ?? card.ownerSeatId) === snapshot.viewerSeatId,
    );
  useEffect(() => {
    if (!openingFrame && view === entryView) {
      setView({ kind: "seat", seatId: snapshot.viewerSeatId });
    }
  }, [entryView, openingFrame, view, snapshot.viewerSeatId]);

  const exileObjects = objectsIn(zoneByType.exile).filter(
    (card) => !snapshot.players.some((player) => player.seatId === card.ownerSeatId),
  );

  const viewerPlayer = snapshot.players.find(
    (p) => p.seatId === snapshot.viewerSeatId,
  );

  // Out of the game, a player stays at the table and watches.
  const watching = viewerPlayer?.eliminated ?? false;
  const { commandPending, commandError, dismissCommandError } = source;
  useToastFeedback(
    commandError
      ? [
          {
            id: "match-cmd-error",
            text: commandError,
            tone: "error",
            onDismiss: dismissCommandError,
          },
        ]
      : [],
  );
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
          const name = seatNames.get(player.seatId) ?? "";
          const outTag =
            player.seatId === snapshot.viewerSeatId ? "Conceded" : "Out";
          return [
            player.seatId,
            player.eliminated ? (name ? `${name} · ${outTag}` : outTag) : name,
          ] as const;
        }),
      ),
    [snapshot.players, snapshot.viewerSeatId, seatNames],
  );

  const hasPriority =
    !watching &&
    !result &&
    (snapshot.turn?.prioritySeatIds.includes(snapshot.viewerSeatId) ?? false);

  const activeDecision = result
    ? undefined
    : snapshot.decisions.find((d) =>
        d.respondingSeatIds.includes(snapshot.viewerSeatId),
      );
  const [decisionMark, setDecisionMark] = useState<{ id: string; handle: string } | null>(null);
  const marked = decisionMark && decisionMark.id === activeDecision?.decision ? decisionMark.handle : null;
  const resolvingStack = !!resolveQueue && !activeDecision && !commandError &&
    !priorityShortcuts.fullControl && !priorityShortcuts.holdFullControlOnce &&
    sameStackPrefix(resolveQueue, snapshot);
  useEffect(() => {
    if (!resolvingStack) setResolveQueue(null);
    else setResolveQueue(snapshot);
  }, [resolvingStack, snapshot]);

  const openingHand = activeDecision && (
    (activeDecision.kind === "mulligan" && activeDecision.domain.kind === "options") ||
    (activeDecision.kind === "bottom" && activeDecision.domain.kind === "objects")
  ) ? activeDecision : null;
  // The game deals to everyone before soliciting keeps in turn order.
  // A later seat can inspect those same cards while waiting for its offer.
  const [awaitingOffer, setAwaitingOffer] = useState(!!prepared);
  useEffect(() => {
    if (activeDecision || snapshot.turn || result) setAwaitingOffer(false);
  }, [activeDecision, snapshot.turn, result]);
  const previewHand = awaitingOffer && !activeDecision && !snapshot.turn && !result &&
    objectsIn(zoneByType.viewerHand).length > 0;
  const hasOpeningHand = Boolean(openingHand || previewHand);
  const presentingHand = hasOpeningHand && tableView.kind === "seat" && tableView.seatId === snapshot.viewerSeatId;
  // Capture the equipped back once while the dice are still on the table.
  // The deal begins only after the camera has reached the library.
  useEffect(() => {
    if (!prepared || arrived || !loaded) return;
    if (motion && !preferences.spikeFastMode && hasOpeningHand && !deal) {
      let cancelled = false;
      void prepared.scene.openingBack(snapshot.viewerSeatId).then((back) => {
        if (!cancelled) setDeal({ back });
      });
      return () => { cancelled = true; };
    }
    onBoardReady?.(true);
    return undefined;
  }, [prepared, arrived, loaded, onBoardReady, motion, preferences.spikeFastMode, hasOpeningHand, deal, snapshot.viewerSeatId]);
  const combat = useCombat(activeDecision ?? null, source);
  const attacks = useMemo(() => new Set((combat.ui?.lines ?? combat.confirmed)
    .filter((line) => line.tone === "copper" && (line.directional || !combat.ui))
    .map((line) => line.from.slice(5))), [combat.ui, combat.confirmed]);
  const lastStep = useRef(snapshot.turn?.step);
  useLayoutEffect(() => {
    const prior = lastStep.current;
    lastStep.current = snapshot.turn?.step;
    if (snapshot.turn?.step !== "combat-damage" || prior === "combat-damage") return;
    const scene = sceneHandleRef.current;
    if (!scene) return;
    for (const line of combat.confirmed) {
      if (line.tone !== "gold" || !line.to.startsWith("card:")) continue;
      const from = scene.getCardWorldPosition(line.to.slice(5));
      const to = scene.getCardWorldPosition(line.from.slice(5));
      if (from && to) scene.triggerEffect({ kind: "combat-strike", from, to });
    }
  }, [combat.confirmed, snapshot.turn?.step]);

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
        visiblePrint(prints, obj)?.url ??
        source.faceByName?.get(obj.identity.characteristics.name));

  const damage = useDamage(activeDecision ?? null, source, (handle) => {
    const object = objectByHandle.get(handle);
    return {
      name: object ? objectName(object) : "",
      face: object ? artFor(object) : undefined,
    };
  });
  const castCancelBlocked =
    inspectedHandle !== null ||
    actionSheet !== null ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    pile !== null;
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
        ? (seatNames.get(target.seatId) ?? "")
        : target.kind === "object"
          ? ((object) => (object ? objectName(object) : ""))(
              objectByHandle.get(target.handle),
            )
          : "Spell",
    castCancelBlocked,
  );
  // What is being declared, assigned or cast on the table, if anything.
  const abilityTarget = useAbilityTarget(source, castCancelBlocked);
  const declaring: CombatUi | null = combat.ui ?? damage ?? casting.ui ?? abilityTarget.ui;
  const reading = useStackReading(snapshot);
  const follow = `${tableView.kind === "seat" ? tableView.seatId : "table"}:${snapshot.throughEventSequence}:${dock.clearBottom}`;

  const pileView = pile
    ? browsePile(snapshot, pile, seatNames, casting.playable)
    : null;
  const pileAppearance =
    pile && "zone" in pile
      ? source.seatAppearances?.get(pile.seatId)
      : undefined;
  const inspected = inspectedHandle
    ? (objectByHandle.get(inspectedHandle) ?? null)
    : null;
  useEffect(() => {
    if (inspectedHandle && !inspected) setInspection(null);
  }, [inspectedHandle, inspected]);
  const inspectedZoneType = inspected
    ? resolveObjectZoneType(snapshot, inspected)
    : null;
  const canStartAction =
    hasPriority &&
    !activeDecision &&
    !source.chooseOpening &&
    !declaring &&
    !casting.activeSource;
  const activationSource = canStartAction && !castCancelBlocked && activation?.revision === snapshot.throughEventSequence
    ? objectByHandle.get(activation.handle) : undefined;
  const activationOptions = activationSource
    ? inspectionAbilities(activationSource, "battlefield", snapshot.viewerSeatId) : [];
  const manaChoices = manaOrigin ? colorChoices(activeDecision) : null;
  useEffect(() => {
    if (!activationSource && activation) setActivation(null);
    if (!source.commandPending && !manaChoices) setManaOrigin(null);
  }, [activationSource, activation, source.commandPending, manaChoices]);
  const playableNow = (object: PlayerObject) =>
    canStartAction &&
    !activationSource &&
    !source.commandPending &&
    canPlayNow(object, snapshot, casting.playable);
  const inspectedCanCastOrPlay = !!inspected && playableNow(inspected);
  const inspectedSpecialActions = inspected
    ? detectSpecialActions(inspected, inspectedZoneType, snapshot.viewerSeatId)
    : [];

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
  const effectiveCameraCue: CameraEventCue = derivedCameraCue;

  const activateAbility = (
    obj: PlayerObject,
    ab: PlayerObject["abilities"][number],
  ) => {
    const mode = classifyAbility(obj, ab);
    switch (mode.kind) {
      case "non-activatable":
        return;
      case "direct": {
        // The next snapshot may rotate handles. Capture the source now,
        // optimistically rotate mana permanents tapped on frame 0, and roll back
        // automatically if the server rejects.
        const isMana = ab.kind === "mana";
        if (ab.activation) setActivationPayment({ source: obj.handle, paySources: ab.activation.paySources ?? [] });
        const tapSource = isMana && !obj.tapped && requiresSourceTap(obj, ab);
        if (tapSource) {
          setPendingTappedHandles((prev) => {
            const next = new Set(prev);
            next.add(obj.handle);
            return next;
          });
        }
        void source
          .sendAction(mode.action)
          .finally(() => {
            if (ab.activation) setActivationPayment(null);
            if (!tapSource) return;
            setPendingTappedHandles((prev) => {
              if (!prev.has(obj.handle)) return prev;
              const next = new Set(prev);
              next.delete(obj.handle);
              return next;
            });
          });
        return;
      }
      case "target":
        if (ab.activation?.targets?.length && !mode.multi &&
            ab.activation.targets.every((target) => target.kind !== "object" ||
              snapshot.zones.some((zone) => zone.zoneType === "battlefield" &&
                zone.visibility !== "hidden" && zone.objects.includes(target.handle)))) {
          abilityTarget.start(obj, ab, activation
            ? () => setActivation({ ...activation, focusedAbility: ab.handle })
            : undefined);
          return;
        }
        setActionSheet({
          kind: "target",
          object: obj,
          ability: ab,
          multi: Boolean(mode.multi),
        });
        return;
      case "untargeted-x":
        setActionSheet({ kind: "untargeted-x", object: obj, ability: ab });
        return;
      case "cycle-x":
        setActionSheet({ kind: "cycle-x", object: obj, ability: ab });
        return;
      case "loyalty-x":
        setActionSheet({ kind: "loyalty-x", object: obj, ability: ab });
        return;
      case "creatures":
        setActionSheet({
          kind: "creatures",
          object: obj,
          ability: ab,
          actionLabel: mode.label,
        });
        return;
      case "cost-objects":
        setActionSheet({
          kind: "cost-objects",
          object: obj,
          ability: ab,
          needsTarget: mode.needsTarget,
        });
        return;
      case "ninjutsu":
        setActionSheet({ kind: "ninjutsu", object: obj, ability: ab });
        return;
    }
  };

  const handleSpecialAction = (
    obj: PlayerObject,
    item: SpecialActionItem,
  ) => {
    if (!hasPriority || source.commandPending || declaring || activeDecision) {
      return;
    }
    switch (item.kind) {
      case "turn-face-up":
        void source.sendAction(
          buildTurnFaceUpAction(obj.handle, item.abilityIndex),
        );
        return;
      case "cast-face-down":
        void source.sendAction(
          buildCastFaceDownAction(obj.handle, item.appearance),
        );
        return;
      case "foretell":
        void source.sendAction(buildForetellAction(obj.handle));
        return;
      case "plot":
        void source.sendAction(buildPlotAction(obj.handle));
        return;
      case "suspend":
        void source.sendAction(buildSuspendAction(obj.handle));
        return;
      case "discard-special-action":
        void source.sendAction(buildDiscardSpecialAction(obj.handle));
        return;
      case "play-land-with-entry-color":
        setActionSheet({ kind: "land-entry-color", object: obj });
        return;
      case "play-land-with-entry-reveal":
        setActionSheet({ kind: "land-entry-reveal", object: obj });
        return;
    }
  };

  const castOrPlayObject = (
    obj: PlayerObject,
    releasePos: CastOrigin | null,
  ) => {
    if (!playableNow(obj)) return;
    if (casting.playable.has(obj.handle)) {
      setCastOrigin(releasePos);
      casting.begin(obj.handle);
      return;
    }
    const zoneType = resolveObjectZoneType(snapshot, obj);
    if (isLandObject(obj) || snapshot.landPlayOffers?.includes(obj.handle)) {
      const special = detectSpecialActions(obj, zoneType, snapshot.viewerSeatId);
      const entryColor = special.find(
        (item) => item.kind === "play-land-with-entry-color",
      );
      if (entryColor) {
        setActionSheet({ kind: "land-entry-color", object: obj });
        return;
      }
      const entryReveal = special.find(
        (item) => item.kind === "play-land-with-entry-reveal",
      );
      if (entryReveal) {
        setActionSheet({ kind: "land-entry-reveal", object: obj });
        return;
      }
      if (source.commandPending) return;
      setPendingLand({ handle: obj.handle, release: releasePos });
      void source.sendAction(buildPlayLandAction(obj.handle)).finally(() => setPendingLand(null));
    }
  };

  const handleActivatePermanent = (obj: PlayerObject, rect: DOMRect): boolean => {
    if (
      !canStartAction || source.commandPending || modalBlockingShortcuts ||
      effectiveFreeLook || previewView || pendingTappedHandles.has(obj.handle)
    ) return false;
    if (obj.faceUpOptions?.length || obj.identity.kind !== "known") return false;
    const ability = singleBattlefieldAbility(obj, snapshot);
    if (ability?.kind === "mana") {
      setManaOrigin({ handle: obj.handle, rect, view: snapshot });
      activateAbility(obj, ability);
      return true;
    }
    if (!inspectionAbilities(obj, "battlefield", snapshot.viewerSeatId).length) return false;
    setActivation({ handle: obj.handle, rect, revision: snapshot.throughEventSequence });
    return true;
  };

  // Combat and spell targeting own the click before inspection.
  const handleCardAction = (
    obj: PlayerObject,
    _zoneKind: "hand" | "battlefield" | "command" | "exile",
    rect: DOMRect,
  ) => {
    if (declaring?.onCard(obj) || abilityTarget.ui) return;
    handleCardInspect(obj, rect);
  };

  // Dragging a card out of hand onto the table casts/plays it immediately,
  // gliding smoothly from the exact drop point into center stage.
  const [castOrigin, setCastOrigin] = useState<CastOrigin | null>(
    null,
  );
  const handleCardPlay = (
    obj: PlayerObject,
    releasePos?: CastOrigin,
  ) => {
    castOrPlayObject(obj, releasePos ?? null);
  };

  useEffect(() => {
    if (!casting.activeSource) setCastOrigin(null);
  }, [casting.activeSource]);


  const handleLeaveTable = () => {
    if (matchGoesOn) setLeavingMatch(true);
    else if (watching || result) source.onLeave();
    else setLeaveOpen(true);
  };

  const viewingOtherSeat =
    tableView.kind === "seat" && tableView.seatId !== snapshot.viewerSeatId;

  const openZoneCards = (title: string, objects: readonly PlayerObject[]) => {
    openPile(groupPile(title, objects));
  };

  // The dot clears only once the newest message has been on screen.
  const unreadChat = !chatOpen && hasUnseen(source.chat.messages, chatSeen);

  // MTGO-grade priority shortcuts (Space/Enter, F6, Shift+F6, Ctrl, Shift+Ctrl, Esc).
  const modalBlockingShortcuts =
    !tableReady ||
    !!activationSource ||
    !!releaseHeld ||
    !!manaChoices ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    Boolean(pileView) ||
    Boolean(inspectedHandle) ||
    Boolean(actionSheet) ||
    Boolean(casting.modeChoice) ||
    Boolean(source.chooseOpening) ||
    Boolean(result);

  const handlePassPriority = useCallback(() => {
    if (
      !hasPriority ||
      source.commandPending ||
      passInFlightRef.current ||
      declaring ||
      activeDecision ||
      casting.dividing ||
      source.chooseOpening
    ) {
      return;
    }
    lastAutoPassedSeqRef.current = snapshot.throughEventSequence;
    passInFlightRef.current = true;
    setPendingPass(true);
    setPriorityShortcuts((current) =>
      applyPriorityShortcut(current, { kind: "pass_or_resolve" }),
    );
    void source.sendAction({ kind: "pass" }).finally(() => {
      passInFlightRef.current = false;
      setPendingPass(false);
    });
  }, [
    hasPriority,
    source,
    declaring,
    activeDecision,
    casting.dividing,
    snapshot.throughEventSequence,
  ]);

  useEffect(() => {
    if (!tableReady || watching) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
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
      }

      const command = resolvePriorityShortcut(event, {
        modalOpen: modalBlockingShortcuts,
        controls: matchControls,
      });
      if (!command) return;
      if (command.kind === "cancel_yields") setResolveQueue(null);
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
          !casting.dividing &&
          !source.chooseOpening
        ) {
          event.preventDefault();
          handlePassPriority();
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
      const command = resolveControlChordCommand(matchControls, chord.shiftSeen);
      if (!command) return;
      setPriorityShortcuts((current) => applyPriorityShortcut(current, command));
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
    tableReady,
    modalBlockingShortcuts,
    matchControls,
    chatOpen,
    hasPriority,
    source,
    declaring,
    activeDecision,
    casting.dividing,
    handlePassPriority,
  ]);

  const camera = useTableCameraHotkeys({
    seats: snapshot.players,
    viewerSeatId: snapshot.viewerSeatId,
    currentView: tableView,
    onChangeView: setView,
    disabled:
      modalBlockingShortcuts || chatOpen || effectiveFreeLook || !!previewView,
  });

  useMatchGamepad({
    viewerSeatId: snapshot.viewerSeatId,
    disabled: !tableReady || watching || chatOpen,
    modalOpen: modalBlockingShortcuts,
    targetingActive: casting.prompt !== null || declaring !== null,
    onCancelTargeting: casting.activeSource ? casting.cancel : undefined,
    onInspectCard: (handle) => {
      if (objectByHandle.has(handle)) {
        setInspection({handle});
      }
    },
    onPriorityCommand: (command) => {
      if (command.kind === "cancel_yields") setResolveQueue(null);
      if (command.kind === "pass_or_resolve") {
        if (
          hasPriority &&
          !source.commandPending &&
          !passInFlightRef.current &&
          !declaring &&
          !activeDecision &&
          !casting.dividing &&
          !source.chooseOpening
        ) {
          handlePassPriority();
        }
        return;
      }
      setPriorityShortcuts((current) => applyPriorityShortcut(current, command));
    },
    onToggleSettings: () => setSettingsOpen((current) => !current),
    onCloseOverlay: () => {
      if (conceding === "asking") {
        setConceding("closed");
      } else if (settingsOpen) {
        setSettingsOpen(false);
      } else if (leaveOpen) {
        setLeaveOpen(false);
      } else if (leavingMatch) {
        setLeavingMatch(false);
      } else if (actionSheet) {
        setActionSheet(null);
      } else if (inspectedHandle) {
        setInspection(null);
      } else if (pile) {
        setPile(null);
      } else if (chatOpen) {
        setChatOpen(false);
      }
    },
  });

  // Execute auto-pass once per accepted event sequence when yielding priority.
  useEffect(() => {
    if (devEnabled && settingsOpen) return;
    if (!tableReady || watching || result || source.commandPending || passInFlightRef.current) {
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
        Boolean(activationSource) ||
        Boolean(releaseHeld) ||
        Boolean(casting.dividing) ||
        Boolean(casting.modeChoice) ||
        Boolean(source.chooseOpening),
      currentPhaseKey: snapshot.turn?.phase ?? null,
      currentStepKey: snapshot.turn?.step ?? null,
    });
    if (
      (autoPass || (resolvingStack && hasPriority && !declaring && !modalBlockingShortcuts &&
        !casting.activeSource && !source.chooseOpening)) &&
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
    tableReady,
    result,
    source,
    devEnabled,
    settingsOpen,
    snapshot.stack,
    snapshot.viewerSeatId,
    snapshot.throughEventSequence,
    snapshot.turn?.phase,
    snapshot.turn?.step,
    priorityShortcuts,
    hasPriority,
    declaring,
    activeDecision,
    activationSource,
    releaseHeld,
    resolvingStack,
    modalBlockingShortcuts,
    casting.activeSource,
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
  // Live server-clock heartbeat so a silent socket freeze never looks like opponent slow-play.
  const [heartbeatNowMs, setHeartbeatNowMs] = useState(Date.now);
  const monitorSync = source.lastServerSyncAtMs !== undefined && !result && source.connectionState === "live";
  useEffect(() => {
    if (!monitorSync) return;
    const timer = window.setInterval(() => {
      setHeartbeatNowMs(Date.now());
    }, 2000);
    return () => window.clearInterval(timer);
  }, [monitorSync]);
  const heartbeat = evaluateConnectionHeartbeat(
    source.connectionState,
    source.lastServerSyncAtMs ?? heartbeatNowMs,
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
    rooms: availableRooms,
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
    rooms: availableRooms,
    preferences,
    sceneMetrics,
  };

  useEffect(() => {
    if (!devEnabled || !tableReady) return;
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
        void room.select?.(roomId);
      },
      listRooms() {
        return harnessStateRef.current.rooms;
      },
      setFreeLook(freeLook) {
        setDevOptions((current) => ({ ...current, freeLook }));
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
  }, [devEnabled, tableReady, setDevOptions, storePrefs, room.select]);

  return (
    <>
      {!prepared && <MatchLoadingScreen
        ready={tableReady}
        viewerLoadProgress={viewerLoadProgress}
        snapshot={snapshot}
        seatNames={seatNames}
        seatBadges={seatBadges}
        title={source.formatName}
        subtitle={
          source.isSingleGame === false && source.series
            ? `Game ${source.series.gameNumber} · Preparing table`
            : "Preparing table"
        }
      />}
      <ImmersiveFrame
        inert={!tableReady}
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <>
            <button
              type="button"
              className={hud.circleHudAction}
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
            <button
              type="button"
              className={hud.circleHudAction}
              aria-label={
                unreadChat ? "Table chat, unread messages" : "Table chat"
              }
              aria-expanded={chatOpen}
              onClick={() => {
                // Opening the chat lifts the band for good.
                if (!chatOpen && result) setResultRaised(false);
                setChatOpen(!chatOpen);
              }}
            >
              <Comments size={ICON} aria-hidden="true" />
              {unreadChat && (
                <NotificationDot size="md" placement="corner" className={hud.unreadChatDot} />
              )}
            </button>
          </>
        }
        players={
          <>
            <MatchSeatBar
              snapshot={snapshot}
              seatNames={seatNames}
              seatBadges={seatBadges}
              tableView={tableView}
              landing={landing}
              onPreview={setPreviewView}
              previewDisabled={Boolean(declaring || effectiveFreeLook || modalBlockingShortcuts)}
              seatMarks={declaring?.seatMarks ?? reading.seatMarks}
              gameEnded={Boolean(result)}
              onToggleOverview={camera.toggleOverview}
              onActivateSeat={(seatId) => {
                if (declaring?.onSeat(seatId)) return;
                camera.visit({ kind: "seat", seatId });
              }}
            />
            {(viewingOtherSeat || (hasOpeningHand && !presentingHand)) && !result && (
              <div className={overlay.returnSeatWrap} data-return-seat="">
                <button
                  type="button"
                  className={overlay.returnSeatButton}
                  onClick={() =>
                    camera.visit({ kind: "seat", seatId: snapshot.viewerSeatId })
                  }
                >
                  {hasOpeningHand ? "Return to opening hand" : "Return to your board"}
                </button>
              </div>
            )}
          </>
        }
        trailing={
          <MatchGlobalTrailing onLeaveTable={handleLeaveTable} />
        }
        side={
          <>
            {!result &&
              (exileObjects.length > 0 ||
                (viewerPlayer?.emblems?.length ?? 0) > 0) && (
                <div className={s.zoneCluster}>
                  {exileObjects.length > 0 && (
                    <button
                      type="button"
                      className={s.zonePill}
                      onClick={() => openZoneCards("Exile", exileObjects)}
                    >
                      Exile
                    </button>
                  )}
                  {(viewerPlayer?.emblems ?? []).map((emblem, idx) => {
                    const label = emblemLabel(emblem);
                    const activatable = isActivatableEmblem(emblem);
                    return (
                      <button
                        key={`emblem:${idx}:${emblem.kind}`}
                        type="button"
                        className={s.zonePill}
                        disabled={
                          !activatable ||
                          !hasPriority ||
                          source.commandPending ||
                          Boolean(declaring) ||
                          Boolean(activeDecision)
                        }
                        title={
                          activatable
                            ? `Activate ${label}`
                            : label
                        }
                        onClick={() => {
                          if (
                            !activatable ||
                            !hasPriority ||
                            source.commandPending ||
                            Boolean(declaring) ||
                            Boolean(activeDecision)
                          ) {
                            return;
                          }
                          setActionSheet({
                            kind: "emblem",
                            emblemIndex: idx,
                            label,
                          });
                        }}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>
              )}
            {damage && <DamageSources sources={damage.sources} />}
            <div className={s.sideDecisions}>
              {!result && heartbeat.isWarning && (!snapshot.turn || (activeDecision && !declaring)) && (
                <span className={hud.bottomHudStatus} data-tone="warning" role="status">
                  {heartbeat.label}
                </span>
              )}
              {!result && !snapshot.turn && !activeDecision && !previewHand && !source.chooseOpening && !heartbeat.isWarning && (
                <span className={hud.bottomHudStatus} role="status">
                  {heartbeat.status === "live" ? "Waiting for opening decisions…" :
                    heartbeat.status === "ended" ? "Table connection ended" : heartbeat.label}
                  {heartbeat.status === "ended" && (
                    <ActionButton treatment="compact-form" onClick={() => window.location.reload()}>Reconnect</ActionButton>
                  )}
                </span>
              )}
              {source.chooseOpening && !activeDecision && !result && (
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
              {activeDecision && !manaChoices && !openingHand && !declaring && !casting.dividing && (
                <DecisionPanel
                  subjectFace={activeDecision.subjectLabel ? source.faceByName?.get(activeDecision.subjectLabel) : undefined}
                  key={activeDecision.decision}
                  decision={activeDecision}
                  faceOf={artFor}
                  search={source.searchChoices}
                  onMark={(handle) => setDecisionMark(handle ? { id: activeDecision.decision, handle } : null)}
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
            ) : snapshot.turn && (!activeDecision || declaring) ? (
              <TurnPhaseRail
                phase={snapshot.turn?.phase ?? null}
                step={snapshot.turn?.step ?? null}
                stops={priorityShortcuts.stops}
                onToggleStop={(stopKey) =>
                  setPriorityShortcuts((current) =>
                    togglePhaseStop(current, stopKey),
                  )
                }
                watching={watching}
                waitingLabel={
                  !watching && !declaring && !source.chooseOpening && heartbeat.status === "live"
                    ? priorityWaitLabel(snapshot, seatNames)
                    : null
                }
                skipActive={priorityShortcuts.yieldMode !== "none"}
                skipDisabled={Boolean(
                  declaring ||
                    releaseHeld ||
                    activationSource ||
                    activeDecision ||
                    casting.dividing ||
                    source.chooseOpening,
                )}
                onToggleSkip={() =>
                  setPriorityShortcuts((current) =>
                    applyPriorityShortcut(
                      current,
                      current.yieldMode !== "none"
                        ? { kind: "cancel_yields" }
                        : { kind: "toggle_smart_yield_eot" },
                    ),
                  )
                }
                primary={
                  watching || (activationSource && !fixedColors(activationOptions)) || casting.modeChoice
                    ? null
                    : releaseHeld
                      ? { label: "Cancel", onActivate: releaseHeld }
                    : activationSource
                      ? { label: "Cancel", onActivate: () => setActivation(null) }
                    : declaring
                      ? declaring.primary
                      : hasPriority && !activeDecision && !source.chooseOpening
                        ? {
                            label: pendingPass
                              ? snapshot.stack.length > 0
                                ? "Resolving…"
                                : "Passing…"
                              : snapshot.stack.length > 0
                                ? "Resolve"
                                : "Pass",
                            pending: pendingPass || source.commandPending,
                            onActivate: handlePassPriority,
                          }
                        : null
                }
                secondary={declaring ? declaring.secondary : resolvingStack
                  ? { label: "Cancel", onActivate: () => setResolveQueue(null) }
                  : !watching && hasPriority && !activeDecision && !priorityShortcuts.fullControl &&
                      !priorityShortcuts.holdFullControlOnce && !modalBlockingShortcuts && !source.commandPending &&
                      snapshot.stack.length > 1
                    ? { label: "Resolve All", onActivate: () => {
                        setResolveQueue(snapshot);
                        handlePassPriority();
                      } }
                    : null}
                status={
                  heartbeat.status !== "live"
                    ? heartbeat.label
                    : declaring
                      ? declaring.status
                      : activeDecision
                        ? `Action required: ${activeDecision.kind}`
                        : priorityStatusNote
                          ? priorityStatusNote
                          : hasPriority && combat.note
                            ? combat.note
                            : null
                }
                statusTone={heartbeat.isWarning ? "warning" : "neutral"}
              />
            ) : null}
          </>
        }
      >
        <MatchTable
          prepared={prepared}
          snapshot={tableSnapshot}
          view={tableView}
          openingFrame={openingFrame && !previewView}
          seatNames={shownNames}
          seatBadges={seatBadges}
          seatPets={source.seatPets}
          seatAppearances={source.seatAppearances}
          faceOf={artFor}
          marks={marked ? new Map([[marked, "gold" as const]]) : activationSource ? new Map([activationSource.handle,
            ...(activationOptions.length === 1 ? activationOptions[0]?.activation?.paySources ?? [] : [])
          ].map((handle) => [handle, "gold" as const])) : declaring?.marks ?? reading.marks}
          castOffers={source.castOffers}
          attackers={attacks}
          canActivate={canStartAction && !source.commandPending && !activationSource}
          prints={prints}
          isPlayable={playableNow}
          presentingHand={presentingHand}
          handTucked={
            casting.prompt !== null || combat.ui !== null || damage !== null
          }
          targetingActive={casting.prompt !== null || declaring !== null}
          onChangeView={camera.visit}
          onLanding={setLanding}
          handRightInset={dock.handRightInset}
          onGroup={openZoneCards}
          quickCamera={Boolean(previewView)}
          cameraDisabled={Boolean(modalBlockingShortcuts || previewView)}
          hiddenHandHandle={casting.activeSource}
          pendingLand={source.commandPending ? pendingLand : null}
          targetableSeats={
            casting.ui
              ? casting.targetSeats
                : declaring?.offeredSeats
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
                : declaring
                ? (seatId) => void declaring.onSeat(seatId)
                : undefined
          }
          clearBottom={dock.clearBottom}
          graphicsQuality={preferences.graphicsQuality}
          cameraAngle={preferences.cameraAngle}
          cameraCue={effectiveCameraCue}
          cameraTuning={null}
          fastMode={preferences.spikeFastMode}
          cosmeticsOverride={null}
          roomRequest={roomRequest}
          onRoomFailure={room.onFailure}
          freeLook={effectiveFreeLook}
          onMetrics={showDevPerfHud ? setSceneMetrics : undefined}
          onSceneHandle={handleSceneHandle}
          onReadyChange={setTableReady}
          onLoadProgress={handleLoadProgress}
          onSelectSeat={(seatId) => camera.visit({ kind: "seat", seatId })}
          onCard={handleCardAction}
          onActivatePermanent={handleActivatePermanent}
          onCardPlay={handleCardPlay}
          onHoldingChange={holdingChanged}
          onCardInspect={handleCardInspect}
          onCancelTargeting={abilityTarget.ui ? abilityTarget.cancel : casting.activeSource ? casting.cancel : undefined}
          onPile={(zone, seatId, back) => openPile({zone, seatId, back})}
        />

        {activeDecision && manaChoices ? (
          <PermanentActions
            key={activeDecision.decision}
            source={manaOrigin?.handle ?? null}
            origin={manaOrigin?.rect ?? null}
            follow={follow}
            pending={source.commandPending}
            actions={{ kind: "color", options: manaChoices, choose: (option) =>
              void source.sendAction({ kind: "choose", decision: activeDecision.decision, response: { kind: "option", option } }) }}
          />
        ) : activationSource && activation ? (
          <PermanentActions
            source={activationSource.handle}
            origin={activation.rect}
            follow={follow}
            pending={source.commandPending}
            actions={{
              kind: "activate", abilities: activationOptions,
              object: activationSource,
              face: artFor(activationSource),
              focusedAbility: activation.focusedAbility,
              cancel: () => setActivation(null),
              choose: (ability) => {
                if (ability.kind === "mana" && activation) setManaOrigin({ ...activation, view: snapshot });
                setActivation(null);
                activateAbility(activationSource, ability);
              },
            }}
          />
        ) : null}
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
        {hasOpeningHand && arrived && (
          <OpeningHand
            prints={prints}
            hidden={!presentingHand}
            key={openingHand?.kind === "bottom" ? openingHand.decision : "opening"}
            decision={openingHand}
            deal={!!deal}
            backUrl={deal?.back}
            fastMode={preferences.spikeFastMode}
            cards={objectsIn(zoneByType.viewerHand)}
            pending={source.commandPending}
            faceOf={artFor}
            inspect={handleCardInspect}
            answer={(response) => {
              if (openingHand) void source.sendAction({
                kind: "choose", decision: openingHand.decision, response,
              });
            }}
          />
        )}
        <ManaFlight player={viewerPlayer} origin={manaOrigin} fast={preferences.spikeFastMode} />
        <CombatLines lines={declaring?.lines ?? combat.confirmed} follow={follow} />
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
          onInspectStack={() => {
            const stackCards: StackBrowserCard[] = [...snapshot.stack]
              .reverse()
              .map((entry) => {
                const obj = entry.sourceObject
                  ? (objectByHandle.get(entry.sourceObject) ?? null)
                  : null;
                const controller = seatNames.get(entry.controllerSeatId);
                return {
                  id: entry.handle,
                  object: obj,
                  faceUp: true,
                  fallbackTitle: entry.label,
                  fallbackSubtitle: controller
                    ? `${controller} · Stack`
                    : "Stack",
                };
              });
            if (stackCards.length > 0) {
              openPile({title:"Stack", cards:stackCards});
            }
          }}
          pending={casting.pending}
          activationPayment={activationPayment}
          castOrigin={castOrigin}
          fastMode={preferences.spikeFastMode}
          targets={
            casting.stackTargets.size > 0
              ? { ids: casting.stackTargets, choose: casting.chooseStack }
              : abilityTarget.stack
          }
          locked={casting.ui !== null || abilityTarget.ui !== null || !!releaseHeld}
          suspended={!!releaseHeld || !!activationSource || !!manaChoices}
          aside={casting.sourceFace !== null}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        <CastSource
          view={casting.sourceFace}
          stackCount={snapshot.stack.length}
          fastMode={preferences.spikeFastMode}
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
          matchId={source.matchId}
          humanOpponents={source.humanOpponents}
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
        developerSource={watching || result ? undefined : source}
        onClose={() => setSettingsOpen(false)}
        rooms={availableRooms}
        roomChoice={room.choice}
        onRoomChange={watching || result ? undefined : room.select}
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

      {/* Inspection is read-only until the player chooses an action. */}
      <CardInspectOverlay
        object={inspected}
        sourceRect={inspection?.rect}
        prints={prints}
        fromPile={Boolean(pileView)}
        artUrl={inspected ? artFor(inspected) : undefined}
        hasPriority={canStartAction}
        abilities={
          inspected
            ? inspectionAbilities(inspected, inspectedZoneType, snapshot.viewerSeatId)
            : []
        }
        commandPending={source.commandPending}
        canCastOrPlay={inspectedCanCastOrPlay}
        castOrPlayLabel={
          inspected ? castPlayLabel(inspected, inspectedZoneType) : "Cast"
        }
        onCastOrPlay={(obj) => { setPile(null); castOrPlayObject(obj, null); }}
        specialActions={inspectedSpecialActions}
        onSpecialAction={(obj, action) => { setPile(null); handleSpecialAction(obj,action); }}
        onActivateAbility={(obj, ability) => {
          if (ability.kind === "mana" && inspection?.rect)
            setManaOrigin({ handle: obj.handle, rect: inspection.rect, view: snapshot });
          setPile(null);
          activateAbility(obj, ability);
        }}
        onClose={() => setInspection(null)}
      />

      <ActionSheet
        request={actionSheet}
        snapshot={snapshot}
        seatNames={seatNames}
        pending={source.commandPending}
        onSubmit={(action) => void source.sendAction(action)}
        onClose={() => setActionSheet(null)}
      />

      {/* Universal Folded-Fan Stack Browser (S1-06 Rev 2) */}
      <FoldedStackBrowser
        open={pileView !== null}
        title={pileView?.title ?? "Zone"}
        cards={pileView?.cards ?? []}
        faceOf={artFor}
        inspecting={Boolean(inspected)}
        prints={prints}
        appearances={source.seatAppearances}
        appearance={pileAppearance}
        libraryBack={pile && "zone" in pile ? pile.back : undefined}
        onSelectCard={handleCardInspect}
        onClose={() => setPile(null)}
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
    </>
  );
}

export function MatchPage({ source }: { source: MatchSource }): ReactElement {
  const navigate = useNavigate();
  const reserved = source.status === "opening" ? source : null;
  const game = source.status === "ready" ? source : null;
  const { opening, matchId } = useTableOpening(source);
  if (opening && matchId && (reserved || game || source.status === "loading")) {
    return (
      <RequiredRoom
        key={opening.gameId}
        seed={matchId}
        seatCount={opening.seats.length}
        loading={<MatchLoadingScreen />}
        onBack={reserved?.onLeave ?? game?.onLeave ?? (() => void navigate("/open-play/tables"))}
      >
        {room => (
          <OpeningTable room={room} opening={opening} refresh={reserved?.refresh}>
            {game ? (renderer, onBoardReady, arrived) => (
              <LiveMatch source={game} room={room} prepared={renderer}
                onBoardReady={onBoardReady} arrived={arrived} />
            ) : null}
          </OpeningTable>
        )}
      </RequiredRoom>
    );
  }
  if (source.status === "loading") {
    return <MatchLoadingScreen subtitle="Connecting to table" />;
  }
  if (source.status === "idle") {
    return (
      <section className={s.emptyShell} aria-label="No active match">
        <EmptyState title="No active match" />
      </section>
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.emptyShell} aria-label="Match unavailable">
        <EmptyState
          title="Match unavailable"
          action={source.status === "unavailable" ? (
            <div className={s.decisionRow}>
              <ActionButton onClick={() => void navigate("/open-play/tables")}>Tables</ActionButton>
              <ActionButton onClick={() => window.location.reload()}>Retry</ActionButton>
            </div>
          ) : null}
        />
      </section>
    );
  }
  return (
    <RequiredRoom
      loading={<MatchLoadingScreen snapshot={source.snapshot} seatNames={source.seatNames} seatBadges={source.seatBadges} title={source.formatName} />}
      seed={source.matchId ?? source.gameId}
      seatCount={source.snapshot.players.length}
      onBack={source.onLeave}
    >
      {(room) => <LiveMatch key={source.gameId} source={source} room={room} />}
    </RequiredRoom>
  );
}
