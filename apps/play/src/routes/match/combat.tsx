import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type RefObject,
  type ReactElement,
} from "react";
import { motion, useReducedMotion } from "motion/react";
import type {
  PlayerDecision,
  PlayerCombatProbe,
  PlayerCombatProbeRequest,
  PlayerObject,
} from "@spellwake/application-contracts";
import { combatActions, type MatchAction } from "../../match/combat-actions";
import { attackLine, blockLines, blockPreview, confirmedLines, type CombatLine } from "../../match/combat-lines";
import { checkDeclaration, checkedDeclaration, combatProbeStatus, type CombatDeclaration } from "../../match/combat-probe";
import { useDecisionHistory } from "./use-decision-history";
import {
  attackBands,
  attackTarget,
  attackTargets,
  attackWithAll,
  attackWithCreature,
  blockAttacker,
  blockTargets,
  blockWithCreature,
  canAttack,
  canBlock,
  canSkipAttack,
  canSkipBlock,
  canSelectBlocker,
  cancelPending,
  eligibleAttackers,
  EMPTY_ATTACK,
  EMPTY_BLOCK,
  reconcileAttack,
  reconcileBlock,
  type AttackDraft,
  type BlockDraft,
} from "../../match/combat-draft";
import type { ReadyMatch } from "../../match/match-sources";
import { currentObject } from "../../match/automatic-payment";
import { combatTokenSlot } from "../../match/table-model";
import { useAnchors } from "./anchors";
import { buildCurvedArrow, resolveAnchorTargetPoint } from "./arrows";
import { castControl } from "./match-hud.css";
import * as combatStyle from "./combat.css";
import * as s from "./match-table.css";

/** How a card is rimmed while a declaration is being made. */
export type CardMark =
  "linked" | "eligible" | "copper" | "ivory" | "gold" | "teal";
/** A player offered as a defender, chosen as one, marked as a target, or offered as a spell's target. */
export type SeatMark = "offered" | "assigned" | "marked" | "target";
export type { CombatLine } from "../../match/combat-lines";

interface DeclarationDraft {
  attackDraft: AttackDraft;
  bands: readonly (readonly string[])[];
  blockDraft: BlockDraft;
}

const initialDraft: DeclarationDraft = {
  attackDraft: EMPTY_ATTACK, bands: [], blockDraft: EMPTY_BLOCK,
};

export interface CombatUi {
  eligibleAttackers?: ReadonlySet<string>;
  controls?: ReactElement | null;
  marks: ReadonlyMap<string, CardMark>;
  /** Players offered as, or already chosen as, a defender. */
  seatMarks: ReadonlyMap<string, SeatMark>;
  /** Assigned defenders can still be offered for another creature. */
  offeredSeats?: ReadonlySet<string>;
  lines: readonly CombatLine[];
  /** True when the click was this declaration's to take. */
  onCard: (object: PlayerObject) => boolean;
  onSeat: (seatId: string) => boolean;
  primary: MatchAction;
  secondary: MatchAction | null;
  /** Skip only an untouched attack declaration. */
  skip?: MatchAction | null;
  /** Payment puts the way out first and the paying action after it. */
  layout?: "turn" | "payment";
  status: string | null;
}

/**
 * The attack or block being declared, drawn on the table itself: rims on the
 * creatures and players offered, a line for each choice, and the two actions
 * that submit it. Live drafts are checked without committing a command.
 * After the game accepts it, `note` says so until the next decision.
 */
