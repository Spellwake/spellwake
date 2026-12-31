import { useState, type ReactElement } from "react";
import { ActionButton } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
import {
  playerTargetKey,
  divisionAmount,
  type PlayerDecision,
} from "@spellwake/application-contracts";
import {
  targetListView,
  setDivisionShare,
  toggleTargetRow,
  type TargetDraft,
} from "../../match/target-list";
import {
  AllocationTotal,
  Stepper,
  range,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import { DecisionWorkspace } from "./DecisionStage";
import * as p from "./prompt-choice.css";
import * as s from "./match.css";

function prompt(least: number, most: number, noun = "target"): string {
  return `Choose ${range(least, most)} ${noun}${most === 1 ? "" : "s"}`;
}

export function TargetList({
  domain,
  kind,
  labelOf,
  seatNameOf,
  face,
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
    <DecisionWorkspace
      label="Choose targets"
      title={title}
      face={face}
      enabled={!!reply}
      pending={pending}
      onConfirm={() => {
        if (reply) onChoose(reply);
      }}
    >
      {rows.map((row, index) => {
        const selected = chosen[index] ?? [];
        const selectedKeys = new Set(selected.map(playerTargetKey));
        const compact = dependent && index === 0 && rows.length > 1;
        const full =
          (selected.length >= row.maximum ||
            (row.divisionTotal !== undefined && BigInt(divided.length) >= BigInt(total))) &&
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
              <span className={p.promptHint}>{label}</span>
            )}
            {(compact ? selected : row.targets).map((target) => {
              const key = playerTargetKey(target);
              const active = selectedKeys.has(key);
              return (
                <ActionButton
                  key={key}
                  treatment="compact-form"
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
          <AllocationTotal assigned={BigInt(total) - BigInt(left)} total={total} />
          {divided.map((target, index) => (
            <Stepper
              key={index}
              label={labelOf(target)}
              value={shares[index] ?? 1}
              most={total}
              {...(BigInt(total) >= 100n ? {
                setAmount: (text: string) => {
                  const next = setDivisionShare(total, shares, index, text);
                  if (next) setDraft({ chosen, shares: next });
                },
              } : {})}
              least={1}
              canAdd={BigInt(left) > 0n}
              disabled={pending}
              onStep={(delta) =>
                setDraft({
                  chosen,
                  shares: shares.map((value, i) =>
                    i === index ? divisionAmount(BigInt(value) + BigInt(delta)) : value,
                  ),
                })
              }
            />
          ))}
        </>
      )}
      <span className={p.promptHint} aria-live="polite">{count} selected</span>
    </DecisionWorkspace>
  );
}
