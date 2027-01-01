import type { ReactElement, ReactNode } from "react";
import { SplitStageBackdrop } from "@spellwake/ui";
import { TableSeatAvatar } from "./TableAvatar";
import type { TableParticipantPreview } from "./tables-types";
import * as s from "./event-dialog.css";

/** More seats than this stop reading as places around one table. */
const MAX_RING_SEATS = 8;

export type ShowcaseSeat = Pick<
  TableParticipantPreview,
  "id" | "accountId" | "controllerKind" | "aiTier"
>;

/**
 * The left chamber of a table dialog: its seats around the table, over its
 * artwork, with its name at the foot.
 */
export function TableShowcase({
  artUrl,
  eyebrow,
  title,
  detail,
  seats,
  filledSeats = seats.length,
  targetSeats,
  subject,
}: {
  artUrl: string | null;
  eyebrow?: string | null;
  title: string;
  detail?: ReactNode;
  seats: readonly ShowcaseSeat[];
  filledSeats?: number;
  targetSeats: number;
  /** The pack or cube in play. Without one, the seat count takes its place. */
  subject?: ReactNode;
}): ReactElement {
  const ringSeats = targetSeats <= MAX_RING_SEATS ? targetSeats : 0;
  return (
    <div className={s.showcase}>
      <SplitStageBackdrop artUrl={artUrl} />
      <span className={s.showcaseGlow} aria-hidden="true" />
      <div className={s.ringStage} aria-hidden="true">
        <div className={s.ring}>
          <div className={s.ringTable}>
            {subject ? (
              <div className={s.ringSubject}>{subject}</div>
            ) : (
              <div className={s.ringCount}>
                <span className={s.ringCountValue}>
                  {filledSeats}/{targetSeats}
                </span>
                <span className={s.ringCountUnit}>seats</span>
              </div>
            )}
          </div>
          {Array.from({ length: ringSeats }, (_, index) => {
            const seat = seats[index];
            const angle = (index / ringSeats) * 2 * Math.PI + Math.PI / 2;
            return (
              <span
                key={seat?.id ?? `open-${index}`}
                className={s.ringSeat}
                data-open={seat ? undefined : "true"}
                style={{
                  left: `${50 + 41 * Math.cos(angle)}%`,
                  top: `${50 + 41 * Math.sin(angle)}%`,
                }}
              >
                {seat && (
                  <TableSeatAvatar
                    accountId={seat.accountId}
                    isBot={seat.controllerKind === "ai"}
                    aiTier={seat.aiTier}
                    diameter={56}
                  />
                )}
              </span>
            );
          })}
        </div>
      </div>
      <div className={s.identity}>
        {eyebrow && <div className={s.eyebrow}>{eyebrow}</div>}
        <div className={s.title} title={title}>
          {title}
        </div>
        {detail && <div className={s.detail}>{detail}</div>}
      </div>
    </div>
  );
}
