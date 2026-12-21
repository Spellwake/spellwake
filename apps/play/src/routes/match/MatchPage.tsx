import { useDecisionHistory } from "./use-decision-history";
import { visiblePrint } from "../../match/match-prints";
import { useReconstructedCardFaces } from "../../match/reconstructed-card";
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
} from "@spellwake/ui/icons";
import { useNavigate } from "react-router-dom";
import { AnimatePresence } from "motion/react";
import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { usePageTitle } from "../../atoms/page-title";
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
  resolveFramePalette,
  type CardFrameAccent,
} from "@spellwake/card-renderer";
import {
  ActionButton,
  ConfirmationDialog,
  designPixels,
  EmptyState,
  NotificationDot,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { toArtCropUrl } from "../../data/scryfall-images";
import type { CompositedTriggerCardSpec } from "./CompositedTriggerCard";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type { MatchSource, ReadyMatch } from "../../match/match-sources";
import {
  DOCK_MARGIN,
  handShownHeight,
} from "../../match/table-model";
import type { CastOrigin } from "../../match/stack-layout";
import { useCombat, type CombatUi } from "./combat";
import {
  CastSource,
  ModeChoice,
  useCasting,
} from "./casting";
import { DamagePills, DamageSources, useDamage } from "./damage";
import { ManaFlight } from "./ManaFlight";
import { currentObject } from "../../match/automatic-payment";
import { evaluateConnectionHeartbeat } from "../../match/connection-heartbeat";
import {
  applyPriorityShortcut,
  createInitialPriorityState,
  type PriorityShortcutCommand,
  resetYieldsOnNewTurn,
  resolvePriorityShortcut,
  shouldAutoPassPriority,
  togglePhaseStop,
  type PriorityShortcutState,
} from "../../match/priority-shortcuts";
import { activeControlsAtom, formatKeyBinding, MATCH_ACTIONS, SETTINGS_ACTIONS, TABLE_ACTIONS } from "../../match/controls";
import { isEditableTarget, listenForControlKeys, resolveControlKey, type KeyboardEventLike } from "../../match/control-input";
import { clearTabletopFocus, inspectFocusedTabletopCard } from "../../match/tabletop-focus";
import { formatGamepadBinding } from "../../match/gamepad-profiles";
import { GameExperience, useGameView } from "./GameExperience";
import { useTableCameraHotkeys } from "../../match/camera-hotkeys";
import { navigateMenu } from "../../lib/spatial-navigation";
import { isGamepadCaptureActive, useConnectedControllers, useMatchGamepad } from "../../match/use-match-gamepad";
import { ConcedeConfirmation, MatchSettings, TableChat } from "./TablePanels";
import {
  devSceneOptionsAtom,
  hasUnseen,
  isDeveloperToolsEnabled,
  matchPreferences,
} from "../../match/table-panels";
import { RequiredRoom, type TableRoom } from "./RequiredRoom";
import { CastAmount, CastPrice } from "./CastSteps";
import { usesWorkspace, type DedicatedDomain } from "../../match/decision-routing";
import { DecisionAnswer } from "./DecisionAnswers";
import { DecisionOptions } from "./DecisionOptions";
import { CardZone, DecisionCardChoice, ManaSplit, NumberChoice } from "./DecisionCard";
import { ChoosePile } from "./LibraryAnswers";
import { DecisionStage, DecisionWorkspace } from "./DecisionStage";
import { DecisionConnection } from "./decision-connection";
import { parseRulesInteger } from "../../match/decision-drafts";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { PermanentActions, colorChoices } from "./PermanentActions";
import { useAbilityTarget } from "./use-ability-target";
import { reachableTarget, useTableChoice } from "./use-table-choice";
import { TurnPhaseRail } from "./TurnPhaseRail";
import { basicTap, mayActWithPriority, previewMana, validManaPlan, type PlannedMana } from "../../match/mana-plan";
import { railActions } from "../../match/combat-actions";
import { GameEndBand, GameEndPanel } from "./GameEnd";
import {
  availableBattlefieldManaSources,
  buildActivateManaAction,
  buildCastFaceDownAction,
  buildDiscardSpecialAction,
  buildForetellAction,
  buildPlayLandAction,
  buildPlotAction,
  buildSuspendAction,
  buildTurnFaceUpAction,
  canActivateManaDuringDecision,
  castPlayLabel,
  classifyAbility,
  detectSpecialActions,
  emblemLabel,
  inspectionAbilities,
  isOfferedAbility,
  offeredSpecialActionLabel,
  formatFaceUpCost,
  manaAbilitiesOnPermanent,
  requiresSourceTap,
  emblemActions,
  faceUpSteps,
  isActivatableEmblem,
  isLandObject,
  canPlayNow,
  priorityWaitLabel,
  resolveObjectZoneType,
  type DecisionManaSource,
  type SpecialActionItem,
} from "../../match/action-wiring";
import { ActionSheet, type ActionSheetRequest } from "./ActionSheet";
import { browsePile } from "../../match/browsed-pile";
import * as overlay from "./card-overlays.css";
import * as hud from "./match-hud.css";
import * as s from "./match.css";
import * as tableMotion from "./table-motion.css";

import { useKingdomFace } from "./kingdoms-card";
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
  stack: ReadyMatch["snapshot"]["stack"],
): string {
  if (target.kind === "seat") return seatNames.get(target.seatId) ?? "";
  if (target.kind === "object") {
    const obj = objects.get(target.handle);
    return obj ? objectName(obj) : "Card";
  }
  const index = stack.findIndex((item) => item.handle === target.handle);
  const entry = stack[index];
  if (!entry) return "Stack item";
  const card = entry.sourceObject && objects.get(entry.sourceObject);
  return [card ? objectName(card) : entry.label, entry.chosenX !== undefined ? `X = ${entry.chosenX}` : null, entry.oracleText, seatNames.get(entry.controllerSeatId),
    `#${stack.length - index}`].filter(Boolean).join(" · ");
}

