import { useLayoutEffect, useRef, useState, type ReactElement } from "react";
import { useDecisionHistory } from "./use-decision-history";
import { QuantityControl } from "@spellwake/ui";
import * as fields from "./decision-fields.css";
import type { PlayerDecision } from "@spellwake/application-contracts";
import { targetKey } from "../../match/combat-draft";
import {
  adjustDamage,
  amountsOf,
  assignedOf,
  canConfirmDamage,
  canMinus,
  canPlus,
  damageAssignments,
  reconcileDamage,
  selectSource,
  startDamage,
  type DamageDraft,
} from "../../match/damage-draft";
import type { ReadyMatch } from "../../match/match-sources";
import { useAnchors } from "./anchors";
import type { CardMark, CombatUi } from "./combat";
import * as page from "./match.css";
import * as s from "./match-table.css";

/** One target's amount and its two buttons, hung from the card or portrait. */
export interface DamagePill {
  key: string;
  /** `card:<handle>` or `seat:<seatId>`. */
  anchor: string;
  /** Who or what receives it, for the buttons' names. */
  name: string;
  amount: number;
  minus: (() => void) | null;
  plus: (() => void) | null;
}
export interface DamageSourceView {
  source: string;
  name: string;
  face: string | undefined;
  total: number;
  assigned: number;
  active: boolean;
  select: () => void;
}
export interface DamageUi extends CombatUi {
  pills: readonly DamagePill[];
  sources: readonly DamageSourceView[];
}

/**
 * Combat damage being assigned, on the table itself: the active source and
 * its targets rimmed in gold, a pill of minus, amount and plus beside each
 * target, and Confirm, which sends every source together. Nothing is sent
 * before that, and a failed send leaves every amount as it was.
 */
export function useDamage(
  decision: PlayerDecision | null,
  source: ReadyMatch,
  describe: (handle: string) => { name: string; face: string | undefined },
): DamageUi | null {
  const domain =
    decision?.domain.kind === "combat-damage" ? decision.domain : null;
  const key = domain ? (decision?.decision ?? null) : null;
  const [draft, edit, undo, reset, replace] = useDecisionHistory<DamageDraft>(
    () => domain ? startDamage(domain) : { active: null, amounts: new Map() },
  );
  const revision = source.snapshot.throughEventSequence;
  const previous = useRef({ key, domain, revision });
  const [changed, setChanged] = useState(false);
  const [sentKey, setSentKey] = useState<string | null>(null);

  // Switching sources is navigation. Only a point transfer adds an undo step.
  useLayoutEffect(() => {
    const before = previous.current;
    previous.current = { key, domain, revision };
    if (!domain || key !== before.key || !before.domain) {
      if (key !== before.key) {
        reset(domain ? startDamage(domain) : { active: null, amounts: new Map() });
        setChanged(false);
        setSentKey(null);
      }
      return;
    }
    if (before.domain === domain && before.revision === revision) return;
    const next = reconcileDamage(draft, before.domain, domain);
    if (next.changed || before.revision !== revision) reset(next.draft);
    if (next.changed) setChanged(true);
  }, [domain, key, revision, draft, reset]);

  if (!domain || !key) return null;

  const { commandPending, commandError, sendAction, seatNames } = source;
  const sending = commandPending;
  const failed = sentKey === key && !commandPending && Boolean(commandError);
  const active = domain.sources.find((entry) => entry.source === draft.active);

  const marks = new Map<string, CardMark>();
  const seatMarks = new Map<string, "offered" | "assigned" | "marked">();
  for (const entry of domain.sources)
    marks.set(entry.source, entry === active ? "gold" : "eligible");
  const pills: DamagePill[] = [];
  if (active) {
    const amounts = amountsOf(draft, active);
    active.targets.forEach((target, index) => {
      if (target.kind === "stack") return;
      const seat = target.kind === "seat";
      if (seat) seatMarks.set(target.seatId, "marked");
      else marks.set(target.handle, "gold");
      const name = seat
        ? (seatNames.get(target.seatId) ?? "")
        : describe(target.handle).name;
      const press = (delta: 1 | -1) => () =>
        edit((current) =>
          adjustDamage(current, domain, active.source, index, delta),
        );
      pills.push({
        key: `${active.source}>${targetKey(target)}`,
        anchor: seat ? `seat:${target.seatId}` : `card:${target.handle}`,
        name,
        amount: amounts[index] ?? 0,
        minus: !sending && canMinus(draft, active, index) ? press(-1) : null,
        plus: !sending && canPlus(draft, active, index) ? press(1) : null,
      });
    });
  }

  return {
    marks,
    seatMarks,
    lines: [],
    pills,
    sources: domain.sources.map((entry) => ({
      source: entry.source,
      ...describe(entry.source),
      total: Number(entry.total) || 0,
      assigned: assignedOf(draft, entry),
      active: entry === active,
      select: () =>
        replace((current) => selectSource(current, domain, entry.source)),
    })),
    // One of your own sources chooses whose targets carry the controls.
    onCard: (object) => {
      if (!domain.sources.some((entry) => entry.source === object.handle))
        return false;
      replace((current) => selectSource(current, domain, object.handle));
      return true;
    },
    // A portrait keeps moving the camera: its pill is the damage control.
    onSeat: () => false,
    primary: {
      label: "Confirm",
      disabled: !canConfirmDamage(draft, domain),
      pending: sending,
      onActivate: () => {
        if (commandPending || !canConfirmDamage(draft, domain)) return;
        setSentKey(key);
        setChanged(false);
        void sendAction({
          kind: "choose",
          decision: key,
          response: {
            kind: "combat-damage",
            assignments: damageAssignments(draft, domain),
          },
        });
      },
    },
    secondary: undo ? { label: "Undo", disabled: commandPending, onActivate: undo } : null,
    status: failed
      ? "Couldn’t assign damage."
      : changed
        ? "Damage assignment changed."
        : null,
  };
}

