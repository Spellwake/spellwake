import type { ReactElement } from "react";
import { CalendarDays, Check } from "@spellwake/ui/icons";
import { PredictionsIcon } from "@spellwake/ui";
import {
  longDay,
  type Outcome,
  type PrintingLabel,
} from "../../market/prediction-sources";
import * as s from "./predictions.css";

/** The printing's artwork, cropped square; a quiet glyph when there is no image. */
export function PredictionArt({
  card,
  small = false,
}: {
  card: PrintingLabel;
  small?: boolean;
}): ReactElement {
  return (
    <span
      className={small ? `${s.art} ${s.artSmall}` : s.art}
      aria-hidden="true"
    >
      {card.faceUrl ? (
        <span
          className={s.artImage}
          style={{ backgroundImage: `url("${card.faceUrl}")` }}
        />
      ) : (
        <PredictionsIcon className={s.artGlyph} />
      )}
    </span>
  );
}

export function DateChip({ day }: { day: string }): ReactElement {
  return (
    <span className={s.dateChip}>
      <CalendarDays aria-hidden="true" />
      {longDay(day)}
    </span>
  );
}

const OUTCOME_LABEL: Record<Outcome | "pending", string> = {
  yes: "Yes",
  no: "No",
  void: "Void",
  pending: "Pending",
};
/** A public outcome, or Pending before one exists. Informational, never a control. */
export function OutcomePill({
  outcome,
  prefix,
  checked = false,
}: {
  outcome: Outcome | null;
  prefix?: string;
  checked?: boolean;
}): ReactElement {
  const key = outcome ?? "pending";
  return (
    <span className={s.pill} data-tone={key === "void" ? undefined : key}>
      {checked && <Check aria-hidden="true" />}
      {prefix ? `${prefix}: ${OUTCOME_LABEL[key]}` : OUTCOME_LABEL[key]}
    </span>
  );
}

/** Yes or No as the side a bet took. */
export function SidePill({
  side,
  small = false,
}: {
  side: "yes" | "no";
  small?: boolean;
}): ReactElement {
  return (
    <span className={small ? s.sideChip : s.pill} data-tone={side}>
      {side === "yes" ? "Yes" : "No"}
    </span>
  );
}
