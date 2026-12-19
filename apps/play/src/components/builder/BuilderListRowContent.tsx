import type { ReactNode } from "react";
import { Minus, Plus, Trash2 } from "@spellwake/ui/icons";
import { resolveCardDisplayName } from "../../data/card-display-name";
import { CardCostPips } from "../CardSearchPane";
import type { BuilderListItem, BuilderListPaneProps } from "./BuilderListPane";
import * as s from "../../routes/builder/builder.css";

export function BuilderListRowContent<T extends BuilderListItem>({
  entry,
  onIncreaseEntry,
  onDecreaseEntry,
  selectionControl,
}: Pick<BuilderListPaneProps<T>, "onIncreaseEntry" | "onDecreaseEntry"> & {
  entry: T;
  selectionControl?: ReactNode;
}) {
  const display = resolveCardDisplayName(entry.name, entry.flavorName);
  return (
    <>
      {selectionControl ??
        (entry.hideStepper ? (
          <span className={s.quantity}>{entry.quantity}</span>
        ) : (
          <span className={s.inlineStepper} data-inline-stepper="">
            <button
              type="button"
              className={s.inlineStepperBtn}
              aria-label={
                entry.removeOnDecrease
                  ? `Remove ${entry.name}`
                  : `Decrease ${entry.name}`
              }
              onClick={(event) => {
                event.stopPropagation();
                onDecreaseEntry(entry, {
                  shift: event.shiftKey,
                  ctrlOrMeta: event.ctrlKey || event.metaKey,
                });
              }}
            >
              {entry.removeOnDecrease ? (
                <Trash2 aria-hidden="true" />
              ) : (
                <Minus aria-hidden="true" />
              )}
            </button>
            <span className={s.inlineStepperCount}>{entry.quantity}</span>
            <button
              type="button"
              className={s.inlineStepperBtn}
              aria-label={`Increase ${entry.name}`}
              disabled={entry.canIncrease === false}
              onClick={(event) => {
                event.stopPropagation();
                onIncreaseEntry(entry, {
                  shift: event.shiftKey,
                  ctrlOrMeta: event.ctrlKey || event.metaKey,
                });
              }}
            >
              <Plus aria-hidden="true" />
            </button>
          </span>
        ))}
      {entry.artUrl ? (
        <img
          className={s.thumb}
          src={entry.artUrl}
          alt=""
          loading="lazy"
          decoding="async"
        />
      ) : (
        <span className={s.thumb} aria-hidden="true" />
      )}
      <span className={s.cardNameGroup}>
        <span className={s.cardName} title={display.inlineText}>
          {display.primary}
          {display.oracleSubtitle ? (
            <span className={s.cardOracleAlias}> ({display.oracleSubtitle})</span>
          ) : null}
        </span>
        {!entry.invalidMark && entry.statusMark}
      </span>
      <span className={s.cardType}>{entry.subLabel ?? ""}</span>
      <span className={s.rowEnd}>
        {entry.invalidMark ?? <CardCostPips cost={entry.cost} />}
      </span>
    </>
  );
}
