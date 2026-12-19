import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
  type ReactElement,
} from "react";
import { motion, useReducedMotion } from "motion/react";
import type {
  PlayerDecision,
  PlayerObject,
} from "@spellwake/application-contracts";
import { combatActions, type MatchAction } from "../../match/combat-actions";
import {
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
  cancelPending,
  eligibleAttackers,
  EMPTY_ATTACK,
  EMPTY_BLOCK,
  publishedAttackers,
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
import * as combatStyle from "./combat.css";
import * as s from "./match-table.css";

/** How a card is rimmed while a declaration is being made. */
export type CardMark =
  "linked" | "eligible" | "copper" | "ivory" | "gold" | "teal";
/** A player offered as a defender, chosen as one, marked as a target, or offered as a spell's target. */
export type SeatMark = "offered" | "assigned" | "marked" | "target";
export interface CombatLine {
  /** Anchors named `card:<handle>` or `seat:<seatId>`. */
  from: string;
  to: string;
  tone: "copper" | "gold" | "preview";
  /** A known attacker aimed at a seat only needs a direction marker at rest. */
  directional?: boolean;
}
export interface CombatUi {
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
  /** Skip only this attack declaration, including after a tentative selection. */
  skip?: MatchAction | null;
  /** Individual picks keep selection order. A group reads across the board. */
  badges?: { handles: readonly string[]; grouped: boolean };
  /** Payment puts the way out first and the paying action after it. */
  layout?: "turn" | "payment";
  status: string | null;
}

/**
 * The attack or block being declared, drawn on the table itself: rims on the
 * creatures and players offered, a line for each choice, and the two actions
 * that submit it. Nothing is sent until Attack, Block or the empty choice.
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
  const [attackDraft, setAttackDraft] = useState<AttackDraft>(EMPTY_ATTACK);
  const [grouped, setGrouped] = useState(false);
  const [blockDraft, setBlockDraft] = useState<BlockDraft>(EMPTY_BLOCK);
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
    if (serverCombat) {
      const lines: CombatLine[] = [];
      for (const { attacker, defender } of serverCombat.attackers ?? []) {
        lines.push({
          from: "card:" + attacker,
          to:
            defender.kind === "seat"
              ? "seat:" + defender.seatId
              : "card:" + defender.handle,
          directional: defender.kind === "seat",
          tone: "copper",
        });
      }
      for (const { blocker, attackers } of serverCombat.blockers ?? []) {
        for (const attacker of attackers) {
          lines.push({
            from: "card:" + blocker,
            to: "card:" + attacker,
            tone: "gold",
          });
        }
      }
      if (lines.length > 0) return lines;
    }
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
  useEffect(() => {
    if (key !== lastKey.current) {
      lastKey.current = key;
      setAttackDraft(EMPTY_ATTACK);
      setGrouped(false);
      setBlockDraft(EMPTY_BLOCK);
      setChanged(false);
      if (key) setNote(null);
      return;
    }
    if (attack) {
      const next = reconcileAttack(attackDraft, attack);
      if (next.changed) {
        setAttackDraft(next.draft);
        setChanged(true);
      }
    }
    if (block) {
      const next = reconcileBlock(blockDraft, block);
      if (next.changed) {
        setBlockDraft(next.draft);
        setChanged(true);
      }
    }
  }, [key, attack, block, attackDraft, blockDraft]);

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
    if (!hasPending || commandPending) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setAttackDraft(cancelPending);
      setBlockDraft(cancelPending);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [hasPending, commandPending]);

  const { sendAction } = source;
  const submit = useCallback(
    (
      response:
        | {
            kind: "attackers";
            assignments: { attacker: string; defender: AttackTargetValue }[];
          }
        | {
            kind: "blockers";
            assignments: { blocker: string; attackers: string[] }[];
          },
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
        if (response.kind === "attackers") {
          setConfirmed(response.assignments.map(({ attacker, defender }) => ({
            from: "card:" + attacker,
            to: defender.kind === "seat" ? "seat:" + defender.seatId : "card:" + defender.handle,
            directional: defender.kind === "seat", tone: "copper",
          })));
        } else {
          setConfirmed(response.assignments.flatMap(({ blocker, attackers }) =>
            attackers.map((attacker) => ({
              from: "card:" + blocker, to: "card:" + attacker, tone: "gold" as const,
            }))));
        }
      });
    },
    [key, sendAction, commandPending, source.snapshot],
  );

  const ui = useMemo((): CombatUi | null => {
    const failed =
      sent && sent.key === key && commandError && !commandPending
        ? sent.failed
        : null;
    const edited = () => {
      setSent(null);
      setChanged(false);
    };
    if (attack) {
      const targets = attackTargets(attackDraft, attack);
      const all =
        !attackDraft.pending && !attackDraft.assigned.size
          ? attackWithAll(attack)
          : null;
      const eligible = eligibleAttackers(attackDraft, attack, targets);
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
        if (target.kind !== "stack")
          lines.push({
            from: `card:${attacker}`,
            to:
              target.kind === "seat"
                ? `seat:${target.seatId}`
                : `card:${target.handle}`,
            tone: "copper",
          });
      }
      return {
        marks,
        seatMarks,
        offeredSeats,
        lines,
        badges: { handles: [...attackDraft.assigned.keys()], grouped },
        onCard: (object) => {
          if (commandPending) return true;
          const asTarget = targets.find(
            (target) =>
              target.kind === "object" && target.handle === object.handle,
          );
          if (asTarget) {
            edited();
            setAttackDraft((draft) => attackTarget(draft, attack, asTarget));
            return true;
          }
          if (
            !attack.choices.some((choice) => choice.attacker === object.handle)
          )
            return false;
          edited();
          if (!attackDraft.assigned.size) setGrouped(false);
          setAttackDraft((draft) =>
            attackWithCreature(draft, attack, object.handle),
          );
          return true;
        },
        onSeat: (seatId) => {
          // A portrait is a defender only while a creature waits for one.
          if (!attackDraft.pending) return false;
          if (commandPending) return true;
          if (!offeredSeats.has(seatId)) return false;
          edited();
          setAttackDraft((draft) =>
            attackTarget(draft, attack, { kind: "seat", seatId }),
          );
          return true;
        },
        ...combatActions({
          kind: "attackers",
          count: attackDraft.assigned.size,
          choosing: !!attackDraft.pending,
          busy: commandPending,
          canDeclare: canAttack(attackDraft, attack),
          onAll:
            all &&
            (() => {
              edited();
              setGrouped(true);
              setAttackDraft(all);
            }),
          onClear: () => {
            edited();
            setAttackDraft(cancelPending);
          },
          onDeclare: () =>
            submit(
              {
                kind: "attackers",
                assignments: [...attackDraft.assigned].map(
                  ([attacker, defender]) => ({ attacker, defender }),
                ),
              },
              "Attackers declared",
              "Couldn’t declare attackers.",
            ),
          onSkip: canSkipAttack(attack)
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
              : null),
      };
    }
    if (block) {
      const targets = blockTargets(blockDraft, block);
      const marks = new Map<string, CardMark>();
      const attackers = publishedAttackers(block);
      for (const attacker of attackers) marks.set(attacker, "copper");
      for (const choice of block.choices) {
        if (!Number(choice.maximum)) continue;
        marks.set(
          choice.blocker,
          blockDraft.assigned.has(choice.blocker) ||
            blockDraft.pending === choice.blocker
            ? "gold"
            : "teal",
        );
      }
      for (const target of targets) marks.set(target, "teal");
      const defender = block.defendingSeatId ?? source.snapshot.viewerSeatId;
      const lines: CombatLine[] = [
        // The attacks already declared stay drawn while blocks are chosen.
        ...attackers.map((attacker): CombatLine => ({
          from: `card:${attacker}`,
          to: `seat:${defender}`,
          tone: "copper",
          directional: true,
        })),
        ...[...blockDraft.assigned].flatMap(([blocker, chosen]) =>
          chosen.map((attacker): CombatLine => ({
            from: `card:${blocker}`,
            to: `card:${attacker}`,
            tone: "gold",
          })),
        ),
      ];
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
      return {
        marks,
        seatMarks: new Map([[defender, "assigned"]]),
        lines,
        onCard: (object) => {
          if (commandPending) return true;
          if (targets.includes(object.handle)) {
            edited();
            setBlockDraft((draft) =>
              blockAttacker(draft, block, object.handle),
            );
            return true;
          }
          if (!block.choices.some((choice) => choice.blocker === object.handle))
            return false;
          edited();
          setBlockDraft((draft) =>
            blockWithCreature(draft, block, object.handle),
          );
          return true;
        },
        // Players are never block targets, so portraits keep moving the camera.
        onSeat: () => false,
        ...combatActions({
          kind: "blockers",
          count: blockDraft.assigned.size,
          choosing,
          busy: commandPending,
          canDeclare: canBlock(blockDraft, block),
          onClear: () => {
            edited();
            setBlockDraft(EMPTY_BLOCK);
          },
          onDeclare: () =>
            submit(
              {
                kind: "blockers",
                assignments: [...blockDraft.assigned].map(
                  ([blocker, chosen]) => ({ blocker, attackers: [...chosen] }),
                ),
              },
              "Blocks declared",
              "Couldn’t declare blockers.",
            ),
          onSkip: canSkipBlock(block)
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
            : choosing
              ? "Choose an attacker"
              : "Choose blockers"),
      };
    }
    return null;
  }, [
    attack,
    block,
    attackDraft,
    grouped,
    blockDraft,
    changed,
    commandPending,
    commandError,
    sent,
    key,
    submit,
    source.snapshot.viewerSeatId,
  ]);
  return {
    ui,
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
type AttackTargetValue = NonNullable<
  ReturnType<AttackDraft["assigned"]["get"]>
>;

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
  sources: readonly { key: string; from: Point }[];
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
  return sources.map(({ key, from }) => {
    const d = linkPath(from, cursor);
    return d && (
      <path
        key={key}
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
  badges,
}: {
  lines: readonly CombatLine[];
  badges?: CombatUi["badges"];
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
  const numbered = badges?.handles ?? [];
  const anchorNames = [...new Set([
      ...numbered.map((handle) => "card:" + handle),
      ...lines.flatMap((line) => [
        line.from,
        ...(line.tone === "preview" ? [] : [line.to]),
        ...(line.to.startsWith("seat:")
          ? [`seat-board:${line.to.slice(5)}`]
          : []),
      ]),
    ])];
  const { rects, width, height } = useAnchors(root, anchorNames, follow);
  const left = (handle: string) => rects.get("card:" + handle)?.left ?? Infinity;
  const order = badges?.grouped ? [...numbered].sort((a, b) => left(a) - left(b)) : numbered;
  const point = (name: string) =>
    resolveAnchorTargetPoint(rects, width, height, name);
  const aiming = lines.flatMap(({ from: key, tone }) => {
    const from = tone === "preview" && point(key);
    return from ? [{ key, from }] : [];
  });
  return (
    <svg ref={root} className={s.lines} aria-hidden="true" focusable="false">
      <defs>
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
      {order.map((handle, index) => {
        const rect = rects.get("card:" + handle);
        if (!rect || rect.width < 22) return null;
        const r = Math.max(9, Math.min(15, rect.width * 0.14));
        return (
          <g key={handle} transform={`translate(${rect.right - 3} ${rect.top + 3})`}>
            <circle r={r} className={combatStyle.badge} />
            <text textAnchor="middle" dy=".35em" className={combatStyle.ordinal}>
              {index + 1}
            </text>
          </g>
        );
      })}
      {aiming.length > 0 && <CombatAim root={root} sources={aiming} />}
      {lines.map((line) => {
        if (line.tone === "preview") return null;
        const from = point(line.from);
        if (!from) return null;
        const to = resolveAnchorTargetPoint(rects, width, height, line.to, line.directional);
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
        // End each block on the near half of the attacker, clear of its stats.
        const attacker = line.tone === "gold" ? rects.get(line.to) : null;
        let tip = to;
        if (attacker && to) {
          const dx = from.x - to.x, dy = from.y - to.y;
          const inset = Math.min(0.4, 0.32 / Math.hypot(dx / attacker.width, dy / attacker.height));
          tip = { x: to.x + dx * inset, y: to.y + dy * inset };
        }
        const d = tip && linkPath(from, tip);
        if (!d) return null;
        return (
          <motion.path
            key={`${line.from}>${line.to}`}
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