export function useCombat(
  decision: PlayerDecision | null,
  source: ReadyMatch,
): { ui: CombatUi | null; note: string | null; confirmed: CombatLine[] } {
  const domain = decision?.domain ?? null;
  const attack = domain?.kind === "attackers" ? domain : null;
  const block = domain?.kind === "blockers" ? domain : null;
  const key = decision?.decision ?? null;
  const [draft, edit, undo, reset, replace] = useDecisionHistory(() => initialDraft);
  const { attackDraft, bands, blockDraft } = draft;
  const [bandSelection, setBandSelection] = useState<readonly string[] | null>(null);
  const [changed, setChanged] = useState(false);
  const [sent, setSent] = useState<{
    key: string;
    turn: string | undefined;
    step: string | undefined;
    words: string;
    failed: string;
  } | null>(null);
  const [note, setNote] = useState<{
    words: string;
    turn: string | undefined;
    step: string | undefined;
  } | null>(null);
  const [declaration, setDeclaration] = useState<{
    view: ReadyMatch["snapshot"]; lines: CombatLine[];
  } | null>(null);
  const fighting = source.snapshot.turn?.phase === "combat";
  const confirmed = useMemo((): CombatLine[] => {
    if (!fighting) return [];
    const serverCombat = source.snapshot.combat;
    if (serverCombat) return confirmedLines(serverCombat);
    if (!declaration) return [];
    const current = (key: string) => {
      if (!key.startsWith("card:")) return key;
      const obj = currentObject(declaration.view, source.snapshot, key.slice(5)) ??
        combatTokenSlot(declaration.view, source.snapshot, key.slice(5));
      return obj ? "card:" + obj.handle : null;
    };
    return declaration.lines.flatMap((line) => {
      const from = current(line.from), to = current(line.to);
      return from && to ? [{ ...line, from, to }] : [];
    });
  }, [declaration, fighting, source.snapshot]);
  useEffect(() => {
    if (!fighting || attack) setDeclaration(null);
  }, [fighting, attack]);

  // A new decision starts a new draft; an updated one keeps what is still offered.
  const lastKey = useRef<string | null>(null);
  const revision = source.snapshot.throughEventSequence;
  const lastRevision = useRef(revision);
  useLayoutEffect(() => {
    const refreshed = revision !== lastRevision.current;
    lastRevision.current = revision;
    if (key !== lastKey.current) {
      lastKey.current = key;
      reset(initialDraft);
      setBandSelection(null);
      setChanged(false);
      if (key) setNote(null);
      return;
    }
    const attacks = attack && reconcileAttack(attackDraft, attack);
    const blocks = block && reconcileBlock(blockDraft, block);
    if (attacks?.changed || blocks?.changed) {
      reset({
        attackDraft: attacks?.draft ?? EMPTY_ATTACK,
        blockDraft: blocks?.draft ?? EMPTY_BLOCK,
        bands: [],
      });
      setBandSelection(null);
      setChanged(true);
    } else if (refreshed && (attack || block)) {
      // Keep compatible picks but never restore stale handles after a server event.
      reset(draft);
      setBandSelection(null);
    }
  }, [key, revision, attack, block, draft, attackDraft, blockDraft, reset]);

  // What was sent is acknowledged only once the game no longer asks for it.
  const { commandPending, commandError } = source;
  useEffect(() => {
    if (!sent || commandPending) return;
    if (key === sent.key) return;
    if (!commandError) setNote({ words: sent.words, turn: sent.turn, step: sent.step });
    setSent(null);
  }, [sent, commandPending, commandError, key]);

  const hasPending =
    (attack && attackDraft.pending) || (block && blockDraft.pending);
  useEffect(() => {
    if ((!hasPending && !bandSelection) || commandPending) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setBandSelection(null);
      if (hasPending) replace(current => ({
        ...current,
        attackDraft: cancelPending(current.attackDraft),
        blockDraft: cancelPending(current.blockDraft),
      }));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [hasPending, bandSelection, commandPending, replace]);

  const { sendAction } = source;
  const submit = useCallback(
    (
      response: CombatDeclaration | { kind: "decline" },
      words: string,
      failed: string,
    ) => {
      if (!key || commandPending) return;
      setSent({
        key,
        words,
        failed,
        turn: source.snapshot.turn?.number,
        step: source.snapshot.turn?.step,
      });
      setChanged(false);
      void sendAction({ kind: "choose", decision: key, response }, () => {
        const setConfirmed = (lines: CombatLine[]) => setDeclaration({ view: source.snapshot, lines });
        if (response.kind === "decline") setDeclaration(null);
        else if (response.kind === "attackers") {
          setConfirmed(response.assignments.map(({ attacker, defender }) => attackLine(attacker, defender)));
        } else {
          setConfirmed(response.assignments.flatMap(({ blocker, attackers }) => blockLines(blocker, attackers)));
        }
      });
    },
    [key, sendAction, commandPending, source.snapshot],
  );

  const [answer, setAnswer] = useState<{
    key: string;
    result: PlayerCombatProbe | null;
  } | null>(null);
  const currentProposal = useMemo((): CombatDeclaration | null => {
    if (attack) {
      const groups = attackBands(attackDraft, attack, bands, bandSelection ?? []);
      return { kind: "attackers", assignments: groups.assignments };
    }
    if (block) {
      return {
        kind: "blockers",
        assignments: [...blockDraft.assigned].map(([blocker, chosen]) => ({
          blocker,
          attackers: [...chosen],
        })),
      };
    }
    return null;
  }, [attack, block, attackDraft, bands, bandSelection, blockDraft]);
  const { probeCombat, snapshot: { viewerSeatId, basis } } = source;
  const probeKey = currentProposal && key
    ? JSON.stringify([key, basis, viewerSeatId, currentProposal])
    : null;
  useEffect(() => {
    if (!currentProposal || !key || !probeCombat || !probeKey) return;
    const request: PlayerCombatProbeRequest = {
      viewerSeatId,
      command: {
        requestId: crypto.randomUUID(),
        basis,
        action: { kind: "choose", decision: key, response: currentProposal },
      },
    };
    return checkDeclaration(probeCombat, request, (result) =>
      setAnswer({ key: probeKey, result }),
    );
  }, [probeKey, currentProposal, key, viewerSeatId, basis, probeCombat]);
  const liveProbe = answer && answer.key === probeKey ? answer.result : null;

  const ui = useMemo((): (CombatUi & { proposal?: CombatDeclaration }) | null => {
    const failed =
      sent && sent.key === key && commandError && !commandPending
        ? sent.failed
        : null;
    const edited = () => {
      setSent(null);
      setChanged(false);
    };
    function change(patch: Partial<DeclarationDraft>) {
      edited();
      edit(current => {
        const next = { ...current, ...patch };
        if (next.attackDraft === current.attackDraft &&
            next.blockDraft === current.blockDraft &&
            next.bands === current.bands) return current;
        return next;
      });
    }
    function onUndo() {
      if (commandPending) return;
      edited();
      if (undo) undo();
      else reset(initialDraft);
    }
    // A team restart is a server command affecting earlier teammates. Only show
    // it in actual team games, and never let the local Back shortcut invoke it.
    const isTeamMatch = source.snapshot.players.some(
      (player) => player.teamId !== undefined || Boolean(player.sharedTeamLife),
    );
    const restart = isTeamMatch && (attack ?? block)?.allowRestart ? (
      <button type="button" className={castControl} disabled={commandPending}
        onClick={() => submit({ kind: "decline" }, "Team restarted", "Couldn’t restart team combat.")}>
        {attack ? "Restart team attacks" : "Restart team blocks"}
      </button>
    ) : null;
    if (attack) {
      const groups = attackBands(attackDraft, attack, bands, bandSelection ?? []);
      const targets = attackTargets(attackDraft, attack);
      const all =
        !attackDraft.pending && !attackDraft.assigned.size
          ? attackWithAll(attack)
          : null;
      const eligible = eligibleAttackers(attackDraft, attack, targets, liveProbe);
      const marks = new Map<string, CardMark>();
      for (const { attacker } of attack.choices) {
        if (
          attackDraft.assigned.has(attacker) ||
          attackDraft.pending?.has(attacker)
        )
          marks.set(attacker, "gold");
        else if (eligible.has(attacker)) marks.set(attacker, "teal");
      }
      const seatMarks = new Map<string, SeatMark>();
      const offeredSeats = new Set<string>();
      for (const target of targets) {
        if (target.kind === "seat") {
          offeredSeats.add(target.seatId);
          seatMarks.set(target.seatId, "offered");
        }
        if (target.kind === "object") marks.set(target.handle, "teal");
      }
      const lines: CombatLine[] = [];
      if (attackDraft.pending && !commandPending) {
        for (const attacker of attackDraft.pending)
          lines.push({ from: "card:" + attacker, to: "cursor", tone: "preview" });
      }
      for (const [attacker, target] of attackDraft.assigned) {
        if (target.kind === "seat" && !offeredSeats.has(target.seatId)) seatMarks.set(target.seatId, "assigned");
        if (target.kind === "object" && !marks.has(target.handle))
          marks.set(target.handle, "gold");
        if (target.kind !== "stack") {
          const line = attackLine(attacker, target);
          // Only a duel has one unambiguous opposing portrait.
          if (source.snapshot.players.length > 2) line.directional = false;
          lines.push(line);
        }
      }
      // Banding is optional. Keep the same table targets and action rail,
      // but never submit an attack while the group is being edited.
      if (bandSelection) {
        marks.clear();
        for (const id of groups.offered) marks.set(id, "teal");
        for (const id of groups.membership.keys()) marks.set(id, "linked");
        for (const id of bandSelection) marks.set(id, "gold");
        return {
          marks, seatMarks, lines,
          onSeat: () => false,
          onCard: ({ handle }) => {
            if (commandPending) return true;
            const index = groups.membership.get(handle);
            if (index !== undefined && !bandSelection.length) {
              change({ bands: groups.saved.filter((_, i) => i !== index) });
            } else if (bandSelection.includes(handle)) {
              setBandSelection(bandSelection.filter(id => id !== handle));
            } else if (groups.offered.has(handle)) {
              setBandSelection([...bandSelection, handle]);
            }
            return true;
          },
          primary: {
            label: "Form band", disabled: commandPending || !groups.canForm,
            onActivate: () => {
              if (commandPending || !groups.canForm) return;
              change({ bands: [...groups.saved, bandSelection] });
              setBandSelection(null);
            },
          },
          secondary: {
            label: "Back", disabled: commandPending,
            onActivate: () => setBandSelection(bandSelection.length ? bandSelection.slice(0, -1) : null),
          },
          status: bandSelection.length ? "Choose band members" : groups.saved.length
            ? "Choose a leader or click a band to split it"
            : "Choose a band leader",
        };
      }
      for (const group of groups.saved) {
        for (const member of group.slice(1))
          lines.push({ from: "card:" + group[0], to: "card:" + member, tone: "gold" });
      }
      const proposal: CombatDeclaration = { kind: "attackers", assignments: groups.assignments };
      return {
        proposal,
        eligibleAttackers: eligible,
        marks,
        seatMarks,
        offeredSeats,
        lines,
        controls: !attackDraft.pending && (groups.offered.size || groups.saved.length) ? (
          <button type="button" className={castControl} aria-pressed={groups.saved.length > 0}
            disabled={commandPending} onClick={() => setBandSelection([])}>
            {groups.saved.length ? "Edit bands" : "Band attackers"}
            {groups.saved.length > 0 && <span>{groups.saved.length}</span>}
          </button>
        ) : !attackDraft.pending && !attackDraft.assigned.size ? restart : null,
        onCard: (object) => {
          if (commandPending) return true;
          const asTarget = targets.find(
            (target) =>
              target.kind === "object" && target.handle === object.handle,
          );
          if (asTarget) {
            change({ attackDraft: attackTarget(attackDraft, attack, asTarget) });
            return true;
          }
          if (
            !attack.choices.some((choice) => choice.attacker === object.handle)
          )
            return false;
          change({
            attackDraft: attackWithCreature(attackDraft, attack, object.handle),
            bands: groups.membership.has(object.handle)
              ? groups.saved.filter(group => !group.includes(object.handle))
              : bands,
          });
          return true;
        },
        onSeat: (seatId) => {
          // A portrait is a defender only while a creature waits for one.
          if (!attackDraft.pending) return false;
          if (commandPending) return true;
          if (!offeredSeats.has(seatId)) return false;
          change({ attackDraft: attackTarget(attackDraft, attack, { kind: "seat", seatId }) });
          return true;
        },
        ...combatActions({
          kind: "attackers",
          count: attackDraft.assigned.size,
          choosing: !!attackDraft.pending,
          busy: commandPending,
          canDeclare: canAttack(attackDraft, attack, liveProbe),
          onAll: all && (() => change({ attackDraft: all })),
          onUndo,
          onDeclare: () =>
            submit(
              proposal,
              "Attackers declared",
              "Couldn’t declare attackers.",
            ),
          onSkip: canSkipAttack(attack, liveProbe)
            ? () =>
                submit(
                  { kind: "attackers", assignments: [] },
                  "No attackers declared",
                  "Couldn’t declare attackers.",
                )
            : null,
        }),
        status:
          failed ??
          (changed
            ? "Attack selection changed."
            : attackDraft.pending
              ? "Choose a defender"
              : combatProbeStatus(liveProbe, "attackers") ??
                (!canSkipAttack(attack, liveProbe) && !canAttack(attackDraft, attack, liveProbe)
                  ? "Assign required attackers"
                  : null)),
      };
    }
    if (block) {
      const targets = blockTargets(blockDraft, block);
      const marks = new Map<string, CardMark>();
      const { lines, attackers, defenders } = blockPreview(
        confirmed, block, blockDraft, source.snapshot.viewerSeatId,
      );
      for (const attacker of attackers) marks.set(attacker, "copper");
      for (const choice of block.choices) {
        if (!Number(choice.maximum) || !canSelectBlocker(blockDraft, block, choice.blocker, liveProbe)) continue;
        marks.set(
          choice.blocker,
          blockDraft.assigned.has(choice.blocker) ||
            blockDraft.pending === choice.blocker
            ? "gold"
            : "teal",
        );
      }
      for (const target of targets) marks.set(target, "teal");
      const menaceDeficit = liveProbe?.menaceDeficits?.[0];
      if (menaceDeficit) marks.set(menaceDeficit.attacker, "gold");
      const pending = blockDraft.pending;
      const choosing = !!pending && !blockDraft.assigned.has(pending);
      if (
        pending &&
        !commandPending &&
        targets.some(
          (target) => !blockDraft.assigned.get(pending)?.includes(target),
        )
      )
        lines.push({ from: `card:${pending}`, to: "cursor", tone: "preview" });
      const proposal: CombatDeclaration = {
        kind: "blockers",
        assignments: [...blockDraft.assigned].map(
          ([blocker, chosen]) => ({ blocker, attackers: [...chosen] }),
        ),
      };
      return {
        proposal,
        marks,
        seatMarks: new Map([...defenders].map(id => [id, "assigned"] as const)),
        controls: !pending && !blockDraft.assigned.size ? restart : null,
        lines,
        onCard: (object) => {
          if (commandPending) return true;
          if (targets.includes(object.handle)) {
            change({ blockDraft: blockAttacker(blockDraft, block, object.handle) });
            return true;
          }
          if (!block.choices.some((choice) => choice.blocker === object.handle))
            return false;
          change({ blockDraft: blockWithCreature(blockDraft, block, object.handle) });
          return true;
        },
        // Players are never block targets, so portraits keep moving the camera.
        onSeat: () => false,
        ...combatActions({
          kind: "blockers",
          count: blockDraft.assigned.size,
          choosing,
          busy: commandPending,
          canDeclare: canBlock(blockDraft, block, liveProbe),
          onUndo,
          onDeclare: () =>
            submit(
              proposal,
              "Blocks declared",
              "Couldn’t declare blockers.",
            ),
          onSkip: canSkipBlock(block, liveProbe)
            ? () =>
                submit(
                  { kind: "blockers", assignments: [] },
                  "No blocks declared",
                  "Couldn’t declare blockers.",
                )
            : null,
        }),
        status:
          failed ??
          (changed
            ? "Block selection changed."
            : combatProbeStatus(liveProbe, "blockers") ??
              (choosing
                ? "Choose an attacker"
                : block.required.some(id => !blockDraft.assigned.has(id))
                  ? "Assign required blockers"
                  : null)),
      };
    }
    return null;
  }, [
    attack,
    block,
    attackDraft,
    bands,
    bandSelection,
    blockDraft,
    changed,
    commandPending,
    commandError,
    sent,
    key,
    submit,
    edit,
    undo,
    reset,
    confirmed,
    liveProbe,
    source.snapshot.viewerSeatId,
    source.snapshot.players.length,
  ]);
  const needsSubmitCheck = Boolean(
    probeCombat &&
    ui &&
    !ui.primary.disabled &&
    !ui.primary.cancelOnly &&
    ui.proposal?.assignments.length,
  );
  return {
    ui: ui && needsSubmitCheck && ui.proposal
      ? checkedDeclaration(ui, ui.proposal.kind, liveProbe)
      : ui,
    note:
      !ui &&
      note &&
      note.turn === source.snapshot.turn?.number &&
      note.step === source.snapshot.turn?.step
        ? note.words
        : null,
    confirmed,
  };
}

type Point = { x: number; y: number };

function linkPath(from: Point, to: Point): string | null {
  const curve = buildCurvedArrow(from, to);
  if (!curve) return null;
  const [start, first, second, end] = curve;
  return `M ${start} C ${first} ${second} ${end}`;
}

/** One pointer subscription for the whole group, independent of its size. */
function CombatAim({
  root,
  sources,
}: {
  root: RefObject<SVGSVGElement | null>;
  sources: readonly { key: string; from: Point; clip: string }[];
}) {
  const [cursor, setCursor] = useState<Point | null>(null);
  useEffect(() => {
    const clear = () => setCursor(null);
    const move = (event: PointerEvent) => {
      const bounds = root.current?.getBoundingClientRect();
      if (event.pointerType === "touch" || !bounds) return clear();
      setCursor({
        x: event.clientX - bounds.left,
        y: event.clientY - bounds.top,
      });
    };
    const leave = (event: PointerEvent) => {
      if (!event.relatedTarget) clear();
    };
    window.addEventListener("pointermove", move, { passive: true });
    window.addEventListener("pointerout", leave);
    window.addEventListener("blur", clear);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerout", leave);
      window.removeEventListener("blur", clear);
    };
  }, [root]);
  if (!cursor) return null;
  return sources.map(({ key, from, clip }) => {
    const d = linkPath(from, cursor);
    return d && (
      <path
        key={key}
        clipPath={clip}
        d={d}
        className={combatStyle.link}
        data-tone="preview"
        markerEnd="url(#combat-head-preview)"
      />
    );
  });
}

