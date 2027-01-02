import { attackCostPayment, resolutionPool } from "../../match/decision-drafts";
import { decisionManaCost } from "../../match/decision-mana";
import { usePaymentRail } from "./use-payment-rail";
import { useDecisionHistory } from "./use-decision-history";
import { visibleFaceUrl, visiblePrint } from "../../match/match-prints";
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
import { useAtomValue, useSetAtom } from "jotai";
import { matchmakingMusic } from "../../audio/matchmaking-music";
import { usePageTitle } from "../../atoms/page-title";
import {
  parseHarnessScreenshotRequest,
  registerWindowSceneHarness,
  type CameraEventCue,
  type LiveMatchSceneHandle,
  type LivePhysicalOpeningHandDrag,
  type LivePhysicalOpeningHandState,
  type LiveSceneCard,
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
import {
  createTrackedObjectInspectionState,
  resolveTrackedObjectInspection,
} from "../../match/inspection-continuity";
import type { CompositedTriggerCardSpec } from "./trigger-card-spec";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type { MatchActionCommand, MatchSource, ReadyMatch } from "../../match/match-sources";
import {
  DOCK_MARGIN,
  handShownHeight,
} from "../../match/table-model";
import { castOriginAtRelease, type CastOrigin } from "../../match/stack-layout";
import {
  applyManaInputValues,
  completeObjectCostAction,
  groupActionOffers,
  manaOutputStep,
  manaPaymentStep,
  objectCostSummary,
  objectCostView,
  offerObjectCostSteps,
} from "../../match/mana-allocation";
import { followDecisionRead } from "../../match/decision-read";
import { useCombat, type CombatUi } from "./combat";
import {
  ModeChoice,
  useCasting,
} from "./casting";
import { DamagePills, useDamage } from "./damage";
import { ManaFlight } from "./ManaFlight";
import { currentObject } from "../../match/automatic-payment";
import { evaluateConnectionHeartbeat } from "../../match/connection-heartbeat";
import { concedeAndLeave } from "../../match/leave-table";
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
  useDeveloperScene,
  hasUnseen,
  isDeveloperToolsEnabled,
} from "../../match/table-panels";
import { RequiredRoom, type TableRoom } from "./RequiredRoom";
import { CastAmount, CastPrice, ManaAllocation } from "./CastSteps";
import { useManaQuote } from "./useManaQuote";

