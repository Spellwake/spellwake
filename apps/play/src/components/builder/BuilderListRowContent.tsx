import type { ReactNode } from "react";
import { QuantityControl } from "@spellwake/ui";
import { controlTokens } from "@spellwake/ui/tokens";
import { resolveCardDisplayName } from "../../data/card-display-name";
import { useContentWarningBlurred } from "../../routes/cards/card-preview-policy";
import { faceImageBlurred } from "../../routes/cards/cards.css";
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
  const isBlurred = useContentWarningBlurred(entry.name, entry.contentWarning);
  return (
    <>
      {selectionControl ??
        (entry.hideStepper ? (
          <span className={s.quantity}>{entry.quantity}</span>
        ) : (
          <span className={s.inlineStepper} data-inline-stepper="">
            <QuantityControl
              label={entry.name}
              value={entry.quantity}
              size="xs"
              stopPropagation
              removeOnDecrease={Boolean(entry.removeOnDecrease)}
              canDecrease
              canIncrease={entry.canIncrease !== false}
              onDecrease={(mods) => onDecreaseEntry(entry, mods)}
              onIncrease={(mods) => onIncreaseEntry(entry, mods)}
            />
          </span>
        ))}
      {entry.artUrl ? (
        <img
          className={isBlurred ? `${s.thumb} ${faceImageBlurred}` : s.thumb}
          style={isBlurred ? { clipPath: `inset(0 round ${controlTokens.radius.sm})` } : undefined}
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