function DecisionPanel({
  snapshot,
  prints,
  decision,
  stack,
  subjectFace,
  faceByName,
  faceOf,
  artCropFaceOf,
  search,
  onMark,
  objects,
  seatNames,
  pool,
  manaSources,
  onCastDuringSearch,
  onActivateMana,
  pending,
  onChoose,
}: {
  decision: PlayerDecision;
  snapshot: ReadyMatch["snapshot"];
  prints: ReadyMatch["prints"];
  stack: ReadyMatch["snapshot"]["stack"];
  subjectFace: string | undefined;
  faceByName: ReadyMatch["faceByName"];
  faceOf: (obj: PlayerObject) => string | undefined;
  /** Un-reconstructed face resolver used for trigger card artwork crops so we never nest a card frame inside a trigger frame. */
  artCropFaceOf?: (obj: PlayerObject) => string | undefined;
  search: ReadyMatch["searchChoices"];
  onMark: (handle: string | null) => void;
  objects: ReadonlyMap<string, PlayerObject>;
  seatNames: ReadonlyMap<string, string>;
  /** The answering player's unspent mana, for a cost paid from it. */
  pool: readonly { color: string; amount: number }[];
  manaSources?: readonly DecisionManaSource[] | undefined;
  onCastDuringSearch?: (offer: import("./LibraryAnswers").SearchCast) => void;
  onActivateMana?: ((source: string, ability: string) => void) | undefined;
  pending: boolean;
  onChoose: (
    response: Extract<
      Parameters<ReadyMatch["sendAction"]>[0],
      { kind: "choose" }
    >["response"],
  ) => void;
}): ReactElement {
  const [selectedHandles, setSelectedHandles, undoHandles] = useDecisionHistory<string[]>(() => []);
  const [chosenNumber, setChosenNumber] = useState<string>(() =>
    decision.domain.kind === "number" ? decision.domain.minimum : "0",
  );

  const d = decision.domain;
  const face = decision.subjectLabel ? { name: decision.subjectLabel, src: subjectFace } : null;

  const triggerFace = (
    name: string,
    effect?: string,
    handle?: string,
    preferTriggerForPermanent = false,
  ): CompositedTriggerCardSpec | undefined => {
    const byHandle = handle ? objects.get(handle) : undefined;
    const byStack = stack.find(
      (entry) =>
        (handle && entry.handle === handle) ||
        (!handle && entry.label === name),
    );
    const stackSource = byStack?.sourceObject ? objects.get(byStack.sourceObject) : undefined;
    let matched = byHandle ?? stackSource;
    if (!matched && !handle) {
      for (const candidate of objects.values()) {
        if (
          candidate.identity.kind === "known" &&
          candidate.identity.characteristics.name === name
        ) {
          matched = candidate;
          break;
        }
      }
    }
    const chars =
      matched?.identity.kind === "known" ? matched.identity.characteristics : undefined;
    if (
      preferTriggerForPermanent &&
      chars &&
      /\b(Instant|Sorcery)\b/i.test(chars.typeLine)
    ) {
      return undefined;
    }
    const colorMap: Record<string, "W" | "U" | "B" | "R" | "G"> = {
      white: "W",
      blue: "U",
      black: "B",
      red: "R",
      green: "G",
    };
    const wubrg = (matched?.publicProperties?.colors ?? [])
      .map((c) => colorMap[c])
      .filter((c): c is "W" | "U" | "B" | "R" | "G" => Boolean(c));
    const paletteKey = chars
      ? resolveFramePalette(
          {
            name: chars.name,
            typeLine: chars.typeLine,
            oracleText: chars.rulesText,
            manaCost: chars.manaCost,
          },
          "auto",
        ).key
      : "gold";
    const frameAccent: CardFrameAccent =
      paletteKey === "W" ||
      paletteKey === "U" ||
      paletteKey === "B" ||
      paletteKey === "R" ||
      paletteKey === "G" ||
      paletteKey === "gold" ||
      paletteKey === "artifact" ||
      paletteKey === "colorless" ||
      paletteKey === "land"
        ? paletteKey
        : "gold";
    const resolveCropFace = artCropFaceOf ?? faceOf;
    const rawArtUrl =
      (matched ? resolveCropFace(matched) : undefined) ??
      faceByName?.get(name) ??
      (name === decision.subjectLabel ? subjectFace : undefined) ??
      null;
    const artUrl = toArtCropUrl(rawArtUrl) ?? rawArtUrl;
    const resolvedEffect =
      effect?.trim() ||
      byStack?.oracleText?.trim() ||
      chars?.rulesText?.trim() ||
      name;
    return {
      name,
      typeLine: "Triggered Ability",
      oracleText: resolvedEffect,
      artUrl,
      frameAccent,
      colorIndicator: wubrg,
    };
  };

  if (usesWorkspace(d))
    return (
      <DecisionAnswer
        domain={d}
        objects={objects}
        prints={prints}
        subjectFace={subjectFace}
        faceByName={faceByName}
        decision={decision}
        faceOf={(handle) => {
          const object = objects.get(handle);
          return object?.identity.kind === "known"
            ? { name: objectName(object), src: faceOf(object), inHand: resolveObjectZoneType(snapshot, object) === "hand" && object.ownerSeatId === snapshot.viewerSeatId, rulesText: object.identity.characteristics.rulesText } : null;
        }}
        triggerFace={triggerFace}
        pool={pool}
        manaSources={manaSources}
        onCastDuringSearch={onCastDuringSearch}
        onActivateMana={onActivateMana}
        nameOf={(handle) => {
          const object = objects.get(handle);
          return object ? objectName(object) : "";
        }}
        labelOf={(target) => targetLabel(target, objects, seatNames, stack)}
        seatNameOf={(seatId) => seatNames.get(seatId) ?? ""}
        pending={pending}
        onChoose={onChoose}
      />
    );

  if (d.kind === "options") {
    if (decision.kind === "modes" && !d.query) {
      const subject = decision.sectorSubject && objects.get(decision.sectorSubject);
      return (
        <DecisionStage
          title={subject ? "Choose a sector" : "Choose one"}
          face={decision.subjectLabel ? { name: decision.subjectLabel, src: subject ? faceOf(subject) : subjectFace } : null}
          choices={d.options.map(({ handle, label }) => ({ id: handle, label }))}
          pending={pending}
          onChoose={(option) => onChoose({ kind: "option", option })}
        />
      );
    }
    return <DecisionOptions subjectFace={subjectFace} decision={decision} domain={d} search={search} pending={pending} onChoose={onChoose} />;
  }

  if (d.kind === "targets") {
    return (
      <DecisionStage
        title="Choose a target"
        face={face}
        choices={d.targets.map((target, index) => ({
          id: String(index),
          label: targetLabel(target, objects, seatNames, stack),
        }))}
        pending={pending}
        onChoose={(index) => {
          const target = d.targets[Number(index)];
          if (target) onChoose({ kind: "target", target });
        }}
      />
    );
  }

  if (d.kind === "objects") {
    const min = Number(d.minimum);
    const max = Number(d.maximum);
    const toggle = (handle: string) => {
      setSelectedHandles((curr) => {
        if (curr.includes(handle)) return curr.filter((h) => h !== handle);
        if (curr.length >= max) return max === 1 ? [handle] : curr;
        return [...curr, handle];
      });
    };
    const reveal = decision.kind === "entry-reveal" && d.objects.every(handle => {
      const object = objects.get(handle);
      return object && resolveObjectZoneType(snapshot, object) === "hand";
    });
    const hand = decision.kind === "discard" || decision.kind === "bottom" || reveal;
    const countLabel = `${min === max ? min : `${min}–${max}`} ${max === 1 ? "card" : "cards"}`;
    const instructions: Partial<Record<PlayerDecision["kind"], string>> = {
      ...(!snapshot.turn && decision.subjectLabel ? { "select-resolution": decision.subjectLabel } : {}),
      bottom: `Put ${countLabel} on the bottom of your library`,
      discard: `Discard ${countLabel}`,
      "entry-reveal": reveal
        ? min === 0 ? "Reveal a card?" : "Choose a card to reveal"
        : min === 0 ? "Choose up to one card" : "Choose a card",
      "return-commanders": min === 0 ? "Return commanders to the command zone?" : "Return commanders to the command zone",
      "trigger-target": `Choose ${countLabel} to target`,
    };
    const valid =
      selectedHandles.length >= min && selectedHandles.length <= max;
    return (
      <DecisionWorkspace
        title={d.priorVotes ? "Cast your vote" : instructions[decision.kind] ?? `Choose ${countLabel}`}
        face={face}
        pending={pending}
        wide
        enabled={valid}
        onUndo={undoHandles}
        onConfirm={() => onChoose({ kind: "objects", objects: selectedHandles })}
      >
        <CardZone hand={hand} title={
          <>
            {[...(d.priorVotes ?? []), ...(d.priorChoices ?? [])].map(({ seatId, object }, index) => {
              const obj = objects.get(object);
              return (
                <div key={index} className={s.decisionLabel}>
                  {seatNames.get(seatId) ?? "Player"} {index < (d.priorVotes?.length ?? 0) ? "voted for" : "chose"} {obj ? objectName(obj) : "a card"}
                </div>
              );
            })}
            {selectedHandles.length} of {max} selected
          </>
        }>
          {d.objects.map((handle, i) => {
            const obj = objects.get(handle);
            const selected = selectedHandles.includes(handle);
            const name = obj ? objectName(obj) : `Card ${i + 1}`;
            return (
              <DecisionCardChoice
                key={handle}
                hand={hand ? { slot: i, count: d.objects.length } : undefined}
                face={{ name, src: obj ? faceOf(obj) : undefined }}
                selected={selected}
                disabled={pending || (!selected && max !== 1 && selectedHandles.length >= max)}
                onClick={() => toggle(handle)}
              />
            );
          })}
        </CardZone>
      </DecisionWorkspace>
    );
  }

  if (d.kind === "number") {
    if (d.piles) return (
      <ChoosePile
        piles={d.piles}
        pending={pending}
        onChoose={onChoose}
        cardFace={(handle) => {
          const card = objects.get(handle);
          return card?.identity.kind === "known"
            ? { name: objectName(card), src: faceOf(card) }
            : { name: "Face-down card" };
        }}
      />
    );
    const parsed = parseRulesInteger(chosenNumber);
    const valid = parsed !== null && parsed >= BigInt(d.minimum) && parsed <= BigInt(d.maximum);
    const input = { minimum: d.minimum, maximum: d.maximum, value: chosenNumber, onChange: setChosenNumber, disabled: pending };
    return (
      <DecisionWorkspace
        title={d.manaSplit ? "Split mana" : "Choose a number"}
        face={face}
        enabled={valid}
        pending={pending}
        onConfirm={() => { if (parsed !== null && valid) onChoose({ kind: "number", value: parsed.toString() }); }}
      >
        {d.manaSplit
          ? <ManaSplit {...input} colors={d.manaSplit} />
          : <NumberChoice {...input} label="Chosen number" />}
      </DecisionWorkspace>
    );
  }

  if (d.kind === "legend") {
    const first = d.conflicts[0]!;
    return (
      <DecisionWorkspace
        title="Choose a legendary permanent to keep"
        face={face}
        onUndo={undoHandles}
        enabled={!!selectedHandles[0]}
        pending={pending}
        onConfirm={() => selectedHandles[0] && onChoose({
          kind: "legend", conflict: first.conflict, keep: selectedHandles[0],
        })}
      >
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
                  setSelectedHandles(() => [handle]);
                  onMark(handle);
                }}
              >
                {index + 1}. {obj ? objectName(obj) : "Permanent"} · {details}
              </ActionButton>
            );
          })}
      </DecisionWorkspace>
    );
  }

  // Dedicated controls normally take ownership before this panel mounts.
  // Never submit an invented reply if that contract breaks.
  const missing: DedicatedDomain = d;
  return (
    <DecisionWorkspace
      title={`Couldn’t open the ${missing.kind.replaceAll("-", " ")} controls`}
      enabled
      pending={false}
      confirmLabel="Reconnect"
      onConfirm={() => window.location.reload()}
    >
      <span>The game is waiting for your choice.</span>
    </DecisionWorkspace>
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

function LiveMatch({ source: live, room, prepared, onBoardReady, arrived = true, dealing = false }: {
  source: ReadyMatch;
  room: TableRoom;
  prepared?: TableRenderer;
  onBoardReady?: (ready: boolean) => void;
  arrived?: boolean;
  dealing?: boolean;
}): ReactElement {
  const dock = useLowerDock();
  const { snapshot: incomingSnapshot, seatNames, prints } = live;
  const [manaDraft, setManaDraft] = useState<{ key: string; taps: PlannedMana[] } | null>(null);
  const manaKey = JSON.stringify([incomingSnapshot.basis, incomingSnapshot.viewerSeatId]);
  const plan = manaDraft?.key === manaKey && live.connectionState === "live" &&
    !live.result && !incomingSnapshot.decisions.length &&
    mayActWithPriority(incomingSnapshot) &&
    validManaPlan(incomingSnapshot, manaDraft.taps) ? manaDraft.taps : null;
  useEffect(() => {
    if (manaDraft && !plan) setManaDraft(null);
  }, [manaDraft, plan]);
  const source: ReadyMatch = useMemo(() => !plan ? live : {
    ...live,
    sendAction: (action, onAccepted) => live.sendAction(action, () => {
      setManaDraft(null);
      onAccepted?.();
    }, plan),
  }, [live, plan]);
  const undoTap = () => setManaDraft(current => current && current.taps.length > 1
    ? { ...current, taps: current.taps.slice(0, -1) } : null);
  const addMana = () => {
    const last = plan?.at(-1);
    if (last) void source.sendAction({ kind: "activate-mana", source: last.source, ability: last.ability });
  };
  // The playing circle can differ from the immutable reservation order.
  const snapshot = useMemo(() => incomingSnapshot.players[0]?.emperorPosition === undefined
    && incomingSnapshot.players[0]?.teamPosition === undefined
    ? incomingSnapshot
    : {
        ...incomingSnapshot,
        players: [...incomingSnapshot.players].sort(
          (a, b) => (a.emperorPosition ?? a.teamPosition ?? 0) - (b.emperorPosition ?? b.teamPosition ?? 0),
        ),
      }, [incomingSnapshot]);
  // Once the game is over nothing more is asked or offered at this table.
  const result = source.result ?? null;
  const series = (result && source.series) ?? null;
  // Between the games of a match there is still a match to walk away from.
  const matchGoesOn = series !== null && series.next.kind !== "over";
  // The band lifts so the finished table can be seen.
  const [resultRaised, setResultRaised] = useState(true);

  const gameView = useGameView(snapshot, () => setChatOpen(false));
  const { view, entryView, setView, tableView, previewView, inspection, setInspection,
    handleCardInspect, pile, setPile, openZoneCards } = gameView;
  const [pendingLand, setPendingLand] = useState<{
    handle: string;
    release: { x: number; y: number } | null;
  } | null>(null);
  const [pendingTappedHandles, setPendingTappedHandles] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const [pendingPass, setPendingPass] = useState(false);

  // Clear optimistic states the instant a fresh authoritative snapshot arrives.
  useEffect(() => {
    setPendingTappedHandles((prev) => (prev.size > 0 ? new Set() : prev));
    setPendingPass(false);
  }, [snapshot]);

  const tableSnapshot = useMemo(() => {
    if (pendingTappedHandles.size === 0) return plan ? previewMana(snapshot, plan) : snapshot;
    return {
      ...snapshot,
      visibleObjects: snapshot.visibleObjects.map((obj) =>
        pendingTappedHandles.has(obj.handle) && !obj.tapped
          ? { ...obj, tapped: true }
          : obj,
      ),
    };
  }, [snapshot, pendingTappedHandles, plan]);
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
  const [sheet, setSheet] = useState<{ request: ActionSheetRequest; revision: string } | null>(null);
  const actionSheet = sheet?.revision === snapshot.throughEventSequence ? sheet.request : null;
  const setActionSheet = (request: ActionSheetRequest | null) =>
    setSheet(request && { request, revision: snapshot.throughEventSequence });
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
  const latestSeqRef = useRef<string>(snapshot.throughEventSequence);
  latestSeqRef.current = snapshot.throughEventSequence;
  const [failedPassSeq, setFailedPassSeq] = useState<string | null>(null);
  const passInFlightRef = useRef<boolean>(false);
  const currentTurnKey = snapshot.turn
    ? `${snapshot.turn.number}:${snapshot.turn.activeSeatIds.join(",")}`
    : null;
  const lastTurnKeyRef = useRef<string | null>(currentTurnKey);

  useEffect(() => {
    setPriorityShortcuts(createInitialPriorityState());
    lastAutoPassedSeqRef.current = null;
    setFailedPassSeq(null);
    passInFlightRef.current = false;
  }, [source.gameId]);

  useEffect(() => {
    if (currentTurnKey !== lastTurnKeyRef.current) {
      lastTurnKeyRef.current = currentTurnKey;
      setPriorityShortcuts((current) => resetYieldsOnNewTurn(current));
    }
  }, [currentTurnKey]);

  useEffect(() => {
    if (source.commandError) {
      // Leave a manual retry available if the automatic pass was rejected.
      setFailedPassSeq(lastAutoPassedSeqRef.current);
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
  const matchControls = useAtomValue(activeControlsAtom);
  const controllers = useConnectedControllers();
  const [devOptions, setDevOptions] = useAtom(devSceneOptionsAtom);
  const devEnabled = import.meta.env.DEV && isDeveloperToolsEnabled();
  const sceneHandleRef = useRef<LiveMatchSceneHandle | null>(null);
  const [sceneMetrics, setSceneMetrics] = useState<SceneMetrics | null>(null);
  const [loaded, setTableReady] = useState(false);
  const tableReady = loaded && arrived;
  const [deal, setDeal] = useState<{ back: string | undefined }>();
  const motion = useAllowsControlMotion();
  const handleSceneHandle = useCallback((handle: LiveMatchSceneHandle | null) => {
    sceneHandleRef.current = handle;
  }, []);


  const effectiveFreeLook = devEnabled && devOptions.freeLook;
  const showDevPerfHud = devEnabled && devOptions.showPerfHud;

  // Non-prod keyboard shortcut: press F to toggle Free-Look camera inspection.
  useEffect(() => {
    if (!devEnabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat || settingsOpen || event.isComposing ||
          resolveControlKey(matchControls, MATCH_ACTIONS, event) ||
          event.key.toLowerCase() !== "f" || event.ctrlKey || event.metaKey || event.altKey) {
        return;
      }
      if (isEditableTarget(event.target)) return;
      setDevOptions((current) => ({ ...current, freeLook: !current.freeLook }));
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [devEnabled, setDevOptions, settingsOpen, matchControls]);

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
      outside: find("outside-the-game", snapshot.viewerSeatId),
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
  const kingdomFace = useKingdomFace(watching ? undefined : viewerPlayer);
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
    if (conceding === "closed") return;
    if (result || watching) {
      setConceding("closed");
      return;
    }
    if (conceding === "sending" && !commandPending && commandError) {
      // The confirmation says so itself, in place.
      dismissCommandError();
      setConceding("failed");
      return;
    }
    if (conceding === "sending") {
      const timer = window.setTimeout(() => {
        setConceding((current) => (current === "sending" ? "failed" : current));
      }, 15_000);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [conceding, commandPending, commandError, watching, result, dismissCommandError]);
  const shownNames = useMemo(
    () =>
      new Map(
        snapshot.players.map((player) => {
          const name = seatNames.get(player.seatId) ?? "";
          return [
            player.seatId,
            player.eliminated ? (name ? `${name} · Out` : "Out") : name,
          ] as const;
        }),
      ),
    [snapshot.players, seatNames],
  );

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

  const interrupted = heartbeat.isWarning || heartbeat.status === "ended";
  const blockedDecision = interrupted && !result && snapshot.decisions.some(
    (d) => d.respondingSeatIds.includes(snapshot.viewerSeatId),
  );
  const ended = heartbeat.status === "ended";
  useEffect(() => {
    if (!blockedDecision || document.querySelector("dialog[data-decision-stage][open]")) return;
    const id = toast(ended ? "Connection ended" : "Reconnecting to the table…", {
      duration: Infinity,
      ...ended && {
        action: {
          label: "Reconnect",
          onClick: () =>
            source.reconnect ? source.reconnect() : window.location.reload(),
        },
      },
    });
    return () => { toast.dismiss(id); };
  }, [blockedDecision, ended]);
  const hasPriority =
    !interrupted &&
    !watching &&
    !result &&
    (snapshot.turn?.prioritySeatIds.includes(snapshot.viewerSeatId) ?? false);

  // A teammate can still act after passing while the team retains priority.
  // Only the seats in prioritySeatIds owe a pass. Offers remain authoritative.
  const mayAct = !interrupted && !watching && !result && mayActWithPriority(snapshot);
  const activeDecision = result
    ? undefined
    : snapshot.decisions.find((d) =>
        d.respondingSeatIds.includes(snapshot.viewerSeatId),
      );
  const [decisionMark, setDecisionMark] = useState<{ id: string; handle: string } | null>(null);
  const marked = activeDecision?.sectorSubject ??
    (decisionMark && decisionMark.id === activeDecision?.decision ? decisionMark.handle : null);

  const companionCards = !snapshot.turn && activeDecision?.kind === "select-resolution" &&
    activeDecision.domain.kind === "objects" && activeDecision.domain.minimum === "0" &&
    activeDecision.domain.maximum === "1"
    ? objectsIn(zoneByType.outside).filter(card => activeDecision.domain.kind === "objects" &&
        activeDecision.domain.objects.includes(card.handle))
    : [];
  const choosingCompanion = companionCards.length > 0;
  const openingHand = activeDecision && (
    choosingCompanion ||
    (activeDecision.kind === "mulligan" && activeDecision.domain.kind === "options") ||
    (activeDecision.kind === "bottom" && activeDecision.domain.kind === "objects")
  ) ? activeDecision : null;
  // The game deals to everyone before soliciting keeps in turn order.
  // A later seat can inspect those same cards while waiting for its offer.
  const [awaitingOffer, setAwaitingOffer] = useState(!!prepared);
  useEffect(() => {
    if ((activeDecision && !choosingCompanion) || snapshot.turn || result) setAwaitingOffer(false);
  }, [activeDecision, choosingCompanion, snapshot.turn, result]);
  const previewHand = awaitingOffer && !activeDecision && !snapshot.turn && !result &&
    objectsIn(zoneByType.viewerHand).length > 0;
  const hasOpeningHand = Boolean(openingHand || previewHand);
  const presentingHand = hasOpeningHand && tableView.kind === "seat" && tableView.seatId === snapshot.viewerSeatId;
  // Capture the equipped back once while the dice are still on the table.
  // Start the deal during the final stretch of the pullback.
  useEffect(() => {
    if (!prepared || arrived || !loaded) return;
    if (motion && !preferences.spikeFastMode && hasOpeningHand && !choosingCompanion && !deal) {
      let cancelled = false;
      void prepared.scene.openingBack(snapshot.viewerSeatId).then((back) => {
        if (!cancelled) setDeal({ back });
      });
      return () => { cancelled = true; };
    }
    onBoardReady?.(true);
    return undefined;
  }, [prepared, arrived, loaded, onBoardReady, motion, preferences.spikeFastMode, hasOpeningHand, choosingCompanion, deal, snapshot.viewerSeatId]);
  const combat = useCombat(activeDecision ?? null, source);
  const attacks = useMemo(() => new Set((combat.ui?.lines ?? combat.confirmed)
    .filter((line) => line.tone === "copper")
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

  const battlefieldObjects = useMemo(
    () =>
      tableSnapshot.visibleObjects.filter(
        (obj) => resolveObjectZoneType(tableSnapshot, obj) === "battlefield",
      ),
    [tableSnapshot],
  );
  const reconstructed = useReconstructedCardFaces(battlefieldObjects, prints);

  const rawArtFor = useCallback(
    (obj: PlayerObject): string | undefined => {
      if (obj.identity.kind !== "known") return undefined;
      const customUrl = obj.identity.customCardRevisionId
        ? ((obj.transformFace?.backFaceUp
            ? source.customFaceByRevisionId?.get(
                `${obj.identity.customCardRevisionId}:1`,
              )
            : undefined) ??
          source.customFaceByRevisionId?.get(obj.identity.customCardRevisionId))
        : undefined;
      if (customUrl) return customUrl;
      const print = visiblePrint(prints, obj);
      if (obj.transformFace?.backFaceUp && print?.backUrl) {
        return print.backUrl;
      }
      return (
        print?.url ??
        source.faceByName?.get(obj.identity.characteristics.name)
      );
    },
    [prints, source.customFaceByRevisionId, source.faceByName],
  );

  const artFor = useCallback(
    (obj: PlayerObject): string | undefined =>
      reconstructed.faceUrls.get(obj.handle) ?? rawArtFor(obj),
    [reconstructed.faceUrls, rawArtFor],
  );

  const damage = useDamage(activeDecision ?? null, source, (handle) => {
    const object = objectByHandle.get(handle);
    return {
      name: object ? objectName(object) : "",
      face: object ? artFor(object) : undefined,
    };
  });
  const castCancelBlocked =
    inspection !== null ||
    actionSheet !== null ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    pile !== null;
  // A spell is cast only while nothing else is asked and the player may act.
  const casting = useCasting(
    source,
    mayAct && !activeDecision && !source.chooseOpening,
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
    activeDecision,
    interrupted,
  );
  // What is being declared, assigned or cast on the table, if anything.
  const abilityTarget = useAbilityTarget(source, castCancelBlocked, artFor);
  const tableChoice = useTableChoice(activeDecision ?? null, source, objectByHandle);
  type SpecialDraft = { revision: string } & (
    | { kind: "emblem"; index: number; creature?: string }
    | { kind: "turn-face-up"; handle: string; ability: number; step: number }
  );
  const [specialDraft, setSpecialDraft] = useState<SpecialDraft | null>(null);
  const draft = specialDraft?.revision === manaKey && mayAct && !activeDecision ? specialDraft : null;
  const closeSpecial = () => setSpecialDraft(null);
  const emblem = draft?.kind === "emblem" ? draft : null;
  const choices = emblem ? emblemActions(snapshot, emblem.index) : [];
  const sacrifice = choices.find(action => action.creature === emblem?.creature);
  const flip = draft?.kind === "turn-face-up" ? draft : null;
  const permanent = flip && objectByHandle.get(flip.handle);
  const steps = flip && permanent ? faceUpSteps(snapshot, permanent, flip.ability) : [];
  const price = flip && steps[flip.step];
  const chosenAction = price?.action ?? sacrifice;
  const specialUi: CombatUi | null = (emblem && choices.length) || (flip && price) ? {
    marks: flip ? new Map([[flip.handle, "linked"]]) :
      new Map(choices.map(({ creature }) => [creature, creature === emblem?.creature ? "linked" : "teal"])),
    seatMarks: new Map(), lines: [], status: null,
    controls: flip && price
      ? <CastAmount label="X" value={price.x} cost={price.cost}
          less={flip.step > 0} more={flip.step + 1 < steps.length}
          onStep={by => setSpecialDraft({ ...flip, step: flip.step + by })} />
      : <div className={hud.castControl}><span>Sacrifice</span><CastPrice cost="{1}{B}" /></div>,
    onCard: object => {
      if (!emblem || !choices.some(action => action.creature === object.handle)) return false;
      setSpecialDraft({ ...emblem, creature: object.handle });
      return true;
    },
    onSeat: () => false,
    primary: { label: flip ? "Turn face up" : "Activate", disabled: !chosenAction || source.commandPending,
      onActivate: () => {
        if (chosenAction && !source.commandPending) void source.sendAction(chosenAction, closeSpecial);
      } },
    secondary: emblem && sacrifice ? { label: "Undo", onActivate: () => setSpecialDraft({
      kind: "emblem", revision: emblem.revision, index: emblem.index,
    }) } : { label: "Cancel", onActivate: closeSpecial },
  } : null;
  const declaring: CombatUi | null = combat.ui ?? damage ?? tableChoice?.ui ?? casting.ui ?? abilityTarget.ui ?? specialUi;
  const follow = `${tableView.kind === "seat" ? tableView.seatId : "table"}:${snapshot.throughEventSequence}:${dock.clearBottom}`;

  const pileView = pile
    ? browsePile(snapshot, pile, seatNames, casting.playable)
    : null;
  const inspected = inspectedHandle
    ? (objectByHandle.get(inspectedHandle) ?? null)
    : null;
  useEffect(() => {
    if ((inspectedHandle && !inspected) || (inspection?.role && !kingdomFace)) setInspection(null);
  }, [inspectedHandle, inspected, inspection, kingdomFace, setInspection]);
  const inspectedZoneType = inspected
    ? resolveObjectZoneType(snapshot, inspected)
    : null;
  const canStartAction =
    mayAct &&
    !activeDecision &&
    !source.chooseOpening &&
    !declaring &&
    !casting.activeSource;
  const canActivateManaForDecision =
    !watching &&
    !result &&
    !interrupted &&
    !source.chooseOpening &&
    !declaring &&
    !casting.activeSource &&
    canActivateManaDuringDecision(activeDecision ?? null);
  const canActivateMana = canStartAction || canActivateManaForDecision;
  const manaOnlyActivation = !canStartAction && canActivateManaForDecision;
  const decisionManaSources = useMemo(
    () =>
      canActivateManaForDecision || snapshot.visibleObjects.some(o => o.abilities.some(a => a.castMana?.length))
        ? availableBattlefieldManaSources(snapshot) : [],
    [canActivateManaForDecision, snapshot],
  );
  const manaChoices = colorChoices(activeDecision);
  useEffect(() => {
    if (!source.commandPending && !manaChoices) setManaOrigin(null);
  }, [source.commandPending, manaChoices]);
  const playableNow = (object: PlayerObject) =>
    canStartAction &&
    !source.commandPending &&
    canPlayNow(object, snapshot, casting.playable);
  // Both mouse buttons and keyboard inspection use this same action set.
  const availableActions = (inspected: PlayerObject) => {
    const zone = resolveObjectZoneType(snapshot, inspected);
    const staged = plan?.some(t => t.source === inspected.handle);
    const abilities = !canActivateMana || staged ? [] : manaOnlyActivation
      ? manaAbilitiesOnPermanent(inspected, snapshot)
      : inspectionAbilities(inspected, zone, snapshot.viewerSeatId).filter(ability =>
          !snapshot.actionOffers?.some(({ action }) =>
            action.kind === "activate-modal-ability" && action.source === inspected.handle &&
            action.ability === ability.handle));
    const special = canStartAction
      ? detectSpecialActions(inspected, zone, snapshot.viewerSeatId, snapshot)
          .filter(item => item.kind !== "play-land-with-entry-color" && item.kind !== "play-land-with-entry-reveal")
      : [];
    const dualLand = casting.playable.has(inspected.handle) &&
      snapshot.landPlayOffers?.includes(inspected.handle);
    if (dualLand) {
      special.push({ kind: "land-face", id: "land-face", label: "Play land face" });
    }
    if (canStartAction) {
      const faceUpAbilities = new Set<number>();
      for (const [index, { action }] of (snapshot.actionOffers ?? []).entries()) {
        if (action.kind === "activate-emblem") continue;
        if (("card" in action ? action.card : action.source) !== inspected.handle) continue;
        if (action.kind === "turn-face-up" && !action.selectedObjects?.length &&
            inspected.faceUpOptions?.some(o => o.ability === action.ability && o.xCount)) {
          if (faceUpAbilities.has(action.ability)) continue;
          faceUpAbilities.add(action.ability);
        }
        let label: string;
        switch (action.kind) {
          case "reveal-companion": label = "Reveal companion"; break;
          case "companion-put-into-hand": label = "Put companion into hand · {3}"; break;
          case "pay-to-ignore-static": label = "Pay to ignore ability"; break;
          case "augment": {
            const host = objectByHandle.get(action.host);
            if (!host) continue;
            label = `Augment ${objectName(host)}`;
            break;
          }
          case "activate-mana-for-player":
            label = `Give mana to ${seatNames.get(action.recipientSeatId) ?? "player"}`;
            break;
          case "activate-mana-with-cost-objects": {
            const ability = inspected.abilities.find(ab => ab.handle === action.ability);
            const names = action.objects.map(h => {
              const card = objectByHandle.get(h);
              return card ? objectName(card) : "permanent";
            });
            label = `${ability?.oracleText || ability?.label || "Add mana"} — ${names.join(", ")}`;
            break;
          }
          case "activate-hybrid-mana":
          case "activate-mana-with-payment":
          case "activate-mana-with-bundle": {
            const pay = "payment" in action
              ? "Pay " + formatFaceUpCost({ generic: "0", required: action.payment.spend }) : "";
            const ability = inspected.abilities.find(ab => ab.handle === action.ability);
            const effect = ability?.oracleText?.split(": ").at(-1);
            const add = "bundle" in action
              ? "Add " + formatFaceUpCost({ generic: "0", required: action.bundle.spend })
              : effect;
            label = [pay, add].filter(Boolean).join(" → ");
            break;
          }
          case "activate-modal-ability": {
            const ability = inspected.abilities.find(ab => ab.handle === action.ability);
            const lines = (ability?.oracleText ?? ability?.label ?? "").split("•").slice(1);
            label = action.modes.map(mode => {
              const text = lines[mode.mode]?.trim() || `Mode ${mode.mode + 1}`;
              return mode.target
                ? `${text} — ${targetLabel(mode.target, objectByHandle, seatNames, snapshot.stack)}`
                : text;
            }).join(" + ");
            break;
          }
          default: label = offeredSpecialActionLabel(action, inspected); break;
        }
        special.push({ id: `offered-${index}`, kind: "offered", label, action });
      }
    }

    return { abilities, special, dualLand, playable: playableNow(inspected) };
  };
  const inspectionOptions = inspected ? availableActions(inspected) : null;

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
        const tapSource = isMana && !obj.tapped && requiresSourceTap(ab);
        if (tapSource && live.canPlanMana && mayAct && !activeDecision &&
            obj.controllerSeatId === snapshot.viewerSeatId && mode.action.kind === "activate-mana") {
          const tap = basicTap(obj, ab.handle);
          if (tap) {
            if (plan && plan.length >= 32) {
              toast("Add the selected mana before tapping more lands.");
              return;
            }
            setManaDraft(current => {
              const taps = current?.key === manaKey ? current.taps : [];
              if (taps.length >= 32 || taps.some(t => t.source === tap.source)) return current;
              return { key: manaKey, taps: [...taps, tap] };
            });
            return;
          }
        }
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
        if (ab.activation?.targetPlans?.length || (ab.activation?.targets?.length && !mode.multi &&
            ab.activation.targets.every(target => reachableTarget(source, target, objectByHandle)))) {
          abilityTarget.start(obj, ab, inspection?.handle === obj.handle
            ? () => setInspection(inspection) : undefined);
          return;
        }
        setActionSheet({
          kind: "target",
          object: obj,
          ability: ab,
          multi: Boolean(mode.multi),
        });
        return;
      case "ninjutsu":
      case "creatures":
      case "untargeted-x":
      case "cycle-x":
      case "loyalty-x":
        abilityTarget.start(obj, ab, inspection?.handle === obj.handle
          ? () => setInspection(inspection) : undefined);
        return;
      case "cost-objects":
        setActionSheet({
          kind: "cost-objects",
          object: obj,
          ability: ab,
          needsTarget: mode.needsTarget,
        });
        return;
    }
  };

  const handleSpecialAction = (
    obj: PlayerObject,
    item: SpecialActionItem,
  ) => {
    if (!mayAct || source.commandPending || declaring || activeDecision) {
      return;
    }
    switch (item.kind) {
      case "offered":
        if (item.action.kind === "turn-face-up" && !item.action.selectedObjects?.length &&
            faceUpSteps(snapshot, obj, item.action.ability).length) {
          setSpecialDraft({ kind: "turn-face-up", revision: manaKey, handle: obj.handle,
            ability: item.action.ability, step: 0 });
          return;
        }
        void source.sendAction(item.action);
        return;
      case "land-face":
        castOrPlayObject(obj, null, true);
        return;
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
    asLand = false,
  ) => {
    if (!playableNow(obj)) return;
    if (!asLand && casting.playable.has(obj.handle)) {
      setCastOrigin(releasePos);
      casting.begin(obj.handle);
      return;
    }
    const zoneType = resolveObjectZoneType(snapshot, obj);
    if (isLandObject(obj) || snapshot.landPlayOffers?.includes(obj.handle)) {
      const special = detectSpecialActions(obj, zoneType, snapshot.viewerSeatId, snapshot);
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

  const trySingleAction = (obj: PlayerObject, rect?: DOMRect, fromPile = false): boolean => {
    if (!canActivateMana || source.commandPending || (!fromPile && modalBlockingShortcuts) ||
        effectiveFreeLook || previewView || pendingTappedHandles.has(obj.handle) ||
        plan?.some(t => t.source === obj.handle)) return false;
    const { abilities, special, playable } = availableActions(obj);
    if (abilities.length + special.length + Number(playable) !== 1) return false;
    const ability = abilities[0];
    if (ability) {
      // A legacy ability without a positive offer may still start a private
      // choice. Never send an unverified immediate command on a single click.
      if (!manaOnlyActivation && !isOfferedAbility(ability) &&
          classifyAbility(obj, ability).kind === "direct") return false;
      if (rect && ability.kind === "mana") setManaOrigin({ handle: obj.handle, rect, view: snapshot });
      activateAbility(obj, ability);
    } else if (special[0]) {
      if (special[0].kind !== "offered" && special[0].kind !== "land-face") return false;
      handleSpecialAction(obj, special[0]);
    } else {
      castOrPlayObject(obj, rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null);
    }
    return true;
  };

  // Combat and spell targeting own the click before inspection.
  const handleCardAction = (
    obj: PlayerObject,
    zoneKind: "hand" | "battlefield" | "command" | "exile",
    rect: DOMRect,
  ) => {
    if (declaring) {
      declaring.onCard(obj);
      return;
    }
    if (zoneKind !== "battlefield" && trySingleAction(obj, rect)) return;
    handleCardInspect(obj, rect);
  };

  // Dropping and clicking resolve the same legal actions. Only the origin differs.
  const [castOrigin, setCastOrigin] = useState<CastOrigin | null>(
    null,
  );
  const handleCardPlay = (
    obj: PlayerObject,
    releasePos?: CastOrigin,
  ) => {
    const rect = releasePos ? new DOMRect(releasePos.x, releasePos.y, 0, 0) : undefined;
    if (!trySingleAction(obj, rect)) handleCardInspect(obj, rect);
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

  // The dot clears only once the newest message has been on screen.
  const unreadChat = !chatOpen && hasUnseen(source.chat.messages, chatSeen);

  // Pause all gameplay shortcuts while a decision or overlay owns the input.
  const modalBlockingShortcuts =
    !tableReady ||
    interrupted ||
    !!releaseHeld ||
    !!manaChoices ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    Boolean(pileView) ||
    Boolean(inspection) ||
    Boolean(actionSheet) ||
    Boolean(casting.panel) ||
    Boolean(casting.modeChoice) ||
    Boolean(abilityTarget.panel) ||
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
    const passSeq = snapshot.throughEventSequence;
    lastAutoPassedSeqRef.current = passSeq;
    passInFlightRef.current = true;
    setPendingPass(true);
    setPriorityShortcuts((current) =>
      applyPriorityShortcut(current, { kind: "pass_or_resolve" }),
    );
    void source.sendAction({ kind: "pass" }).finally(() => {
      passInFlightRef.current = false;
      setPendingPass(false);
      // If the pass returned without advancing the table (e.g. dropped/retried),
      // surface the manual Pass button instead of hiding it behind a spent auto-pass.
      if (latestSeqRef.current === passSeq) {
        setFailedPassSeq(passSeq);
      }
    });
  }, [
    hasPriority,
    source,
    declaring,
    activeDecision,
    casting.dividing,
    snapshot.throughEventSequence,
  ]);

  const toggleSettings = () => {
    setChatOpen(false);
    setSettingsOpen(current => !current);
  };
  const toggleChat = () => {
    if (!chatOpen && result) setResultRaised(false);
    setChatOpen(!chatOpen);
  };
  const inspectFocused = (handle: string) => {
    if (objectByHandle.has(handle)) setInspection({ handle });
  };
  const runPriority = (command: PriorityShortcutCommand) => {
    if (command.kind === "pass_or_resolve") {
      if (plan && !declaring && !casting.activeSource && !abilityTarget.ui) addMana();
      else handlePassPriority();
    } else if (command.kind === "undo_mana") {
      // Keep the saved v1 binding ID. Only local, unsubmitted selections can be undone.
      if (source.commandPending || interrupted) return;
      if (declaring) railActions(declaring).undo?.();
      else if (abilityTarget.ui) abilityTarget.cancel();
      else if (casting.activeSource) casting.cancel();
      else if (plan) undoTap();
      else clearTabletopFocus();
    } else {
      setPriorityShortcuts(current => applyPriorityShortcut(current, command));
    }
  };
  const onControlKey = (event: KeyboardEventLike) => {
    if (!tableReady || isGamepadCaptureActive()) return false;
    if (settingsOpen) {
      const action = resolveControlKey(matchControls, SETTINGS_ACTIONS, event);
      if (action === "toggle_settings") {
        toggleSettings();
        return true;
      }
      return action !== null && navigateMenu(action, toggleSettings);
    }
    if (modalBlockingShortcuts || effectiveFreeLook || previewView) return false;
    const table = resolveControlKey(matchControls, TABLE_ACTIONS, event);
    if (table === "toggle_settings") toggleSettings();
    else if (table === "toggle_chat") toggleChat();
    else if (table === "inspect_focused") return inspectFocusedTabletopCard(inspectFocused);
    else {
      if (watching || chatOpen) return false;
      const command = resolvePriorityShortcut(event, { controls: matchControls });
      if (!command) return false;
      runPriority(command);
    }
    return true;
  };
  // Renders (including timer ticks) must not interrupt a held modifier chord.
  const keyHandler = useRef(onControlKey);
  keyHandler.current = onControlKey;
  useEffect(() => listenForControlKeys(event => keyHandler.current(event)), []);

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
    disabled: !tableReady || watching || chatOpen || effectiveFreeLook || !!previewView,
    modalOpen: modalBlockingShortcuts,
    settingsOpen,
    onInspectCard: inspectFocused,
    onPriorityCommand: runPriority,
    onToggleSettings: toggleSettings,
    onToggleChat: toggleChat,
    onCloseOverlay: () => {
      if (conceding === "asking") {
        setConceding("closed");
      } else if (settingsOpen) {
        setSettingsOpen(false);
      } else if (leaveOpen) {
        setLeaveOpen(false);
      } else if (leavingMatch) {
        setLeavingMatch(false);
      } else if (specialUi) {
        closeSpecial();
      } else if (actionSheet) {
        setActionSheet(null);
      } else if (inspection) {
        setInspection(null);
      } else if (pile) {
        setPile(null);
      } else if (chatOpen) {
        setChatOpen(false);
      }
    },
  });

  // Keep the prompt hidden while the automatic pass is in flight.
  const topStackItem = snapshot.stack.at(-1);
  const autoPass = !plan && !modalBlockingShortcuts && !casting.activeSource &&
    !source.commandError && failedPassSeq !== snapshot.throughEventSequence &&
    !previewView && !effectiveFreeLook &&
    shouldAutoPassPriority(priorityShortcuts, {
      hasPriority,
      hasPriorityAction: snapshot.hasPriorityAction,
      stackTopSourceKey: topStackItem?.sourceObject ?? topStackItem?.handle ?? null,
      opponentActedOnStack: !!topStackItem &&
        topStackItem.controllerSeatId !== snapshot.viewerSeatId,
      blockersRequired: Boolean(declaring),
      mandatoryChoicePending: Boolean(activeDecision || casting.dividing || pendingLand),
      currentPhaseKey: snapshot.turn?.phase ?? null,
      currentStepKey: snapshot.turn?.step ?? null,
    });

  // Clear any spent or failed auto-pass guard when the live stream reconnects
  // so Yield EOT (F6) resumes smoothly without stranding the Pass button.
  useEffect(() => {
    if (source.connectionState === "live") {
      lastAutoPassedSeqRef.current = null;
      setFailedPassSeq(null);
    }
  }, [source.connectionState]);

  useEffect(() => {
    if (source.connectionState !== "live" || !autoPass || pendingPass || source.commandPending || passInFlightRef.current ||
        lastAutoPassedSeqRef.current === snapshot.throughEventSequence) return;
    handlePassPriority();
  }, [autoPass, handlePassPriority, pendingPass, source.commandPending, source.connectionState, snapshot.throughEventSequence]);

  const shortcutLabel = (id: "toggle_full_control" | "cancel_yields" | "toggle_smart_yield_eot") => {
    const binding = matchControls.bindings[id];
    const pad = controllers[0];
    const family = matchControls.gamepadGlyphOverride === "auto"
      ? pad?.family ?? "xbox" : matchControls.gamepadGlyphOverride;
    return [
      binding.keyboard && formatKeyBinding(binding.keyboard),
      pad && binding.gamepad && formatGamepadBinding(binding.gamepad, family),
    ].filter(Boolean).join(" / ");
  };
  const fullControlKey = shortcutLabel("toggle_full_control");
  const cancelKey = shortcutLabel("cancel_yields");
  const priorityStatusNote = priorityShortcuts.fullControl
    ? fullControlKey ? `Full Control (${fullControlKey})` : "Full Control"
    : priorityShortcuts.holdFullControlOnce
      ? "Full Control (next action)"
      : priorityShortcuts.yieldMode !== "none"
        ? (priorityShortcuts.yieldMode === "hard_eot" ? "Hard Yield EOT" : "Yield EOT") +
          (cancelKey ? ` (${cancelKey} to cancel)` : "")
        : null;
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

  const content = (
    <DecisionConnection value={ended ? "ended" : interrupted ? "reconnecting" : "live"}>
      <GameExperience
        source={source}
        snapshot={snapshot}
        room={room}
        title={source.formatName}
        subtitle={
          source.isSingleGame === false && source.series
            ? `Game ${source.series.gameNumber}`
            : ""
        }
        faceOf={rawArtFor}
        reconstructed={reconstructed}
        view={gameView}
        camera={camera}
        cameraDisabled={modalBlockingShortcuts}
        ready={tableReady}
        setReady={setTableReady}
        onLeave={handleLeaveTable}
        inspected={inspected}
        pileView={pileView}
        trayHeight={dock.trayHeight}
        clearBottom={dock.clearBottom}
        handRightInset={dock.handRightInset}
        play={{
          stack: {
            pending: casting.pending,
            activationPayment: activationPayment,
            previewTargets: tableChoice?.previewTargets,
            castOrigin: castOrigin,
            targets:
              casting.stackTargets.size > 0
                ? { ids: casting.stackTargets, choose: casting.chooseStack }
                : (tableChoice?.stack ?? abilityTarget.stack),
            locked:
              (!!tableChoice && !tableChoice.individualCards) || casting.ui !== null || abilityTarget.ui !== null || !!specialUi || !!releaseHeld,
            suspended: !!releaseHeld || !!manaChoices,
            casting: !!(casting.sourceFace || abilityTarget.sourceFace),
          },
          onPileTarget: (object, rect) => declaring
            ? declaring.onCard(object)
            : trySingleAction(object, rect, true),
          combat: { lines: declaring?.lines ?? combat.confirmed },
          previewDisabled: Boolean(declaring || effectiveFreeLook || modalBlockingShortcuts),
          tableNames: shownNames,
          tableSnapshot,
          seatMarks: declaring?.seatMarks,
          gameEnded: Boolean(result),
          onSeat: (seatId) => declaring?.onSeat(seatId),
          playerExtras: (viewingOtherSeat || (hasOpeningHand && !presentingHand)) && !result && (
            <div className={overlay.returnSeatWrap} data-return-seat="">
              <button
                type="button"
                className={overlay.returnSeatButton}
                onClick={() => camera.visit({ kind: "seat", seatId: snapshot.viewerSeatId })}
              >
                {hasOpeningHand ? "Return to opening hand" : "Return to your board"}
              </button>
            </div>
          ),
          table: {
            prepared,
            openingFrame: openingFrame && !previewView,
            marks: marked
              ? new Map([[marked, "gold" as const]])
              : declaring?.marks,
            castOffers: source.castOffers,
            attackers: attacks,
            canActivate: canActivateMana && !source.commandPending,
            isPlayable: playableNow,
            presentingHand: presentingHand,
            handTucked: casting.prompt !== null || declaring !== null,
            targetingActive: casting.prompt !== null || declaring !== null,
            individualCards: tableChoice?.individualCards,
            hiddenHandHandle: casting.activeSource ?? abilityTarget.sourceFace?.source ?? null,
            pendingLand: source.commandPending ? pendingLand : null,
            targetableSeats: casting.ui ? casting.targetSeats : declaring?.offeredSeats,
            targetedSeats: casting.ui
              ? new Set(casting.lockedTargets.flatMap((t) => (t.kind === "seat" ? [t.seatId] : [])))
              : declaring
                ? new Set(
                    [...declaring.seatMarks.entries()]
                      .filter(([, mark]) => mark === "assigned")
                      .map(([seatId]) => seatId),
                  )
                : undefined,
            onTargetSeat: casting.ui
              ? casting.chooseSeat
              : declaring
                ? (seatId) => void declaring.onSeat(seatId)
                : undefined,
            cameraCue: effectiveCameraCue,
            freeLook: effectiveFreeLook,
            onMetrics: showDevPerfHud ? setSceneMetrics : undefined,
            onSceneHandle: handleSceneHandle,
            onCard: handleCardAction,
            onActivatePermanent: trySingleAction,
            onCardPlay: handleCardPlay,
            kingdomFace,
            onRollPlanarDie: snapshot.planechase?.canRoll && !watching && !result &&
              canStartAction && !source.commandPending && !interrupted
              ? () => source.sendAction({ kind: "roll-planar-die" }) : undefined,
            onHoldingChange: holdingChanged,
            onCancelTargeting: specialUi ? closeSpecial : abilityTarget.ui
              ? abilityTarget.cancel
              : casting.activeSource
                ? casting.cancel
                : undefined,
          },
          inspect: {
            hasPriority: canActivateMana,
            abilities: inspectionOptions?.abilities ?? [],
            commandPending: source.commandPending,
            canCastOrPlay: inspectionOptions?.playable ?? false,
            castOrPlayLabel: inspectionOptions?.dualLand ? "Cast spell face" : inspected ? castPlayLabel(
              inspected, inspectedZoneType, snapshot.castOffers?.find(offer => offer.source === inspected.handle)?.costOptions,
            ) : "Cast",
            onCastOrPlay: (obj) => {
              setPile(null);
              castOrPlayObject(obj, null);
            },
            specialActions: inspectionOptions?.special ?? [],
            onSpecialAction: (obj, action) => {
              setPile(null);
              handleSpecialAction(obj, action);
            },
            onActivateAbility: (obj, ability) => {
              if (ability.kind === "mana" && inspection?.rect)
                setManaOrigin({ handle: obj.handle, rect: inspection.rect, view: snapshot });
              setPile(null);
              activateAbility(obj, ability);
            },
          },
        }}
        leading={
          <>
            <button
              type="button"
              className={hud.circleHudAction}
              aria-label="Settings"
              aria-expanded={settingsOpen}
              onClick={toggleSettings}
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
              onClick={toggleChat}
            >
              <Comments size={ICON} aria-hidden="true" />
              {unreadChat && (
                <NotificationDot size="md" placement="corner" className={hud.unreadChatDot} />
              )}
            </button>
          </>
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
                    const activatable = isActivatableEmblem(emblem) && emblemActions(snapshot, idx).length > 0;
                    return (
                      <button
                        key={`emblem:${idx}:${emblem.kind}`}
                        type="button"
                        className={s.zonePill}
                        disabled={
                          !activatable ||
                          !mayAct ||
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
                            !mayAct ||
                            source.commandPending ||
                            Boolean(declaring) ||
                            Boolean(activeDecision)
                          ) {
                            return;
                          }
                          setSpecialDraft({ kind: "emblem", revision: manaKey, index: idx });
                        }}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>
              )}
            <div className={s.sideDecisions}>
              {!result && heartbeat.isWarning && (!snapshot.turn || (activeDecision && !declaring)) && (
                <span className={hud.bottomHudStatus} data-tone="warning" role="status">
                  {heartbeat.label}
                </span>
              )}
              {!result && !snapshot.turn && !activeDecision && !previewHand && !source.chooseOpening && !heartbeat.isWarning && (
                <>
                  <span className={hud.bottomHudStatus} role="status">
                    {heartbeat.status === "live" ? "Waiting for opening decisions…" :
                      heartbeat.status === "ended" ? "Table connection ended" : heartbeat.label}
                  </span>
                  {heartbeat.status === "ended" && (
                    <ActionButton
                      treatment="compact-form"
                      onClick={() =>
                        source.reconnect
                          ? source.reconnect()
                          : window.location.reload()
                      }
                    >
                      Reconnect
                    </ActionButton>
                  )}
                </>
              )}
              {source.chooseOpening && !activeDecision && !result && (
                <DecisionStage
                  title="Choose play or draw"
                  choices={[{id:"play", label:"Play first"}, {id:"draw", label:"Draw first"}]}
                  pending={source.commandPending || interrupted}
                  onChoose={(id) => void source.chooseOpening?.(id === "play")}
                />
              )}
              {activeDecision && !manaChoices && !openingHand && !declaring && !casting.dividing && (
                casting.panel ?? <DecisionPanel
                  snapshot={snapshot}
                  prints={prints}
                  stack={snapshot.stack}
                  faceByName={source.faceByName}
                  subjectFace={activeDecision.subjectLabel ? source.faceByName?.get(activeDecision.subjectLabel) : undefined}
                  key={activeDecision.decision}
                  decision={activeDecision}
                  faceOf={artFor}
                  artCropFaceOf={rawArtFor}
                  search={source.searchChoices}
                  onMark={(handle) => setDecisionMark(handle ? { id: activeDecision.decision, handle } : null)}
                  objects={objectByHandle}
                  seatNames={seatNames}
                  pool={(viewerPlayer?.manaPool ?? []).map((mana) => ({
                    color: mana.color,
                    amount: Number(mana.amount),
                  }))}
                  manaSources={decisionManaSources}
                  onCastDuringSearch={offer => {
                    if (source.commandPending || interrupted) return;
                    void source.sendAction({
                      kind: "cast-untargeted", source: offer.source, payment: offer.payment,
                    });
                  }}
                  onActivateMana={(sourceHandle, abilityHandle) => {
                    if (source.commandPending || interrupted) return;
                    const rect =
                      typeof window !== "undefined"
                        ? new DOMRect(window.innerWidth / 2, window.innerHeight / 2, 0, 0)
                        : new DOMRect(0, 0, 0, 0);
                    setManaOrigin({ handle: sourceHandle, rect, view: snapshot });
                    void source.sendAction(buildActivateManaAction(sourceHandle, abilityHandle));
                  }}
                  pending={source.commandPending || interrupted}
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
                  onReturn={() => { setChatOpen(false); setResultRaised(true); }}
                  result={result}
                  series={series}
                />
              )
            ) : snapshot.turn && (!activeDecision || declaring) && !casting.modeChoice && !actionSheet && !source.chooseOpening ? (
              <TurnPhaseRail
                controls={declaring?.controls ?? abilityTarget.controls ?? casting.controls ?? (casting.prompt?.kind === "payment" ?
                  <div className={hud.castControl}><span>Pay</span><CastPrice cost={casting.prompt.cost} /></div> : null)}
                phase={snapshot.turn?.phase ?? null}
                step={snapshot.turn?.step ?? null}
                stops={priorityShortcuts.stops}
                onToggleStop={(stopKey) =>
                  setPriorityShortcuts((current) =>
                    togglePhaseStop(current, stopKey),
                  )
                }
                watching={watching}
                onLeave={watching ? handleLeaveTable : undefined}
                waitingLabel={
                  watching
                    ? "Watching"
                    : !declaring && !source.chooseOpening && heartbeat.status === "live"
                      ? priorityWaitLabel(snapshot, seatNames)
                      : null
                }
                skipActive={priorityShortcuts.yieldMode !== "none"}
                skipShortcut={priorityShortcuts.yieldMode !== "none" ? cancelKey : shortcutLabel("toggle_smart_yield_eot")}
                skipDisabled={Boolean(
                  interrupted ||
                    declaring ||
                    releaseHeld ||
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
                  interrupted
                    ? heartbeat.status === "ended"
                      ? {
                          label: "Reconnect",
                          onActivate: () =>
                            source.reconnect
                              ? source.reconnect()
                              : window.location.reload(),
                        }
                      : { label: "Reconnecting…", disabled: true, onActivate: () => {} }
                    : watching
                    ? { label: "Leave table", onActivate: handleLeaveTable }
                    : releaseHeld
                      ? { label: "Cancel", cancelOnly: true, onActivate: releaseHeld }
                    : declaring
                      ? declaring.primary
                      : plan
                        ? { label: "Add mana", pending: source.commandPending, onActivate: addMana }
                      : hasPriority && !(autoPass && pendingPass) && !activeDecision && !source.chooseOpening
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
                secondary={interrupted || releaseHeld ? null : declaring ? declaring.secondary
                  : plan ? { label: "Undo", disabled: source.commandPending, onActivate: undoTap } : null}
                skip={interrupted || releaseHeld ? null : declaring?.skip}
                status={
                  heartbeat.status !== "live"
                    ? heartbeat.isWarning ? "Connection lost. Waiting for the table…" : heartbeat.label
                    : releaseHeld
                      ? "Release to play"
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
        {activeDecision && manaChoices ? (
          <PermanentActions
            key={activeDecision.decision}
            source={manaOrigin?.handle ?? null}
            origin={manaOrigin?.rect ?? null}
            follow={follow}
            pending={source.commandPending || interrupted}
            actions={{ kind: "color", options: manaChoices, choose: (option) =>
              void source.sendAction({ kind: "choose", decision: activeDecision.decision, response: { kind: "option", option } }) }}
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
        <AnimatePresence>
          {hasOpeningHand && (arrived || (dealing && deal)) && (
            <OpeningHand
              firstSeatId={source.opening?.firstSeatId}
              firstName={source.opening?.firstSeatId ? seatNames.get(source.opening.firstSeatId) : undefined}
              viewerSeatId={snapshot.viewerSeatId}
              prints={prints}
              hidden={!presentingHand}
              key={choosingCompanion || openingHand?.kind === "bottom" ? openingHand?.decision : "opening"}
              decision={openingHand}
              deal={!choosingCompanion && !!deal}
              backUrl={deal?.back}
              fastMode={preferences.spikeFastMode}
              choosingCompanion={choosingCompanion}
              revealedCompanions={snapshot.visibleObjects.filter(o => o.revealedCompanion)}
              seatNames={seatNames}
              kingdomFace={choosingCompanion ? undefined : kingdomFace}
              inspectRole={rect => setInspection({ role: true, rect })}
              cards={choosingCompanion ? companionCards : objectsIn(zoneByType.viewerHand)}
              pending={!arrived || source.commandPending || interrupted}
              faceOf={artFor}
              inspect={handleCardInspect}
              answer={(response) => {
                if (openingHand) void source.sendAction({
                  kind: "choose", decision: openingHand.decision, response,
                });
              }}
            />
          )}
        </AnimatePresence>
        <ManaFlight player={viewerPlayer} origin={manaOrigin} fast={preferences.spikeFastMode} />
        {damage && !damage.status && (
          <div className={s.damageHeader}><DamageSources sources={damage.sources} /></div>
        )}
        <DamagePills
          pills={damage?.pills ?? casting.pills}
          // A spell's shares stand above their cards, as approved (DC-02).
          prefer={damage ? "under" : "over"}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        <CastSource
          view={casting.sourceFace ?? abilityTarget.sourceFace}
          activating={!!abilityTarget.sourceFace}
          stackCount={snapshot.stack.filter(entry => !entry.awaitingPayment).length}
          fastMode={preferences.spikeFastMode}
          showCursorArrow={tableChoice?.castingTargets?.cursor ?? casting.showCursorArrow}
          lockedTargets={tableChoice?.castingTargets?.locked ?? casting.lockedTargets}
          castOrigin={castOrigin}
          follow={follow}
          clearBottom={dock.clearBottom}
        />
        {result && (
          <GameEndBand
            formatName={source.formatName}
            faceByName={source.faceByName}
            prints={prints}
            open={bandShown}
            result={result}
            series={series}
            onView={() => setResultRaised(false)}
            onLeave={source.onLeave}
          />
        )}
        <TableChat
          open={chatOpen}
          fastMode={preferences.spikeFastMode}
          matchId={source.matchId}
          humanOpponents={source.humanOpponents}
          seatNames={source.seatNames}
          messages={source.chat.messages}
          statusEvents={source.chat.statusEvents}
          send={source.chat.send}
          watching={watching}
          draft={chatDraft}
          setDraft={setChatDraft}
          onSeen={seeChat}
          onClose={() => setChatOpen(false)}
        />
      </GameExperience>

      <ModeChoice choice={casting.modeChoice} />
      <MatchSettings
        open={settingsOpen}
        fullControl={watching || result ? undefined : {
          enabled: priorityShortcuts.fullControl,
          shortcut: fullControlKey,
          toggle: () => setPriorityShortcuts((current) =>
            applyPriorityShortcut(current, { kind: "toggle_full_control" }),
          ),
        }}
        developerSource={watching || result ? undefined : source}
        onClose={() => setSettingsOpen(false)}
        rooms={availableRooms}
        roomChoice={room.choice}
        onRoomChange={watching || result ? undefined : room.select}
        onConcede={
          watching || result || interrupted
            ? undefined
            : () => {
                setSettingsOpen(false);
                setConceding("asking");
              }
        }
        onLeave={
          watching && !result
            ? () => {
                setSettingsOpen(false);
                source.onLeave();
              }
            : undefined
        }
      />
      <ConcedeConfirmation
        open={conceding !== "closed" && !result && !watching}
        pending={conceding === "sending"}
        failed={conceding === "failed"}
        seatCount={snapshot.players.length}
        isTeamGame={snapshot.players.some((player) => player.teamId !== undefined)}
        onCancel={() => {
          // Back to the settings it came from, with every choice kept.
          setConceding("closed");
          setSettingsOpen(true);
        }}
        onConfirm={() => {
          if (interrupted) {
            setConceding("failed");
            return;
          }
          setConceding("sending");
          void source.sendAction({ kind: "concede" });
        }}
      />

      {abilityTarget.panel}
      <ActionSheet
        faceOf={artFor}
        request={actionSheet}
        snapshot={snapshot}
        seatNames={seatNames}
        pending={source.commandPending || interrupted}
        onSubmit={(action) => void source.sendAction(action, () => setActionSheet(null))}
        onClose={() => setActionSheet(null)}
      />

      {/* Leave / Concede confirmation */}
      <ConfirmationDialog
        open={leaveOpen}
        appearance="match"
        title="Leave match?"
        description="Conceding ends the current game for your seat."
        confirmLabel="Concede & leave"
        tone="danger"
        cancelLabel="Stay at table"
        onCancel={() => setLeaveOpen(false)}
        onConfirm={() => {
          setLeaveOpen(false);
          void source.sendAction({ kind: "concede" }, source.onLeave);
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
    </DecisionConnection>
  );
  return (
    <div className={tableMotion.live} data-table-ready={tableReady && !preferences.spikeFastMode}>
      {content}
    </div>
  );
}

export function MatchPage({ source }: { source: MatchSource }): ReactElement {
  const navigate = useNavigate();
  const reserved = source.status === "opening" ? source : null;
  const game = source.status === "ready" ? source : null;
  const { opening, matchId } = useTableOpening(source);
  const [canceledGame, setCanceledGame] = useState<string | null>(null);
  const matchTabTitle = useMemo(() => {
    const viewerSeatId = reserved?.viewerSeatId ?? game?.snapshot.viewerSeatId ?? null;
    const formatName = (reserved?.formatName ?? game?.formatName)?.trim() || "";
    const seats = game
      ? game.snapshot.players.map((p) => ({
          seatId: p.seatId,
          name: game.seatNames.get(p.seatId)?.trim() || "",
        }))
      : opening
        ? opening.seats.map((seat) => ({
            seatId: seat.seatId,
            name: seat.name?.trim() || "",
          }))
        : [];
    const opponents = seats
      .filter((seat) => seat.seatId !== viewerSeatId)
      .map((seat) => seat.name)
      .filter(Boolean);
    if (seats.length === 2 && opponents.length === 1) {
      return `vs ${opponents[0]}`;
    }
    if (formatName) {
      return seats.length > 2 ? `${formatName} (${seats.length}p)` : formatName;
    }
    return null;
  }, [reserved, game, opening]);
  usePageTitle(matchTabTitle);
  if (source.status === "canceled" || (canceledGame && canceledGame === opening?.gameId)) {
    const leave = source.status === "canceled" ? source.onLeave : reserved?.onLeave;
    return (
      <section className={s.emptyShell} aria-label="Table canceled">
        <EmptyState
          illustration="tables"
          title="Table canceled. Not everyone loaded within two minutes."
          action={<ActionButton onClick={leave ?? (() => void navigate("/open-play/tables"))}>Back</ActionButton>}
        />
      </section>
    );
  }
  if (source.status === "loading" || (opening && matchId && (reserved || game))) {
    const seatNames = reserved?.seatNames ?? game?.seatNames;
    const presentation = {
      title: reserved?.formatName ?? game?.formatName,
      structure: reserved?.structure,
      ...(seatNames ? { seatNames } : {}),
      seatBadges: reserved?.seatBadges ?? game?.seatBadges,
      viewerSeatId: reserved?.viewerSeatId ?? game?.snapshot.viewerSeatId,
    };
    const loader = <MatchLoadingScreen opening={opening} {...presentation} />;
    return (
      <RequiredRoom
        pending={!opening || !matchId}
        seed={matchId ?? undefined}
        seatCount={opening?.seats.length}
        loading={loader}
        onBack={reserved?.onLeave ?? game?.onLeave ?? (() => void navigate("/open-play/tables"))}
      >
        {room => !opening ? loader : (
          <OpeningTable key={opening.gameId} room={room} opening={opening}
            {...presentation} refresh={reserved?.refresh} onCanceled={setCanceledGame}>
            {game ? (renderer, onBoardReady, arrived, dealing) => (
              <LiveMatch source={game} room={room} prepared={renderer}
                onBoardReady={onBoardReady} arrived={arrived} dealing={dealing} />
            ) : null}
          </OpeningTable>
        )}
      </RequiredRoom>
    );
  }
  if (source.status === "idle") {
    return (
      <section className={s.emptyShell} aria-label="No active match">
        <EmptyState title="No active match" action={<ActionButton onClick={() => void navigate("/open-play/tables")}>Tables</ActionButton>} />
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
              <ActionButton
                onClick={() => {
                  const id = new URLSearchParams(window.location.search).get("match");
                  if (id) {
                    try {
                      window.sessionStorage.setItem(`spellwake:unavailable-match:${id}`, "1");
                    } catch {
                      // Ignore private-mode storage errors.
                    }
                  }
                  void navigate("/open-play/tables");
                }}
              >
                Tables
              </ActionButton>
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