import { decisionOwners, usesWorkspace, type DedicatedDomain } from "../../match/decision-routing";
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
import { useTableChoice } from "./use-table-choice";
import { TurnPhaseRail } from "./TurnPhaseRail";
import {
  MAX_STAGED_TAPS,
  flushStagedTap,
  previewStagedTaps,
  requiresCommittedManaBeforeDraft,
  stageableManaTap,
  validStagedTaps,
  withoutStagedTap,
  type StagedManaTap,
} from "../../match/staged-mana";
import { railActions } from "../../match/combat-actions";
import { GameEndBand, GameEndPanel } from "./GameEnd";
import {
  availableBattlefieldManaSources,
  offeredManaSources,
  buildActivateManaAction,
  buildCastFaceDownAction,
  buildDiscardSpecialAction,
  buildForetellAction,
  buildPlayLandAction,
  buildPlotAction,
  buildSuspendAction,
  buildTurnFaceUpAction,
  canActivateManaDuringDecision,
  searchCastAction,
  decisionPayer,
  castPlayLabel,
  classifyAbility,

  projectedActivatableAbilities,
  isOfferedPlayable,
  mayActWithPriority,
  isOfferedAbility,
  offeredSpecialActionLabel,
  formatFaceUpCost,
  manaAbilitiesOnPermanent,
  requiresSourceTap,
  emblemActions,
  faceUpSteps,
  isActivatableEmblem,
  isLandObject,

  priorityWaitLabel,
  resolveObjectZoneType,
  type DecisionManaSource,
  type SpecialActionItem,
} from "../../match/action-wiring";
import {
  resolveDeckSleeve,
  resolveSleeve3DSpec,
} from "../../cosmetics/sleeve-catalog";
import { resolveSleeveFinish } from "../../cosmetics/card-backs";
import { wearTierOf } from "../../cosmetics/wear-effects";
import { browsePile } from "../../match/browsed-pile";
import * as overlay from "./card-overlays.css";
import * as hud from "./match-hud.css";
import * as s from "./match.css";
import * as tableMotion from "./table-motion.css";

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
  movementFrame,
  decision,
  stack,
  subjectFace,
  manaOriginHandle,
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
  movementFrame?: ReadyMatch["movementFrame"] | undefined;
  stack: ReadyMatch["snapshot"]["stack"];
  subjectFace: string | undefined;
  manaOriginHandle?: string | null | undefined;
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
  onActivateMana?: ((source: DecisionManaSource) => void) | undefined;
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

  const triggerFace = (
    name: string,
    effect?: string,
    handle?: string,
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

  const choiceFaceForObject = (
    object: PlayerObject | undefined,
    fallbackName: string,
  ) => {
    if (!object || object.identity.kind !== "known") {
      return { name: fallbackName, faceDown: true };
    }
    const print = visiblePrint(prints, object);
    const isTransformed = Boolean(object.transformFace?.backFaceUp);
    return {
      name: objectName(object),
      src: faceOf(object),
      backFaceUrl: print?.backUrl
        ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
        : undefined,
      visualId: movementFrame?.objectVisualIds.get(object.handle),
      sourceHandle: object.handle,
      print: print?.treatment,
      rulesText: object.identity.characteristics.rulesText,
    };
  };

  const subjectObject =
    (decision.sectorSubject ? objects.get(decision.sectorSubject) : undefined) ??
    (decision.castingSource ? objects.get(decision.castingSource) : undefined) ??
    (decision.kind === "mana-color" && manaOriginHandle
      ? objects.get(manaOriginHandle)
      : undefined) ??
    (decision.subjectLabel
      ? [...objects.values()].find(
          (object) =>
            object.identity.kind === "known" &&
            objectName(object) === decision.subjectLabel &&
            object.controllerSeatId === snapshot.viewerSeatId,
        ) ??
        [...objects.values()].find(
          (object) =>
            object.identity.kind === "known" &&
            objectName(object) === decision.subjectLabel,
        )
      : undefined);
  const face =
    subjectObject && subjectObject.identity.kind === "known"
      ? {
          ...choiceFaceForObject(subjectObject, decision.subjectLabel || objectName(subjectObject)),
          ...(decision.subjectLabel && !/^mana ability$/i.test(decision.subjectLabel.trim())
            ? { name: decision.subjectLabel }
            : {}),
        }
      : decision.subjectLabel
        ? { name: decision.subjectLabel, src: subjectFace }
        : null;

  if (usesWorkspace(d))
    return (
      <DecisionAnswer
        domain={d}
        objects={objects}
        prints={prints}
        subjectFace={subjectFace}
        subjectCardFace={face}
        faceByName={faceByName}
        decision={decision}
        faceOf={(handle) => {
          const object = objects.get(handle);
          if (object?.identity.kind !== "known") return null;
          const zone = resolveObjectZoneType(snapshot, object);
          return {
            ...choiceFaceForObject(object, objectName(object)),
            inHand: zone === "hand" && object.ownerSeatId === snapshot.viewerSeatId,
            inspectedLibraryCard: zone === "library" && d.kind === "prompt-choice" &&
              d.prompt.kind === "objects" && d.prompt.candidates.includes(handle),
          };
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
        seatNameOf={(seatId) => {
          const name = seatNames.get(seatId)?.trim();
          if (name) return name;
          const index = snapshot.players.findIndex((player) => player.seatId === seatId);
          return index < 0 ? "Player" : `Player ${index + 1}`;
        }}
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
          face={face}
          choices={d.options.map(({ handle, label }) => ({ id: handle, label }))}
          pending={pending}
          onChoose={(option) => onChoose({ kind: "option", option })}
        />
      );
    }
    return <DecisionOptions subjectFace={subjectFace} subjectCardFace={face} decision={decision} domain={d} search={search} pending={pending} onChoose={onChoose} />;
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
        {...(max > 1 && { onUndo: undoHandles })}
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
                cardKey={handle}
                orderPosition={i}
                hand={hand ? { slot: i, count: d.objects.length } : undefined}
                face={choiceFaceForObject(obj, name)}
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
        cardFace={(handle) =>
          choiceFaceForObject(objects.get(handle), "Face-down card")
        }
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
    <span className={hud.bottomHudStatus} role="status">
      Waiting for {missing.kind.replaceAll("-", " ")} controls…
    </span>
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
  const [manaDraft, setManaDraft] = useState<{ key: string; taps: StagedManaTap[] } | null>(null);
  const manaKey = JSON.stringify([incomingSnapshot.basis, incomingSnapshot.viewerSeatId]);
  const plan = manaDraft?.key === manaKey && live.connectionState === "live" &&
    !live.result && !incomingSnapshot.decisions.length &&
    mayActWithPriority(incomingSnapshot) &&
    validStagedTaps(incomingSnapshot, manaDraft.taps) ? manaDraft.taps : null;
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
  const undoTap = (handle?: string) => setManaDraft(current => {
    if (!current || current.key !== manaKey) return current;
    const taps = withoutStagedTap(current.taps, handle);
    return taps.length ? { ...current, taps } : null;
  });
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

  const gameView = useGameView(snapshot, { spectating: false, beforePile: () => setChatOpen(false) });
  const { view, entryView, setView, tableView, previewView, inspection, setInspection,
    handleCardInspect, pile, setPile, openZoneCards, kingdomFace } = gameView;
  const [pendingLand, setPendingLand] = useState<{
    handle: string;
    visualId?: string | undefined;
    release: CastOrigin | null;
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
    const base = plan ? previewStagedTaps(snapshot, plan) : snapshot;
    if (pendingTappedHandles.size === 0) return base;
    return {
      ...base,
      visibleObjects: base.visibleObjects.map((obj) =>
        pendingTappedHandles.has(obj.handle) && !obj.tapped
          ? { ...obj, tapped: true }
          : obj,
      ),
    };
  }, [snapshot, pendingTappedHandles, plan]);
  const [manaStart, setManaOrigin] = useState<{
    handle: string; rect: DOMRect; view: typeof snapshot; tapsSource: boolean;
  } | null>(null);
  const manaOrigin = useMemo(() => {
    if (!manaStart) return null;
    const card = currentObject(manaStart.view, snapshot, manaStart.handle);
    return { handle: card?.handle ?? manaStart.handle, rect: manaStart.rect };
  }, [manaStart, snapshot]);
  const [activationPayment, setActivationPayment] = useState<{source: string; paySources: readonly string[]} | null>(null);
  const [releaseHeld, setReleaseHeld] = useState<(() => void) | null>(null);
  const holdingChanged = useCallback((cancel: (() => void) | null) => setReleaseHeld(() => cancel), []);
  const inspectedHandle = inspection?.handle ?? null;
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
  const [leaveStatus, setLeaveStatus] = useState<"idle" | "sending" | "failed">("idle");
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
  const { preferences, request: roomRequest, catalog: roomCatalog } = room;
  const availableRooms = useMemo(
    () => roomCatalog.rooms.filter((entry) => entry.maxSeats >= snapshot.players.length),
    [roomCatalog, snapshot.players.length],
  );
  const matchControls = useAtomValue(activeControlsAtom);
  const controllers = useConnectedControllers();
  const [devOptions, setDevOptions] = useDeveloperScene();
  const localDevelopment = import.meta.env.DEV && isDeveloperToolsEnabled();
  const devEnabled = localDevelopment && !!source.developerCards && !result;
  const sceneHandleRef = useRef<LiveMatchSceneHandle | null>(null);
  const [sceneMetrics, setSceneMetrics] = useState<SceneMetrics | null>(null);
  const [loaded, setTableReady] = useState(false);
  const tableReady = loaded && arrived;
  const setMusic = useSetAtom(matchmakingMusic);
  useEffect(() => {
    if (tableReady) {
      setMusic((current) =>
        current?.phase === "loading" ? { ...current, phase: "ready" } : current,
      );
    }
  }, [tableReady, setMusic]);
  const [deal, setDeal] = useState(false);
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
  const canConcede = heartbeat.status === "live" && !commandPending;
  const ended = heartbeat.status === "ended";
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
  // Elimination can precede the result by a frame. Keep the result audible
  // even though an eliminated player normally watches the table silently.
  const audible = source.connectionState === "live" && (!watching || !!result) &&
    (tableReady || (dealing && !!deal && presentingHand));
  const shownOutcome = series?.next.kind === "over" ? series.next.outcome : result?.outcome;
  const feedbackOutcome = shownOutcome === "won" ? "victory" :
    shownOutcome === "lost" ? "defeat" : shownOutcome ?? null;
  const [physicalOpeningHand, setPhysicalOpeningHand] =
    useState<LivePhysicalOpeningHandState | null>(null);
  const [openingPeeking, setOpeningPeeking] = useState(false);
  useEffect(() => {
    if (!presentingHand) setOpeningPeeking(false);
  }, [presentingHand]);
  const handleOpeningHover = useCallback((key: string | null) => {
    sceneHandleRef.current?.setOpeningHandHover(key);
  }, []);
  const handleOpeningDrag = useCallback(
    (drag: LivePhysicalOpeningHandDrag | null) => {
      sceneHandleRef.current?.setOpeningHandDrag(drag);
    },
    [],
  );
  const viewerOpeningDeck = useMemo((): LiveSceneCard["deck"] | undefined => {
    const app = source.seatAppearances?.get(snapshot.viewerSeatId);
    if (!app) return undefined;
    const sleeve = resolveSleeve3DSpec(app.sleeveId);
    const cardTier = app.cardEffectId ? wearTierOf(app.cardEffectId, "card") : null;
    const sleeveTier = app.sleeveEffectId ? wearTierOf(app.sleeveEffectId, "sleeve") : null;
    return {
      sleeve,
      back: resolveDeckSleeve(app),
      printedBack: resolveDeckSleeve({ sleeveId: null, backId: app.backId }),
      finish: resolveSleeveFinish(sleeve?.id ?? app.sleeveId),
      viewer: true,
      ...(cardTier ? { cardEffect: { tier: cardTier, seed: 1 } } : {}),
      ...(sleeveTier ? { sleeveEffect: { tier: sleeveTier, seed: 1 } } : {}),
    };
  }, [source.seatAppearances, snapshot.viewerSeatId]);
  // Deal opening cards directly from the resident 3D library pile with zero GPU
  // readbacks or 2D back-image generation.
  useEffect(() => {
    if (!prepared || arrived || !loaded) return;
    if (motion && hasOpeningHand && !choosingCompanion && !deal) {
      setDeal(true);
      return;
    }
    onBoardReady?.(true);
  }, [
    prepared,
    arrived,
    loaded,
    onBoardReady,
    motion,
    hasOpeningHand,
    choosingCompanion,
    deal,
  ]);
  const combat = useCombat(activeDecision ?? null, source);
  const attacks = useMemo(() => new Set((combat.ui?.lines ?? combat.confirmed)
    .filter((line) => line.tone === "copper")
    .map((line) => line.from.slice(5))), [combat.ui, combat.confirmed]);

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
      return (
        visibleFaceUrl(prints, obj) ??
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
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    pile !== null;
  const playManaFlight = useCallback(() => {
    sceneHandleRef.current?.playCardInteraction("mana");
  }, []);
  const confirmTarget = () => sceneHandleRef.current?.playCardInteraction("target");
  // A spell is cast only while nothing else is asked and the player may act.
  const casting = useCasting(
    source,
    mayAct && !activeDecision,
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
      const print = visiblePrint(prints, object);
      const isTransformed = Boolean(object.transformFace?.backFaceUp);
      const backFaceUrl = print?.backUrl
        ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
        : undefined;
      return {
        name,
        src,
        backFaceUrl,
        visualId: source.movementFrame?.objectVisualIds.get(object.handle),
        sourceHandle: object.handle,
        print: print?.treatment,
        rulesText,
        printed,
      };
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
    confirmTarget,
  );
  // What is being declared, assigned or cast on the table, if anything.
  const abilityTarget = useAbilityTarget(source, castCancelBlocked, artFor, confirmTarget);
  const tableChoice = useTableChoice(activeDecision ?? null, source, objectByHandle, confirmTarget);
  type SpecialDraft = { revision: string } & (
    | { kind: "cost"; index: number; picks: string[]; input?: string[] }
    | { kind: "input"; index: number; prior: string[]; edit?: string }
    | { kind: "bundle"; index: number; prior: string[]; edit?: string; input?: string[];
        quote?: NonNullable<ReadyMatch["snapshot"]["actionOffers"]>[number] }
    | { kind: "emblem"; index: number; creature?: string }
    | { kind: "turn-face-up"; handle: string; ability: number; step: number }
  );
  const [specialDraft, setSpecialDraft] = useState<SpecialDraft | null>(null);
  const decisionMana = !watching && !result && !interrupted &&
    !casting.activeSource && canActivateManaDuringDecision(activeDecision ?? null);
  const draft = specialDraft?.revision === manaKey &&
    (activeDecision ? decisionMana && (specialDraft.kind === "cost" || specialDraft.kind === "bundle" || specialDraft.kind === "input") : mayAct) ? specialDraft : null;
  const closeSpecial = () => setSpecialDraft(null);
  const emblem = draft?.kind === "emblem" ? draft : null;
  const choices = emblem ? emblemActions(snapshot, emblem.index) : [];
  const sacrifice = choices.find(action => action.creature === emblem?.creature);
  const flip = draft?.kind === "turn-face-up" ? draft : null;
  const permanent = flip && objectByHandle.get(flip.handle);
  const steps = flip && permanent ? faceUpSteps(snapshot, permanent, flip.ability) : [];
  const price = flip && steps[flip.step];
  const chosenAction = price?.action ?? sacrifice;
  const selecting = draft?.kind === "cost" ? draft : null;
  const actionOffers = useMemo(() => groupActionOffers(snapshot.actionOffers), [snapshot.actionOffers]);
  const offeredMana = useMemo(() => offeredManaSources(actionOffers, objectByHandle, seatNames),
    [actionOffers, objectByHandle, seatNames]);
  const allocation = draft?.kind === "bundle" ? draft : null;
  const entering = draft?.kind === "input" ? draft : null;
  const input = entering && manaPaymentStep(actionOffers[entering.index], entering.prior, entering.edit);
  const afterInput = allocation ?? selecting;
  const paid = allocation?.quote ?? (afterInput && applyManaInputValues(actionOffers[afterInput.index], afterInput.input));
  const selectionOffer = selecting ? paid : null;
  const selectionSteps = useMemo(
    () => offerObjectCostSteps(selectionOffer ?? undefined),
    [selectionOffer],
  );
  const [offerCostProbe, setOfferCostProbe] = useState<{
    key: string;
    result: Extract<import("@spellwake/application-contracts").PlayerDecisionProbe, { kind: "object-cost" }> | null;
  } | null>(null);
  const offerCostProbeKey = selecting && selectionSteps.length && source.probeDecision
    ? JSON.stringify([snapshot.basis, snapshot.viewerSeatId, selecting.index, selecting.picks])
    : null;
  useEffect(() => {
    if (!selecting || !selectionSteps.length || !source.probeDecision || !offerCostProbeKey) return;
    const req: import("@spellwake/application-contracts").PlayerDecisionProbeRequest = {
      kind: "object-cost",
      viewerSeatId: snapshot.viewerSeatId,
      basis: snapshot.basis,
      requestId: crypto.randomUUID(),
      offerIndex: selecting.index,
      selected: selecting.picks,
    };
    return followDecisionRead(
      (signal) => source.probeDecision!(req, signal),
      (res) => setOfferCostProbe({ key: offerCostProbeKey, result: res?.kind === "object-cost" ? res : null }),
    );
  }, [selecting, selectionSteps.length, source.probeDecision, offerCostProbeKey, snapshot.basis, snapshot.viewerSeatId]);
  const liveOfferCostProbe = offerCostProbe && offerCostProbe.key === offerCostProbeKey ? offerCostProbe.result : null;
  const cost = objectCostView(selectionSteps, selecting?.picks ?? [], liveOfferCostProbe);
  const paymentAction = selecting && cost ? completeObjectCostAction(selectionOffer ?? undefined, selecting.picks, cost.ready) : null;
  const needsInputQuote = !plan?.length && !!(
    entering &&
    actionOffers[entering.index]?.quoteManaOutput &&
    input?.command &&
    input.command.kind !== "activate-mana-with-cost-objects"
  );
  const needsCostQuote = !plan?.length && !!(
    selecting &&
    selectionOffer?.quoteManaOutput &&
    paymentAction?.kind === "activate-mana-with-cost-objects"
  );
  const quote = useManaQuote(
    source,
    needsInputQuote
      ? (input?.command as Extract<MatchActionCommand, { kind: "activate-mana-with-payment" | "activate-mana-with-cost-objects" }>)
      : needsCostQuote && paymentAction?.kind === "activate-mana-with-cost-objects"
        ? paymentAction
        : null,
  );
  const inputOffer = needsInputQuote ? quote.offer : entering && actionOffers[entering.index];
  const costOffer = needsCostQuote ? quote.offer : selectionOffer;
  const bundle = allocation && manaOutputStep(paid ?? undefined, allocation.prior, allocation.edit);
  const undoInput = afterInput?.input && (() => setSpecialDraft({
    kind: "input", revision: manaKey, index: afterInput.index,
    prior: afterInput.input!.slice(0, -1), edit: afterInput.input!.at(-1)!,
  }));
  const payingMana = selectionOffer?.action.kind === "activate-mana-with-cost-objects" ? selectionOffer.action : null;
  const costText = payingMana && objectByHandle.get(payingMana.source)?.abilities
    .find(a => a.handle === payingMana.ability)?.oracleText?.split(":")[0];
  const [taxDraft, setTaxDraft] = useState<{
    decision: string;
    revision: string;
    payment: ReturnType<typeof attackCostPayment>;
    picks: string[];
  } | null>(null);
  const tax = activeDecision?.domain.kind === "attack-cost" &&
    activeDecision.domain.extraCosts?.some(c => c.candidates) ? activeDecision.domain : null;
  const revision = snapshot.throughEventSequence;
  const draftTax = taxDraft && taxDraft.decision === activeDecision?.decision &&
    taxDraft.revision === revision ? taxDraft : null;
  // Pure object costs can go straight to the battlefield. Mixed costs use
  // the existing mana and life controls first, then confirm one atomic reply.
  const directTax = tax && tax.generic === "0" && tax.whitePhyrexian === "0" &&
    !Number(tax.life ?? 0) && !tax.activations?.length ? attackCostPayment(tax, [], 0) : null;
  const taxPayment = draftTax?.payment ?? directTax;
  const taxPicks = draftTax?.picks ?? [];
  const taxSteps = useMemo(
    () =>
      (tax?.extraCosts ?? []).map((c) => ({
        kind: c.kind === "return-to-hand" ? "return" : c.kind,
        count: c.count,
        candidates: c.candidates ?? [],
      })),
    [tax],
  );
  const [taxCostProbe, setTaxCostProbe] = useState<{
    key: string;
    result: Extract<import("@spellwake/application-contracts").PlayerDecisionProbe, { kind: "object-cost" }> | null;
  } | null>(null);
  const taxProbeKey = tax && taxPayment && activeDecision && source.probeDecision
    ? JSON.stringify([snapshot.basis, snapshot.viewerSeatId, activeDecision.decision, taxPicks])
    : null;
  useEffect(() => {
    if (!tax || !taxPayment || !activeDecision || !source.probeDecision || !taxProbeKey) return;
    const req: import("@spellwake/application-contracts").PlayerDecisionProbeRequest = {
      kind: "object-cost",
      viewerSeatId: snapshot.viewerSeatId,
      basis: snapshot.basis,
      requestId: crypto.randomUUID(),
      decision: activeDecision.decision,
      selected: taxPicks,
    };
    return followDecisionRead(
      (signal) => source.probeDecision!(req, signal),
      (res) => setTaxCostProbe({ key: taxProbeKey, result: res?.kind === "object-cost" ? res : null }),
    );
  }, [tax, taxPayment, activeDecision, source.probeDecision, taxProbeKey, snapshot.basis, snapshot.viewerSeatId, taxPicks]);
  const liveTaxProbe = taxCostProbe && taxCostProbe.key === taxProbeKey ? taxCostProbe.result : null;
  const taxCost = tax && taxPayment ? objectCostView(taxSteps, taxPicks, liveTaxProbe) : null;
  const taxUi: CombatUi | null = tax && taxPayment && activeDecision ? (() => {
    const decision = activeDecision.decision;
    const change = (picks: string[]) => setTaxDraft({ decision, revision, payment: taxPayment, picks });
    const pending = source.commandPending || interrupted;
    return {
      marks: new Map([
        ...taxPicks.map(id => [id, "linked"] as const),
        ...Array.from(taxCost?.allowed ?? [], id => [id, taxPicks.includes(id) ? "linked" : "teal"] as const),
      ]),
      seatMarks: new Map(), lines: [], status: null,
      controls: <div className={hud.castControl}>
        <span>{taxCost?.label ?? "Choose again"}</span>
        {taxCost && <span>{taxCost.chosen.length} / {taxCost.count}</span>}
      </div>,
      onCard: object => {
        if (pending || !taxCost?.allowed.has(object.handle)) return false;
        change(taxCost.toggle(taxPicks, object.handle));
        return true;
      },
      onSeat: () => false,
      primary: { label: "Confirm", disabled: pending || !taxCost?.ready,
        onActivate: () => {
          if (taxCost?.ready && !pending) void source.sendAction({
            kind: "choose", decision, response: { ...taxPayment, selectedObjects: taxPicks },
          });
        } },
      secondary: taxPicks.length
        ? { label: "Undo", onActivate: () => change(taxPicks.slice(0, -1)) }
        : { label: "Cancel", onActivate: () => {
          if (!directTax) setTaxDraft(null);
          else if (!pending) void source.sendAction({ kind: "choose", decision, response: { kind: "decline" } });
        } },
    };
  })() : null;
  const specialUi: CombatUi | null = entering && input ? {
    marks: new Map(), seatMarks: new Map(), lines: [], status: null,
    controls: <ManaAllocation paying step={input} onChange={edit => setSpecialDraft({ ...entering, edit })} />,
    onCard: () => false, onSeat: () => false,
    primary: { label: needsInputQuote && quote.failed ? "Checking mana…" : input.complete && inputOffer && !inputOffer.manaBundle &&
        input.command?.kind !== "activate-mana-with-cost-objects" ? "Activate" : "Next",
      disabled: !input.valid || source.commandPending || (needsInputQuote && !inputOffer),
      onActivate: () => {
        if (!input.valid || source.commandPending) return;
        if (needsInputQuote && !inputOffer) return;
        const prior = [...entering.prior, input.edit];
        if (input.command) {
          if (input.command.kind === "activate-mana-with-cost-objects") {
            setSpecialDraft({ kind: "cost", revision: manaKey, index: entering.index, picks: [], input: prior });
          } else if (inputOffer?.manaBundle) {
            setSpecialDraft({ kind: "bundle", revision: manaKey, index: entering.index, prior: [], input: prior,
              ...(needsInputQuote ? { quote: inputOffer } : {}) });
          } else void source.sendAction(quote.offer?.action ?? input.command, closeSpecial);
        } else setSpecialDraft({ kind: "input", revision: manaKey, index: entering.index, prior });
      } },
    secondary: entering.prior.length ? { label: "Undo", onActivate: () => setSpecialDraft({
      ...entering, prior: entering.prior.slice(0, -1), edit: entering.prior.at(-1)!,
    }) } : { label: "Cancel", onActivate: closeSpecial },
  } : allocation && bundle ? {
    marks: new Map(), seatMarks: new Map(), lines: [], status: null,
    controls: <ManaAllocation step={bundle} onChange={edit => setSpecialDraft({ ...allocation, edit })} />,
    onCard: () => false, onSeat: () => false,
    primary: { label: bundle.complete ? "Activate" : "Next", disabled: !bundle.valid || source.commandPending,
      onActivate: () => {
        if (!bundle.valid || source.commandPending) return;
        if (bundle.command) void source.sendAction(bundle.command, closeSpecial);
        else {
          const next = { ...allocation };
          delete next.edit;
          setSpecialDraft({ ...next, prior: [...allocation.prior, bundle.edit] });
        }
      } },
    secondary: allocation.prior.length ? { label: "Undo", onActivate: () => setSpecialDraft({
      ...allocation, prior: allocation.prior.slice(0, -1), edit: allocation.prior.at(-1)!,
    }) } : undoInput ? { label: "Undo", onActivate: undoInput } : { label: "Cancel", onActivate: closeSpecial },
  } : selecting && cost ? {
    marks: new Map([
      ...selecting.picks.map(handle => [handle, "linked"] as const),
      ...Array.from(cost.allowed, handle => [handle, cost.chosen.includes(handle) ? "linked" : "teal"] as const),
    ]),
    seatMarks: new Map(), lines: [], status: null,
    controls: <div className={hud.castControl}>
      <span>{costText && costText.length <= 23 ? costText : cost.label}</span>
      <span>{cost.chosen.length} / {cost.count}</span>
    </div>,
    onCard: object => {
      if (!cost.allowed.has(object.handle)) return false;
      setSpecialDraft({ ...selecting, picks: cost.toggle(selecting.picks, object.handle) });
      return true;
    },
    onSeat: () => false,
    primary: {
      label: needsCostQuote && quote.failed
        ? "Checking mana…"
        : costOffer?.manaBundle ? "Next" : "Confirm",
      disabled: !paymentAction || source.commandPending || (needsCostQuote && !costOffer),
      onActivate: () => {
        if (!paymentAction || source.commandPending) return;
        if (needsCostQuote && !costOffer) return;
        if (costOffer?.manaBundle) {
          setSpecialDraft({
            kind: "bundle",
            revision: manaKey,
            index: selecting.index,
            prior: [],
            ...(selecting.input ? { input: selecting.input } : {}),
            quote: needsCostQuote ? costOffer : { ...costOffer, action: paymentAction },
          });
        } else {
          void source.sendAction((needsCostQuote ? costOffer?.action : null) ?? paymentAction, closeSpecial);
        }
      },
    },
    secondary: selecting.picks.length
      ? { label: "Undo", onActivate: () => setSpecialDraft({ ...selecting, picks: selecting.picks.slice(0, -1) }) }
      : undoInput ? { label: "Undo", onActivate: undoInput } : { label: "Cancel", onActivate: closeSpecial },
  } : (emblem && choices.length) || (flip && price) ? {
    marks: flip ? new Map([[flip.handle, "linked"]]) :
      new Map(choices.map(({ creature }) => [creature, creature === emblem?.creature ? "linked" : "teal"])),
    seatMarks: new Map(), lines: [], status: null,
    controls: flip && price
      ? <CastAmount label="X" value={price.x} cost={price.cost}
          less={flip.step > 0} more={flip.step + 1 < steps.length}
          onStep={by => setSpecialDraft({ ...flip, step: flip.step + by })} />
      : (() => {
          const spend = (sacrifice ?? choices[0])?.payment?.spend;
          const costStr = spend
            ? spend.map(({ color, amount }) => decisionManaCost(color, Number(amount))).join("") || "{0}"
            : "{1}{B}";
          return <div className={hud.castControl}><span>Sacrifice</span><CastPrice cost={costStr} /></div>;
        })(),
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
  const declaring: CombatUi | null = combat.ui ?? damage ?? taxUi ?? tableChoice?.ui ?? casting.ui ?? abilityTarget.ui ?? specialUi;
  const follow = `${tableView.kind === "seat" ? tableView.seatId : "table"}:${snapshot.throughEventSequence}:${dock.clearBottom}`;

  const pileView = pile
    ? browsePile(snapshot, pile, seatNames, casting.playable)
    : null;
  const trackedInspectionRef = useRef(createTrackedObjectInspectionState());
  const trackedInspection = resolveTrackedObjectInspection({
    snapshot,
    objectByHandle,
    inspectedHandle: inspectedHandle ?? undefined,
    source: inspection?.source,
    pileView,
    movementFrame: source.movementFrame,
    state: trackedInspectionRef.current,
  });
  const inspected = trackedInspection.object;
  useEffect(() => {
    trackedInspectionRef.current = trackedInspection.nextState;
    if (trackedInspection.reboundHandle && inspection?.handle) {
      setInspection({ ...inspection, handle: trackedInspection.reboundHandle });
    } else if (
      trackedInspection.shouldDismiss ||
      (inspection?.role && !kingdomFace)
    ) {
      setInspection(null);
    }
  }, [
    trackedInspection.nextState,
    trackedInspection.reboundHandle,
    trackedInspection.shouldDismiss,
    inspection,
    kingdomFace,
    setInspection,
  ]);
  const inspectedZoneType = inspected
    ? resolveObjectZoneType(snapshot, inspected)
    : null;
  const canStartAction =
    mayAct &&
    !activeDecision &&
    !declaring &&
    !casting.activeSource;
  const canActivateManaForDecision = decisionMana && !declaring;
  const canActivateMana = canStartAction || canActivateManaForDecision;
  const manaOnlyActivation = !canStartAction && canActivateManaForDecision;
  const decisionManaSources = useMemo(
    () =>
      canActivateManaForDecision ? [...availableBattlefieldManaSources(snapshot), ...offeredMana]
      : snapshot.visibleObjects.some(o => o.abilities.some(a => a.castMana?.length))
        ? availableBattlefieldManaSources(snapshot) : [],
    [canActivateManaForDecision, snapshot, offeredMana],
  );
  const payer = decisionPayer(snapshot, activeDecision);
  const decisionPool = resolutionPool(
    payer?.manaPool ?? [], activeDecision?.kind === "resolution-payment" ||
      activeDecision?.domain.kind === "attack-cost" ? payer?.restrictedMana : undefined,
  );
  const payment = usePaymentRail(snapshot.turn && !watching
    ? activeDecision : undefined, source, decisionPool, {
    revision, life: payer?.life,
    nameOf: id => {
      const object = objectByHandle.get(id);
      return object ? objectName(object) : "Mana ability";
    },
    pay: response => {
      if (!activeDecision || interrupted || source.commandPending) return;
      const decision = activeDecision.decision;
      if (tax) setTaxDraft({ decision, revision, payment: response, picks: [] });
      else void source.sendAction({ kind: "choose", decision, response });
    },
  });
  const rail = declaring ?? payment;
  // A dedicated renderer may briefly lag the snapshot during a handoff.
  // Re-read the seat once per decision. Never invent a response or reload.
  const ownerKind = activeDecision && decisionOwners[activeDecision.domain.kind];
  const manaSourceObject = manaOrigin?.handle
    ? objectByHandle.get(manaOrigin.handle)
    : undefined;
  const manaChoices = colorChoices(
    activeDecision,
    manaOrigin
      ? {
          handle: manaOrigin.handle,
          name: manaSourceObject ? objectName(manaSourceObject) : null,
        }
      : null,
  );
  const waitingForControls = !rail && !casting.panel && !casting.dividing && !manaChoices &&
    (ownerKind === "combat" || ownerKind === "casting") ? activeDecision?.decision : undefined;
  const checkedDecision = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (!waitingForControls || checkedDecision.current === waitingForControls || interrupted) return;
    const timer = window.setTimeout(() => {
      checkedDecision.current = waitingForControls;
      console.error("Missing decision controls", ownerKind);
      source.reconnect?.();
    }, 1200);
    return () => window.clearTimeout(timer);
  }, [waitingForControls, interrupted, ownerKind, source.reconnect]);

  const manaMarks = useMemo(() => new Map(decisionManaSources.map(mana => [mana.source, "teal" as const])),
    [decisionManaSources]);
  useEffect(() => {
    if (!source.commandPending && !manaChoices) setManaOrigin(null);
  }, [source.commandPending, manaChoices]);
  const playableNow = useCallback(
    (object: PlayerObject) =>
      canStartAction &&
      !source.commandPending &&
      isOfferedPlayable(object, snapshot, casting.playable),
    [canStartAction, source.commandPending, snapshot, casting.playable],
  );
  // Both mouse buttons and keyboard inspection use this same action set.
  const availableActions = (inspected: PlayerObject) => {
    const staged = plan?.some(t => t.source === inspected.handle);
    const abilities = !canActivateMana || staged ? [] : manaOnlyActivation
      ? manaAbilitiesOnPermanent(inspected, snapshot)
      : projectedActivatableAbilities(inspected).filter(ability =>
          !snapshot.actionOffers?.some(({ action }) =>
            action.kind === "activate-modal-ability" && action.source === inspected.handle &&
            action.ability === ability.handle));
    const special: SpecialActionItem[] = [];
    if (canActivateMana && !staged) {
      for (const mana of offeredMana) {
        if (mana.source === inspected.handle && mana.offer) special.push(mana.offer);
      }
    }
    const dualLand = casting.playable.has(inspected.handle) &&
      snapshot.landPlayOffers?.includes(inspected.handle);
    if (dualLand) {
      special.push({ kind: "land-face", id: "land-face", label: "Play land face" });
    }
    if (canStartAction) {
      const faceUpAbilities = new Set<number>();
      for (const [index, { action }] of actionOffers.entries()) {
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
          case "activate-mana-with-cost-objects":
          case "activate-hybrid-mana":
          case "activate-mana-with-payment":
          case "activate-mana-with-bundle":
            continue; // Already shared with pending mana payments.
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
          default: label = offeredSpecialActionLabel(action, inspected, objectByHandle); break;
        }
        const offerSteps = offerObjectCostSteps(actionOffers[index]);
        if (offerSteps.length && action.kind === "turn-face-up") {
            const option = inspected.faceUpOptions?.find(o => o.ability === action.ability);
            const mana = option && formatFaceUpCost(option);
            label = "Turn face up" + (mana && mana !== "{0}" ? " " + mana : "") +
              " · " + objectCostSummary(offerSteps);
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
          const tap = stageableManaTap(obj, ab.handle);
          if (tap) {
            if (plan && plan.length >= MAX_STAGED_TAPS) {
              toast(`Up to ${MAX_STAGED_TAPS} lands can pay together.`);
              return;
            }
            setManaDraft(current => {
              const taps = current?.key === manaKey ? current.taps : [];
              if (taps.length >= MAX_STAGED_TAPS || taps.some(t => t.source === tap.source)) return current;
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
      case "ninjutsu":
      case "creatures":
      case "untargeted-x":
      case "cycle-x":
      case "loyalty-x":
      case "cost-objects":
        abilityTarget.start(obj, ab, inspection?.handle === obj.handle
          ? () => setInspection(inspection) : undefined);
        return;
    }
  };

  const handleSpecialAction = (
    obj: PlayerObject,
    item: SpecialActionItem,
  ) => {
    const duringPayment = canActivateManaForDecision && offeredMana.some(mana => mana.offer === item);
    if ((!canStartAction && !duringPayment) || source.commandPending) {
      return;
    }
    switch (item.kind) {
      case "offered": {
        if (plan?.length && requiresCommittedManaBeforeDraft(item.action)) {
          const flush = flushStagedTap(plan);
          if (flush) void source.sendAction(flush);
          return;
        }
        const index = actionOffers.findIndex(o => o.action === item.action);
        if (actionOffers[index]?.manaInputs) {
          setSpecialDraft({ kind: "input", revision: manaKey, index, prior: [] });
          return;
        }
        if (offerObjectCostSteps(actionOffers[index]).length) {
          setSpecialDraft({ kind: "cost", revision: manaKey, index, picks: [] });
          return;
        }
        if (actionOffers[index]?.manaBundle) {
          setSpecialDraft({ kind: "bundle", revision: manaKey, index, prior: [] });
          return;
        }
        if (item.action.kind === "turn-face-up" && !item.action.selectedObjects?.length &&
            faceUpSteps(snapshot, obj, item.action.ability).length) {
          setSpecialDraft({ kind: "turn-face-up", revision: manaKey, handle: obj.handle,
            ability: item.action.ability, step: 0 });
          return;
        }
        void source.sendAction(item.action);
        return;
      }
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
      case "play-land-with-entry-reveal":
        castOrPlayObject(obj, null, true);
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
    if (isLandObject(obj) || snapshot.landPlayOffers?.includes(obj.handle)) {
      if (source.commandPending) return;
      setPendingLand({
        handle: obj.handle,
        visualId: source.movementFrame?.objectVisualIds.get(obj.handle),
        release: releasePos,
      });
      void source.sendAction(buildPlayLandAction(obj.handle)).finally(() => setPendingLand(null));
    }
  };

  const trySingleAction = (obj: PlayerObject, rect?: DOMRect, fromPile = false): boolean => {
    if (!canActivateMana || source.commandPending || (!fromPile && blockingCardAction) ||
        effectiveFreeLook || previewView || pendingTappedHandles.has(obj.handle)) return false;
    if (plan?.some(t => t.source === obj.handle)) {
      undoTap(obj.handle);
      return true;
    }
    const { abilities, special, playable } = availableActions(obj);
    if (abilities.length + special.length + Number(playable) !== 1) return false;
    const ability = abilities[0];
    if (ability) {
      // A legacy ability without a positive offer may still start a private
      // choice. Never send an unverified immediate command on a single click.
      if (!manaOnlyActivation && !isOfferedAbility(ability) &&
          classifyAbility(obj, ability).kind === "direct") return false;
      if (rect && ability.kind === "mana") setManaOrigin({ handle: obj.handle, rect, view: snapshot, tapsSource: requiresSourceTap(ability) });
      activateAbility(obj, ability);
    } else if (special[0]) {
      if (special[0].kind !== "offered" && special[0].kind !== "land-face") return false;
      handleSpecialAction(obj, special[0]);
    } else {
      setCastOriginPileKey(
        fromPile && pile && "zone" in pile ? `${pile.seatId}:${pile.zone}` : null,
      );
      castOrPlayObject(obj, rect ? castOriginAtRelease(rect, rect.x, rect.y) : null);
    }
    return true;
  };

  // Combat and spell targeting own the click before action/inspection.
  // Left-clicking any playable card with a single available action acts directly
  // (consistent with battlefield permanents & pile fans); right-click inspects.
  const handleCardAction = (
    obj: PlayerObject,
    zoneKind: "hand" | "battlefield" | "command" | "exile",
    rect: DOMRect,
  ) => {
    if (declaring) {
      declaring.onCard(obj);
      return;
    }
    if (
      (zoneKind === "hand" || zoneKind === "command" || zoneKind === "exile") &&
      trySingleAction(obj, rect)
    ) {
      return;
    }
    handleCardInspect(obj, rect);
  };

  // A release over the table is an explicit play gesture. Inspection and
  // optional abilities remain accessible by clicking the card in the fan.
  const [castOrigin, setCastOrigin] = useState<CastOrigin | null>(null);
  const [castOriginPileKey, setCastOriginPileKey] = useState<string | null>(null);
  const handleCardPlay = (obj: PlayerObject, releasePos?: CastOrigin) => {
    if (blockingCardAction || effectiveFreeLook || previewView) return;
    setCastOriginPileKey(null);
    castOrPlayObject(obj, releasePos ?? null);
  };

  useEffect(() => {
    if (!casting.activeSource) {
      setCastOrigin(null);
      setCastOriginPileKey(null);
    }
  }, [casting.activeSource]);


  const handleLeaveTable = () => {
    if (matchGoesOn) setLeavingMatch(true);
    else if (watching || result) source.onLeave();
    else {
      setLeaveStatus("idle");
      setLeaveOpen(true);
    }
  };

  const viewingOtherSeat =
    tableView.kind === "seat" && tableView.seatId !== snapshot.viewerSeatId;

  // The dot clears only once the newest message has been on screen.
  const unreadChat = !chatOpen && hasUnseen(source.chat.messages, chatSeen);

  // The chat and the band want the same part of a small screen. The chat is
  // the one being used, so the result waits in the turn panel beside it.
  const bandShown = result !== null && resultRaised && !chatOpen;

  const cameraOverlayBlocked =
    !tableReady ||
    (interrupted && !result) ||
    !!manaChoices ||
    settingsOpen ||
    conceding !== "closed" ||
    leaveOpen ||
    leavingMatch ||
    Boolean(pileView) ||
    Boolean(casting.panel) ||
    Boolean(casting.modeChoice) ||
    Boolean(abilityTarget.panel) ||
    bandShown;

  const blockingOtherOverlay =
    cameraOverlayBlocked || interrupted || Boolean(result);

  const inspectionHasActions = Boolean(
    inspection &&
      inspectionOptions &&
      (inspectionOptions.abilities.length > 0 ||
        inspectionOptions.special.length > 0 ||
        inspectionOptions.playable),
  );

  // Pause all gameplay shortcuts while a decision or overlay owns the input.
  const blockingCardAction = blockingOtherOverlay || Boolean(inspection);

  // A pointer release still owns the drag until React flushes the end of
  // the gesture. Block shortcuts during that frame, never the drop itself.
  const modalBlockingShortcuts = blockingCardAction || !!releaseHeld;
  const cameraBlocked =
    cameraOverlayBlocked || Boolean(inspection) || !!releaseHeld;

  // Read-only card inspection (with no playable actions) must not stall an
  // automatic pass or F6 yield while the player reads a card.
  const autoPassBlocked =
    blockingOtherOverlay ||
    inspectionHasActions ||
    !!releaseHeld ||
    Boolean(abilityTarget.ui) ||
    Boolean(draft);

  const handlePassPriority = useCallback(() => {
    if (
      !hasPriority ||
      source.commandPending ||
      passInFlightRef.current ||
      declaring ||
      activeDecision ||
      casting.dividing ||
      casting.activeSource ||
      abilityTarget.ui ||
      draft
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
    casting.activeSource,
    abilityTarget.ui,
    draft,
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
    if (objectByHandle.has(handle)) setInspection({ handle, source: "table" });
  };
  const runPriority = (command: PriorityShortcutCommand) => {
    if (command.kind === "pass_or_resolve") {
      handlePassPriority();
    } else if (command.kind === "undo_mana") {
      // Keep the saved v1 binding ID. Only local, unsubmitted selections can be undone.
      if (source.commandPending || interrupted) return;
      if (declaring) railActions(declaring).undo?.();
      else if (payment) payment.undo?.();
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
      cameraBlocked ||
      (presentingHand && !openingPeeking) ||
      chatOpen ||
      effectiveFreeLook ||
      !!previewView,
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
        if (leaveStatus !== "sending") setLeaveOpen(false);
      } else if (leavingMatch) {
        setLeavingMatch(false);
      } else if (specialUi) {
        closeSpecial();
      } else if (inspection) {
        setInspection(null);
      } else if (pile) {
        setPile(null);
      } else if (chatOpen) {
        setChatOpen(false);
      }
    },
  });

  // Synchronously reconcile turn-scoped yields during render so the first
  // priority window of Turn N+1 never auto-passes under Turn N's yield mode
  // before the state-reset effect commits.
  const effectivePriorityShortcuts =
    currentTurnKey !== lastTurnKeyRef.current
      ? resetYieldsOnNewTurn(priorityShortcuts)
      : priorityShortcuts;

  // Keep the prompt hidden while the automatic pass is in flight.
  const topStackItem = snapshot.stack.at(-1);
  const lastPlayed = snapshot.stack.find(entry => entry.newest) ?? topStackItem;
  const autoPass = !plan && !autoPassBlocked && !casting.activeSource &&
    !source.commandError && failedPassSeq !== snapshot.throughEventSequence &&
    !previewView && !effectiveFreeLook &&
    shouldAutoPassPriority(effectivePriorityShortcuts, {
      hasPriority,
      priorityIndex: snapshot.turn?.prioritySeatIds.indexOf(snapshot.viewerSeatId),
      hasPriorityAction: snapshot.hasPriorityAction,
      stackTopSourceKey: topStackItem?.sourceObject ?? topStackItem?.handle ?? null,
      opponentActedOnStack: !!lastPlayed &&
        lastPlayed.controllerSeatId !== snapshot.viewerSeatId,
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
  const priorityStatusNote = effectivePriorityShortcuts.fullControl
    ? fullControlKey ? `Full Control (${fullControlKey})` : "Full Control"
    : effectivePriorityShortcuts.holdFullControlOnce
      ? "Full Control (next action)"
      : effectivePriorityShortcuts.yieldMode !== "none"
        ? (effectivePriorityShortcuts.yieldMode === "hard_eot" ? "Hard Yield EOT" : "Yield EOT") +
          (cancelKey ? ` (${cancelKey} to cancel)` : "")
        : null;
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
    if (!localDevelopment || !tableReady) return;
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
          const current = harnessStateRef.current.source;
          if (action.kind === "developer" && !current.developerCards) {
            return { status: "fail", reason: "Developer tools are unavailable" };
          }
          await current.sendAction(action);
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
        if (devEnabled) setDevOptions(current => ({ ...current, graphicsQuality }));
      },
      setCameraAngle(cameraAngle) {
        if (devEnabled) setDevOptions(current => ({ ...current, cameraAngle }));
      },
      setRoom(roomId) {
        if (devEnabled && harnessStateRef.current.source.developerCards) void room.select?.(roomId);
      },
      listRooms() {
        return harnessStateRef.current.rooms;
      },
      setFreeLook(freeLook) {
        if (devEnabled) setDevOptions((current) => ({ ...current, freeLook }));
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
  }, [localDevelopment, tableReady, setDevOptions, devEnabled, room.select]);

  const activatableEmblemIndices = useMemo(() => {
    const out = new Set<number>();
    if (!mayAct || source.commandPending || declaring || activeDecision || result) return out;
    const emblems = viewerPlayer?.emblems ?? [];
    for (let idx = 0; idx < emblems.length; idx += 1) {
      if (isActivatableEmblem(emblems[idx]!) && emblemActions(snapshot, idx).length > 0) {
        out.add(idx);
      }
    }
    return out;
  }, [mayAct, source.commandPending, declaring, activeDecision, result, viewerPlayer?.emblems, snapshot]);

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
        movementFrame={source.movementFrame}
        activeDecisionId={
          !tableReady
            ? null
            : activeDecision && !manaChoices && !openingHand && !rail && !casting.dividing
              ? activeDecision.decision
              : casting.panel
                ? `casting:${casting.activeSource ?? "draft"}`
                : casting.modeChoice
                  ? `mode-choice:${casting.activeSource ?? "draft"}`
                  : abilityTarget.panel
                    ? `ability-target:${abilityTarget.sourceFace?.source ?? "ability"}`
                    : null
        }
        decisionOriginPileKey={
          activeDecision &&
          (activeDecision.domain.kind === "library-top" ||
            activeDecision.domain.kind === "library-search")
            ? `${snapshot.viewerSeatId}:library`
            : undefined
        }
        view={gameView}
        camera={camera}
        cameraDisabled={cameraBlocked || (presentingHand && !openingPeeking)}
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
            targets:
              casting.stackTargets.size > 0
                ? { ids: casting.stackTargets, choose: casting.chooseStack }
                : (tableChoice?.stack ?? abilityTarget.stack),
            locked:
              (!!tableChoice && !tableChoice.individualCards) || casting.ui !== null || abilityTarget.ui !== null || !!specialUi || !!releaseHeld,
            suspended: !!releaseHeld || !!manaChoices,
            casting: !!(casting.sourceFace || abilityTarget.sourceFace),
          },
          casting: {
            view: casting.sourceFace ?? abilityTarget.sourceFace,
            activating: !!abilityTarget.sourceFace,
            showCursorArrow: tableChoice?.castingTargets?.cursor ?? casting.showCursorArrow,
            lockedTargets: tableChoice?.castingTargets?.locked ?? casting.lockedTargets,
            castOrigin,
            originPileKey: castOriginPileKey,
          },
          onPileTarget: (object, rect) => declaring
            ? declaring.onCard(object)
            : trySingleAction(object, rect, true),
          combat: { lines: declaring?.lines ?? combat.confirmed },
          previewDisabled: Boolean(declaring || effectiveFreeLook || cameraBlocked),
          tableNames: shownNames,
          tableSnapshot,
          seatMarks: declaring?.seatMarks,
          gameEnded: Boolean(result),
          onSeat: (seatId) => declaring?.onSeat(seatId),
          playerExtras: (viewingOtherSeat || (hasOpeningHand && !presentingHand)) && !bandShown && (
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
            feedbackActive: live.connectionState === "live",
            audible,
            outcome: feedbackOutcome,
            openingFrame: openingFrame && !previewView,
            marks: marked
              ? new Map([[marked, "gold" as const]])
              : declaring?.marks ?? (payment ? manaMarks : undefined),
            castOffers: source.castOffers,
            attackers: attacks,
            eligibleAttackers: combat.ui?.eligibleAttackers,
            canActivate: canActivateMana && !source.commandPending,
            isPlayable: playableNow,
            presentingHand: presentingHand,
            physicalOpeningHand: presentingHand ? physicalOpeningHand : null,
            handTucked: casting.prompt !== null || declaring !== null,
            targetingActive: casting.prompt !== null || declaring !== null,
            individualCards: taxUi ? new Set(tax?.extraCosts?.flatMap(c => c.candidates ?? []))
              : tableChoice?.individualCards,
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
            activatableEmblemIndices,
            onActivateEmblem: (idx) => {
              if (!activatableEmblemIndices.has(idx)) return;
              setSpecialDraft({ kind: "emblem", revision: manaKey, index: idx });
            },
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
            onCastOrPlay: (obj, rect) => {
              setCastOriginPileKey(
                pile && "zone" in pile ? `${pile.seatId}:${pile.zone}` : null,
              );
              setPile(null);
              const table = document.querySelector("[data-match-table]")?.getBoundingClientRect();
              castOrPlayObject(obj, rect && table ? castOriginAtRelease({
                left: rect.left - table.left, top: rect.top - table.top,
                width: rect.width, height: rect.height,
              }, 0, 0) : null);
            },
            specialActions: inspectionOptions?.special ?? [],
            onSpecialAction: (obj, action) => {
              setPile(null);
              handleSpecialAction(obj, action);
            },
            onActivateAbility: (obj, ability) => {
              if (ability.kind === "mana" && inspection?.rect)
                setManaOrigin({ handle: obj.handle, rect: inspection.rect, view: snapshot, tapsSource: requiresSourceTap(ability) });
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
            {!result && exileObjects.length > 0 && (
              <div className={s.zoneCluster}>
                <button
                  type="button"
                  className={s.zonePill}
                  onClick={() => openZoneCards("Exile", exileObjects)}
                >
                  Exile
                </button>
              </div>
            )}
            <div className={s.sideDecisions}>
              {tableReady && activeDecision && !manaChoices && !openingHand && !rail && !casting.dividing && (
                casting.panel ?? <DecisionPanel
                  snapshot={snapshot}
                  prints={prints}
                  movementFrame={source.movementFrame}
                  stack={snapshot.stack}
                  faceByName={source.faceByName}
                  subjectFace={activeDecision.subjectLabel ? source.faceByName?.get(activeDecision.subjectLabel) : undefined}
                  manaOriginHandle={manaOrigin?.handle ?? null}
                  key={activeDecision.decision}
                  decision={activeDecision}
                  faceOf={artFor}
                  artCropFaceOf={rawArtFor}
                  search={source.searchChoices}
                  onMark={(handle) => setDecisionMark(handle ? { id: activeDecision.decision, handle } : null)}
                  objects={objectByHandle}
                  seatNames={seatNames}
                  pool={decisionPool}
                  manaSources={decisionManaSources}
                  onCastDuringSearch={offer => {
                    if (source.commandPending || interrupted) return;
                    void source.sendAction(searchCastAction(offer));
                  }}
                  onActivateMana={({ source: sourceHandle, ability: abilityHandle, offer }) => {
                    if (source.commandPending || interrupted) return;
                    if (offer) {
                      const object = objectByHandle.get(sourceHandle);
                      if (object) handleSpecialAction(object, offer);
                      return;
                    }
                    const rect =
                      typeof window !== "undefined"
                        ? new DOMRect(window.innerWidth / 2, window.innerHeight / 2, 0, 0)
                        : new DOMRect(0, 0, 0, 0);
                    const ability = objectByHandle.get(sourceHandle)?.abilities.find(a => a.handle === abilityHandle);
                    setManaOrigin({ handle: sourceHandle, rect, view: snapshot, tapsSource: !ability || requiresSourceTap(ability) });
                    void source.sendAction(buildActivateManaAction(sourceHandle, abilityHandle));
                  }}
                  pending={source.commandPending || interrupted}
                  onChoose={(response) => {
                    if (response.kind === "target") confirmTarget();
                    void source.sendAction({ kind: "choose", decision: activeDecision.decision, response });
                  }}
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
            ) : (snapshot.turn || (!activeDecision && !previewHand)) && (!activeDecision || rail) && !casting.modeChoice ? (
              <TurnPhaseRail
                controls={rail?.controls ?? abilityTarget.controls ?? casting.controls ?? (casting.prompt?.kind === "payment" ?
                  <div className={hud.castControl}><span>Pay</span><CastPrice cost={casting.prompt.cost} /></div> : null)}
                phase={snapshot.turn?.phase ?? null}
                step={snapshot.turn?.step ?? null}
                stops={effectivePriorityShortcuts.stops}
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
                    : interrupted
                      ? heartbeat.status === "ended" ? "Table connection ended" : "Reconnecting…"
                    : !snapshot.turn
                      ? heartbeat.status === "live"
                        ? snapshot.players.length > 2
                          ? "Waiting for players…"
                          : "Waiting for opponent…"
                        : heartbeat.label
                      : !rail && heartbeat.status === "live"
                        ? priorityWaitLabel(snapshot, seatNames) ??
                          (autoPass && pendingPass
                            ? snapshot.stack.length > 0
                              ? "Resolving…"
                              : "Passing…"
                            : null)
                        : null
                }
                skipActive={effectivePriorityShortcuts.yieldMode !== "none"}
                skipShortcut={effectivePriorityShortcuts.yieldMode !== "none" ? cancelKey : shortcutLabel("toggle_smart_yield_eot")}
                skipDisabled={Boolean(
                  !snapshot.turn ||
                    interrupted ||
                    rail ||
                    releaseHeld ||
                    activeDecision ||
                    casting.dividing,
                )}
                // Nothing can be passed while the table is away, so the notice takes
                // the whole row. An armed yield stays cancelable.
                onToggleSkip={interrupted && effectivePriorityShortcuts.yieldMode === "none" ? undefined : () =>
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
                    ? null
                    : watching
                    ? { label: "Leave table", onActivate: handleLeaveTable }
                    : releaseHeld
                      ? { label: "Cancel", cancelOnly: true, onActivate: releaseHeld }
                    : rail
                      ? rail.primary
                      : hasPriority && !(autoPass && pendingPass) && !activeDecision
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
                secondary={interrupted || releaseHeld ? null : rail ? rail.secondary
                  : plan ? { label: "Undo", disabled: source.commandPending, onActivate: () => undoTap() } : null}
                skip={interrupted || releaseHeld ? null : rail?.skip}
                status={
                  heartbeat.status !== "live"
                    ? heartbeat.isWarning ? "Connection lost. Waiting for the table…" : heartbeat.label
                    : releaseHeld
                      ? "Release to play"
                    : rail
                      ? rail.status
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
            actions={{
              kind: "color",
              options: manaChoices,
              choose: (option) =>
                void source.sendAction({
                  kind: "choose",
                  decision: activeDecision.decision,
                  response: { kind: "option", option },
                }),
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
        <AnimatePresence>
          {hasOpeningHand && (arrived || (dealing && deal)) && (
            <OpeningHand
              firstSeatId={source.opening?.firstSeatId}
              firstName={source.opening?.firstSeatId ? seatNames.get(source.opening.firstSeatId) : undefined}
              viewerSeatId={snapshot.viewerSeatId}
              prints={prints}
              movementFrame={source.movementFrame}
              deck={viewerOpeningDeck}
              hidden={!presentingHand}
              key={choosingCompanion || openingHand?.kind === "bottom" ? openingHand?.decision : "opening"}
              decision={openingHand}
              deal={!choosingCompanion && !!deal}
              choosingCompanion={choosingCompanion}
              revealedCompanions={snapshot.visibleObjects.filter(o => o.revealedCompanion)}
              seatNames={seatNames}
              kingdomFace={choosingCompanion ? undefined : kingdomFace}
              inspectRole={rect => setInspection({ role: true, rect })}
              inspectedKey={inspection?.handle ?? (inspection?.role ? `${snapshot.viewerSeatId}:role` : null)}
              cards={choosingCompanion ? companionCards : objectsIn(zoneByType.viewerHand)}
              pending={!arrived || source.commandPending || interrupted}
              faceOf={artFor}
              inspect={handleCardInspect}
              onPhysicalStateChange={setPhysicalOpeningHand}
              onHoverCard={handleOpeningHover}
              onDragCard={handleOpeningDrag}
              onPeekingChange={setOpeningPeeking}
              answer={(response) => {
                if (openingHand) void source.sendAction({
                  kind: "choose", decision: openingHand.decision, response,
                });
              }}
            />
          )}
        </AnimatePresence>
        <ManaFlight
          player={viewerPlayer}
          origin={manaOrigin}
          onFlight={manaStart && !manaStart.tapsSource && source.movementFrame?.continuityMode === "forward"
            ? playManaFlight : undefined}
        />
        <DamagePills
          pills={damage?.pills ?? casting.pills}
          // A spell's shares stand above their cards, as approved (DC-02).
          prefer={damage ? "under" : "over"}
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
          matchId={source.matchId}
          humanOpponents={source.humanOpponents}
          seatNames={seatNames}
          messages={source.chat.messages}
          send={source.chat.send}
          watching={watching}
          draft={chatDraft}
          setDraft={setChatDraft}
          onSeen={seeChat}
          onClose={() => setChatOpen(false)}
        />
        <ModeChoice choice={tableReady ? casting.modeChoice : null} />
        {tableReady && abilityTarget.panel}
      </GameExperience>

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
        snapshot={snapshot}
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

      {/* Unified Concede / Leave confirmation */}
      <ConcedeConfirmation
        open={leaveOpen && !watching && !result}
        snapshot={snapshot}
        title="Leave match?"
        description={
          leaveStatus === "sending"
            ? "Waiting for the table to confirm your concession…"
            : heartbeat.status !== "live"
              ? "The table is disconnected. Reconnect before conceding."
              : leaveStatus === "failed"
                ? "Spellwake couldn’t confirm your concession. Check the table before trying again."
                : "Conceding ends the current game for your seat."
        }
        pending={leaveStatus === "sending"}
        failed={leaveStatus === "failed"}
        confirmDisabled={!canConcede}
        confirmLabel="Concede & leave"
        cancelLabel="Stay at table"
        onCancel={() => setLeaveOpen(false)}
        onConfirm={async () => {
          if (!canConcede || leaveStatus === "sending") return;
          setLeaveStatus("sending");
          if (await concedeAndLeave(source)) setLeaveOpen(false);
          else setLeaveStatus("failed");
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
    <div className={tableMotion.live} data-table-ready={tableReady}>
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
  const canceled = source.status === "canceled" || (canceledGame !== null && canceledGame === opening?.gameId);
  const failed = canceled || (!reserved && !game && source.status !== "loading");
  const setMusic = useSetAtom(matchmakingMusic);
  useEffect(() => {
    if (failed) {
      setMusic((current) =>
        current?.phase === "loading" ? { ...current, phase: "failed" } : current,
      );
    }
  }, [failed, setMusic]);
  if (canceled) {
    const leave = source.status === "canceled" ? source.onLeave : reserved?.onLeave;
    return (
      <section className={s.emptyShell} aria-label="Table canceled">
        <EmptyState
          illustration="tables"
          title="Table canceled. Not everyone loaded within two minutes."
          action={<ActionButton treatment="compact-form" onClick={leave ?? (() => void navigate("/open-play/tables"))}>Back</ActionButton>}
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
    const back = reserved?.onLeave ?? game?.onLeave ?? (() => void navigate("/open-play/tables"));
    const loader = <MatchLoadingScreen opening={opening} {...presentation} onLeave={back} />;
    return (
      <RequiredRoom
        pending={!opening || !matchId}
        seed={matchId ?? undefined}
        seatCount={opening?.seats.length}
        loading={loader}
        onBack={back}
      >
        {room => !opening ? loader : (
          <OpeningTable key={opening.gameId} room={room} opening={opening}
            {...presentation} refresh={reserved?.refresh} onCanceled={setCanceledGame} onBack={back}>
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
        <EmptyState title="No active match" action={<ActionButton treatment="compact-form" onClick={() => void navigate("/open-play/tables")}>Tables</ActionButton>} />
      </section>
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.emptyShell} aria-label="Match unavailable">
        <EmptyState
          title={source.status === "superseded"
            ? "This game can’t resume after the update."
            : "Match unavailable"}
          action={source.status === "unavailable" || source.status === "superseded" ? (
            <div className={s.decisionRow}>
              <ActionButton
                treatment="compact-form"
                onClick={() => {
                  const id = source.status === "superseded"
                    ? source.matchId : new URLSearchParams(window.location.search).get("match");
                  if (id) {
                    try {
                      const marker = source.status === "superseded" ? source.gameId : "1";
                      window.sessionStorage.setItem(`spellwake:unavailable-match:${id}`, marker);
                    } catch {
                      // Ignore private-mode storage errors.
                    }
                  }
                  void navigate("/open-play/tables");
                }}
              >
                Tables
              </ActionButton>
            </div>
          ) : null}
        />
      </section>
    );
  }
  return (
    <RequiredRoom
      loading={<MatchLoadingScreen onLeave={source.onLeave} snapshot={source.snapshot} seatNames={source.seatNames} seatBadges={source.seatBadges} title={source.formatName} />}
      seed={source.matchId ?? source.gameId}
      seatCount={source.snapshot.players.length}
      onBack={source.onLeave}
    >
      {(room) => <LiveMatch key={source.gameId} source={source} room={room} />}
    </RequiredRoom>
  );
}