/**
 * The lines of a declaration, drawn over the table from each card to its
 * target. Endpoints are measured from the cards and portraits themselves, so
 * they follow the camera; a new line draws itself in.
 */
export function CombatLines({
  lines,
  follow,
}: {
  lines: readonly CombatLine[];
  /** Changes whenever the cards may have moved. */
  follow: unknown;
}): ReactElement {
  const root = useRef<SVGSVGElement>(null);
  const reduced = useReducedMotion();
  const [hover, setHover] = useState<string | null>(null);
  const hasDirectional = lines.some((line) => line.directional);
  useEffect(() => {
    if (!hasDirectional) return;
    const track = (event: Event) => setHover(event.target instanceof Element ?
      event.target.closest<HTMLElement>("[data-anchor]")?.dataset.anchor ?? null : null);
    window.addEventListener("pointerover", track);
    window.addEventListener("focusin", track);
    return () => {
      window.removeEventListener("pointerover", track);
      window.removeEventListener("focusin", track);
      setHover(null);
    };
  }, [hasDirectional]);
  const anchorNames = [...new Set([
      ...lines.flatMap((line) => [
        line.from,
        ...(line.tone === "preview" ? [] : [line.to]),
        ...(line.to.startsWith("seat:")
          ? [`seat-board:${line.to.slice(5)}`]
          : []),
      ]),
    ])];
  const { rects, width, height } = useAnchors(root, anchorNames, follow);
  const point = (name: string) =>
    resolveAnchorTargetPoint(rects, width, height, name);
  // Each curve is center to center. Hide just its own source rectangle
  // so another line can still land on that card.
  const id = useId();
  const clips = new Map([...new Set(lines.map(line => line.from))].map(
    (key, index) => [key, `${id}-source-${index}`],
  ));
  const clipFor = (key: string) => `url(#${clips.get(key)})`;
  const aiming = lines.flatMap(({ from: key, tone }) => {
    const from = tone === "preview" && point(key);
    return from ? [{ key, from, clip: clipFor(key) }] : [];
  });
  return (
    <svg ref={root} className={s.lines} aria-hidden="true" focusable="false">
      <defs>
        {[...clips].map(([key, clip]) => {
          const r = rects.get(key);
          return r && (
            <clipPath key={key} id={clip}>
              <path clipRule="evenodd"
                d={`M0 0H${width}V${height}H0Z M${r.left} ${r.top}h${r.width}v${r.height}h${-r.width}Z`} />
            </clipPath>
          );
        })}
        {(["copper", "gold", "preview"] as const).map((tone) => (
          <marker
            key={tone}
            id={`combat-head-${tone}`}
            markerUnits="userSpaceOnUse"
            markerWidth="16"
            markerHeight="16"
            refX="11"
            refY="8"
            viewBox="0 0 16 16"
            orient="auto"
          >
            <path
              d="M2 2 L12 8 L2 14 Z"
              className={tone === "copper" ? s.lineHead : combatStyle.head}
              data-tone={tone}
            />
          </marker>
        ))}
      </defs>
      {aiming.length > 0 && <CombatAim root={root} sources={aiming} />}
      {lines.map((line) => {
        if (line.tone === "preview") return null;
        const from = point(line.from);
        if (!from) return null;
        const to = point(line.to);
        const source = rects.get(line.from);
        if (line.directional && to && source && hover !== line.from) {
          const angle = Math.atan2(to.y - from.y, to.x - from.x);
          const distance = 9 + Math.min(
            source.width / (2 * Math.abs(Math.cos(angle))),
            source.height / (2 * Math.abs(Math.sin(angle))),
          );
          return <path key={line.from} d="M-5,-11 L1,0 L-5,11 L-1,11 L6,0 L-1,-11 Z"
            className={s.lineHead} data-tone="copper"
            transform={`translate(${from.x} ${from.y}) rotate(${angle * 180 / Math.PI}) translate(${distance} 0)`} />;
        }
        const d = to && linkPath(from, to);
        if (!d) return null;
        return (
          <motion.path
            key={`${line.from}>${line.to}`}
            clipPath={clipFor(line.from)}
            d={d}
            className={line.tone === "copper" ? s.line : combatStyle.link}
            data-tone={line.tone}
            markerEnd={`url(#combat-head-${line.tone})`}
            initial={reduced ? false : { pathLength: 0, opacity: 0 }}
            animate={{ pathLength: 1, opacity: 1 }}
            transition={
              reduced
                ? { duration: 0 }
                : { duration: 0.42, ease: [0.22, 1, 0.36, 1] }
            }
          />
        );
      })}
    </svg>
  );
}
