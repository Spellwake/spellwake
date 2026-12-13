import { useState, type ReactElement } from "react";
import { ActionButton } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
import {
  playerTargetKey,
  type PlayerDecision,
} from "@spellwake/application-contracts";
import {
  targetListView,
  toggleTargetRow,
  type TargetDraft,
} from "../../match/target-list";
import {
  Card,
  Stepper,
  range,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import * as s from "./match.css";

function prompt(least: number, most: number, noun = "target"): string {
  return `Choose ${range(least, most)} ${noun}${most === 1 ? "" : "s"}`;
}

export function TargetList({
  domain,
  kind,
  labelOf,
  seatNameOf,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"target-list">; kind: PlayerDecision["kind"] } & Names &
  Shared): ReactElement {
  const [draft, setDraft] = useState<TargetDraft>({ chosen: [] });
  const { rows, chosen, count, divided, total, shares, left, reply } =
    targetListView(domain, draft);
  const dependent = !!domain.secondaryTargets?.length;
  const title =
    kind === "proliferate"
      ? "Choose what to proliferate"
      : dependent && rows.length > 1
        ? "Choose a second target (optional)"
        : prompt(
            Number(domain.minimum),
            dependent ? 1 : Number(domain.maximum),
            kind === "entry-players" ? "player" : "target",
          );
  return (
    <Card label="Choose targets" title={title} subject={subject}>
      {rows.map((row, index) => {
        const selected = chosen[index] ?? [];
        const selectedKeys = new Set(selected.map(playerTargetKey));
        const compact = dependent && index === 0 && rows.length > 1;
        const full =
          (selected.length >= row.maximum ||
            (row.divisionTotal !== undefined && divided.length >= total)) &&
          !(row.maximum === 1 && selected.length === 1);
        const seat = row.perPlayerSeatId && seatNameOf(row.perPlayerSeatId);
        const label = dependent
          ? index === 0
            ? "First target"
            : "Second target"
          : [
              seat || (rows.length > 1 ? `Group ${index + 1}` : ""),
              prompt(row.minimum, row.maximum),
            ]
              .filter(Boolean)
              .join(" · ");
        return (
          <div
            key={index}
            className={s.decisionRow}
            role="group"
            aria-label={label}
          >
            {!dependent && (seat || rows.length > 1) && (
              <span className={s.decisionLabel}>{label}</span>
            )}
            {(compact ? selected : row.targets).map((target) => {
              const key = playerTargetKey(target);
              const active = selectedKeys.has(key);
              return (
                <ActionButton
                  key={key}
                  aria-pressed={active}
                  {...(active ? { icon: <Check /> } : {})}
                  disabled={pending || (!active && full)}
                  onClick={() =>
                    setDraft(toggleTargetRow(domain, draft, index, target))
                  }
                >
                  {labelOf(target)}
                </ActionButton>
              );
            })}
          </div>
        );
      })}
      {divided.length > 1 && (
        <>
          <span className={s.decisionLabel}>
            Divide {total} · {left} left
          </span>
          {divided.map((target, index) => (
            <Stepper
              key={index}
              label={labelOf(target)}
              value={shares[index] ?? 1}
              most={total}
              least={1}
              canAdd={left > 0}
              disabled={pending}
              onStep={(delta) =>
                setDraft({
                  chosen,
                  shares: shares.map((value, i) =>
                    i === index ? value + delta : value,
                  ),
                })
              }
            />
          ))}
        </>
      )}
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !reply}
          onClick={() => {
            if (reply) onChoose(reply);
          }}
        >
          {count > 0 ? `Confirm ${count}` : reply ? "Choose none" : "Confirm"}
        </ActionButton>
      </div>
    </Card>
  );
}
