import type { ReactElement } from "react";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import * as s from "./tables.css";

const LOGO_SRC = `${import.meta.env.BASE_URL}logo.svg`;

/**
 * Renders a real player `<Portrait>` (resolved via `usePublicPlayerIdentity`)
 * or the official Spellwake emblem medallion for system-scheduled events.
 */
export function TableHostAvatar({
  accountId,
  isScheduledEvent,
  diameter = 46,
}: {
  accountId: string | null;
  isScheduledEvent: boolean;
  diameter?: number;
}): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(
    isScheduledEvent ? null : accountId,
  );

  if (isScheduledEvent) {
    return (
      <span className={s.eventEmblem} aria-hidden="true">
        <img src={LOGO_SRC} alt="" className={s.eventEmblemImg} draggable={false} />
      </span>
    );
  }

  return (
    <span className={s.portraitWrap} aria-hidden="true">
      <Portrait portrait={portrait} sealId={sealId} diameter={diameter} />
    </span>
  );
}

/** Renders a seated player's real `<Portrait>` or an AI bot badge. */
export function TableSeatAvatar({
  accountId,
  isBot,
  diameter = 34,
}: {
  accountId: string | null;
  isBot: boolean;
  diameter?: number;
}): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(isBot ? null : accountId);

  if (isBot) {
    const visualSize = diameter >= 48 ? Math.round(diameter * 0.76) : diameter;
    return (
      <span
        className={s.seatBotCircle}
        style={{
          width: `${visualSize}px`,
          height: `${visualSize}px`,
          fontSize: `${Math.max(11, Math.round(visualSize * 0.34))}px`,
          ...(diameter >= 48 ? { border: "none" } : {}),
        }}
        aria-hidden="true"
      >
        AI
      </span>
    );
  }

  return (
    <span className={s.portraitWrap} aria-hidden="true">
      <Portrait portrait={portrait} sealId={sealId} diameter={diameter} />
    </span>
  );
}