/** Keep labels and numeric controls together when the board is too small
 * or a target is outside the current camera view. */
function DamageControl({ pill }: { pill: DamagePill }): ReactElement {
  return (
    <QuantityControl
      treatment="joined"
      label={`Damage to ${pill.name}`}
      value={pill.amount}
      canDecrease={!!pill.minus}
      canIncrease={!!pill.plus}
      onDecrease={() => pill.minus?.()}
      onIncrease={() => pill.plus?.()}
    />
  );
}

export function DamagePills({
  pills,
  prefer = "under",
  follow,
  clearBottom = 0,
}: {
  pills: readonly DamagePill[];
  prefer?: "under" | "over";
  follow: unknown;
  clearBottom?: number;
}): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const anchors = pills.length
    ? [
        ...pills.map(({ anchor }) => anchor.replace(/^seat:/, "seat-board:")),
        "frame:hud-side",
        "frame:hud-players",
      ]
    : [];
  const { rects, width, height } = useAnchors(root, anchors, follow);
  const side = rects.get("frame:hud-side");
  const ceiling = (rects.get("frame:hud-players")?.bottom ?? 0) + 8;
  const floor = height - clearBottom - 8;
  const rail =
    side && side.width < width * 0.6 && side.top < height * 0.7 ? side : null;
  const halfWidth = 72;
  const halfHeight = 24;
  const placed: { pill: DamagePill; x: number; y: number }[] = [];
  for (const pill of pills) {
    const rect = rects.get(pill.anchor.replace(/^seat:/, "seat-board:"));
    if (!rect || (pill.anchor.startsWith("card:") && rect.width < 72)) break;
    let x = rect.left + rect.width / 2;
    let y = prefer === "over" ? rect.top - halfHeight - 8 : rect.top + rect.height / 2;
    // Above the far player's portrait is the player strip. Keep their
    // control alongside the portrait, clear of the arrow and life total.
    if (prefer === "over" && pill.anchor.startsWith("seat:")) {
      const left = x - Math.max(44, rect.width / 2) - 12 - halfWidth;
      if (left >= halfWidth + 8) {
        x = left;
        y = rect.top + rect.height / 2;
      } else if (y < ceiling + halfHeight) {
        y = rect.top + rect.height / 2 + Math.max(48, rect.height / 2) + halfHeight + 8;
      }
    }
    // Stagger adjacent spell controls above their targets before falling
    // back to a list that can obscure the cards being selected.
    if (prefer === "over") {
      while (placed.some(other => Math.abs(x - other.x) < 2 * halfWidth + 8 &&
          Math.abs(y - other.y) < 2 * halfHeight + 8)) {
        y -= 2 * halfHeight + 8;
      }
    }
    if (
      x < halfWidth + 8 ||
      x > width - halfWidth - 8 ||
      y < ceiling + halfHeight ||
      y > floor - halfHeight ||
      (rail && x + halfWidth > rail.left && y + halfHeight > rail.top) ||
      placed.some(
        ({ x: otherX, y: otherY }) =>
          Math.abs(x - otherX) < 2 * halfWidth + 8 &&
          Math.abs(y - otherY) < 2 * halfHeight + 8,
      )
    )
      break;
    placed.push({ pill, x, y });
  }
  return (
    <div ref={root} className={s.pillLayer}>
      {placed.length === pills.length ? (
        placed.map(({ pill, x, y }) => (
          <div key={pill.key} className={s.pill} style={{ left: x, top: y }}>
            <DamageControl pill={pill} />
          </div>
        ))
      ) : (
        <div
          className={s.damageList}
          data-spell={prefer === "over" || undefined}
          style={
            rail ? { left: rail.left / 2, maxWidth: rail.left - 16 } : undefined
          }
        >
          {pills.map((pill) => (
            <div key={pill.key} className={fields.quantity}>
              <span>{pill.name}</span>
              <DamageControl pill={pill} />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

const thumb = (face: string | undefined) =>
  face ? { backgroundImage: `url("${face}")` } : undefined;

/**
 * Beside the turn panel: a chip for each source when there are several, then
 * the active source with how much of its damage is assigned.
 */
export function DamageSources({
  sources,
}: {
  sources: readonly DamageSourceView[];
}): ReactElement | null {
  const active = sources.find((entry) => entry.active);
  if (!active) return null;
  return (
    <>
      {sources.length > 1 && (
        <div
          className={page.damageSources}
          role="group"
          aria-label="Damage sources"
        >
          {sources.map((entry) => (
            <button
              key={entry.source}
              type="button"
              className={page.damageChip}
              aria-pressed={entry.active}
              aria-label={`${entry.name}, ${entry.assigned} of ${entry.total} assigned`}
              onClick={entry.select}
            >
              <span
                className={page.damageThumb}
                style={thumb(entry.face)}
                aria-hidden="true"
              />
              <span className={page.damageName}>{entry.name}</span>
              <span className={page.damageCount}>
                {entry.assigned}/{entry.total}
              </span>
            </button>
          ))}
        </div>
      )}
      <div className={page.damageReadout} role="status">
        <span
          className={page.damageThumb}
          style={thumb(active.face)}
          aria-hidden="true"
        />
        <span className={page.damageName}>
          {active.name} · {active.total} damage
        </span>
        <span className={page.damageCount}>
          {active.assigned} / {active.total} assigned
        </span>
      </div>
    </>
  );
}
