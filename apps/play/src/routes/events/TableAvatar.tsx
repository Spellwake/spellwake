import type { ReactElement } from "react";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { isAdvancedBotTier } from "../../lib/bot-names";
import * as s from "./tables.css";

const LOGO_SRC = `${import.meta.env.BASE_URL}logo.svg`;

/**
 * Exact Font Awesome Pro 7.3.1 `user-robot` (classic solid) path, rendered inside
 * the 3D portrait seal aperture (debossed obsidian for Basic Bots, embossed
 * brushed silver with astral star for Advanced Bots).
 */
const FA_USER_ROBOT_PATH =
  "M344 80C344 66.7 333.3 56 320 56C306.7 56 296 66.7 296 80L296 120L240 120C204.7 120 176 148.7 176 184L176 224L152 224C138.7 224 128 234.7 128 248C128 261.3 138.7 272 152 272L176 272L176 296C176 331.3 204.7 360 240 360L400 360C435.3 360 464 331.3 464 296L464 272L488 272C501.3 272 512 261.3 512 248C512 234.7 501.3 224 488 224L464 224L464 184C464 148.7 435.3 120 400 120L344 120L344 80zM96 512L96 544C96 561.7 110.3 576 128 576L200 576L200 536C200 522.7 210.7 512 224 512C237.3 512 248 522.7 248 536L248 576L296 576L296 536C296 522.7 306.7 512 320 512C333.3 512 344 522.7 344 536L344 576L392 576L392 536C392 522.7 402.7 512 416 512C429.3 512 440 522.7 440 536L440 576L512 576C529.7 576 544 561.7 544 544L544 512C544 459 501 416 448 416L192 416C139 416 96 459 96 512zM224 216C224 198.3 238.3 184 256 184C273.7 184 288 198.3 288 216C288 233.7 273.7 248 256 248C238.3 248 224 233.7 224 216zM384 184C401.7 184 416 198.3 416 216C416 233.7 401.7 248 384 248C366.3 248 352 233.7 352 216C352 198.3 366.3 184 384 184z";

const BOT_PORTRAIT_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><defs><radialGradient id="plate" cx="50%" cy="32%" r="70%"><stop offset="0%" stop-color="#313746"/><stop offset="58%" stop-color="#1e232e"/><stop offset="100%" stop-color="#12151d"/></radialGradient><linearGradient id="recess" x1="0%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stop-color="#090b10"/><stop offset="100%" stop-color="#171c26"/></linearGradient></defs><rect width="512" height="512" fill="url(#plate)"/><g transform="translate(6 68) scale(0.78)"><path d="${FA_USER_ROBOT_PATH}" fill="#5b657c" opacity="0.52" transform="translate(0 7)"/><path d="${FA_USER_ROBOT_PATH}" fill="#05070a" opacity="0.88" transform="translate(0 -5)"/><path d="${FA_USER_ROBOT_PATH}" fill="url(#recess)" stroke="#07090d" stroke-width="6" stroke-linejoin="round"/></g></svg>`;

const ADVANCED_BOT_PORTRAIT_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><defs><radialGradient id="adv-plate" cx="46%" cy="28%" r="72%"><stop offset="0%" stop-color="#5d6a80"/><stop offset="50%" stop-color="#333c4d"/><stop offset="100%" stop-color="#181d27"/></radialGradient><linearGradient id="adv-silver" x1="20%" y1="0%" x2="80%" y2="100%"><stop offset="0%" stop-color="#f2f6fc"/><stop offset="38%" stop-color="#c8d4e6"/><stop offset="72%" stop-color="#8b99b2"/><stop offset="100%" stop-color="#606d84"/></linearGradient><radialGradient id="adv-eye" cx="50%" cy="50%" r="50%"><stop offset="0%" stop-color="#ffffff"/><stop offset="65%" stop-color="#b9d4f7"/><stop offset="100%" stop-color="#698ab5"/></radialGradient></defs><rect width="512" height="512" fill="url(#adv-plate)"/><circle cx="256" cy="256" r="226" fill="none" stroke="#c8d6ec" stroke-opacity="0.28" stroke-width="4"/><circle cx="256" cy="256" r="212" fill="none" stroke="#c8d6ec" stroke-opacity="0.14" stroke-width="2" stroke-dasharray="10 10"/><g transform="translate(6 68) scale(0.78)"><path d="${FA_USER_ROBOT_PATH}" fill="#080b11" opacity="0.72" transform="translate(0 12)"/><circle cx="256" cy="216" r="38" fill="#131924"/><circle cx="384" cy="216" r="38" fill="#131924"/><circle cx="256" cy="216" r="15" fill="url(#adv-eye)"/><circle cx="384" cy="216" r="15" fill="url(#adv-eye)"/><path d="${FA_USER_ROBOT_PATH}" fill="url(#adv-silver)" stroke="#e9f0fa" stroke-opacity="0.5" stroke-width="4" stroke-linejoin="round"/></g><path d="M398 112 L407 137 L432 146 L407 155 L398 180 L389 155 L364 146 L389 137 Z" fill="#f4f8ff" opacity="0.95"/></svg>`;

const BOT_PORTRAIT: PortraitData = {
  artUrl: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(BOT_PORTRAIT_SVG)}`,
  crop: { x: 0.5, y: 0.5, scale: 1 },
};

const ADVANCED_BOT_PORTRAIT: PortraitData = {
  artUrl: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(ADVANCED_BOT_PORTRAIT_SVG)}`,
  crop: { x: 0.5, y: 0.5, scale: 1 },
};

/** Returns the Basic or Advanced Bot portrait artwork for the given AI tier. */
export function botPortraitForTier(aiTier?: string | null): PortraitData {
  return isAdvancedBotTier(aiTier) ? ADVANCED_BOT_PORTRAIT : BOT_PORTRAIT;
}

/** Small 4-point silver astral star rendered beside an Advanced Bot's name. */
export function AdvancedBotPip({
  size = 12,
}: {
  size?: number;
}): ReactElement {
  return (
    <span
      className={s.advancedBotPip}
      title="Advanced Bot"
      aria-label="Advanced Bot"
    >
      <svg
        width={size}
        height={size}
        viewBox="0 0 16 16"
        fill="currentColor"
        aria-hidden="true"
      >
        <path d="M8 1L9.9 6.1L15 8L9.9 9.9L8 15L6.1 9.9L1 8L6.1 6.1Z" />
      </svg>
    </span>
  );
}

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

/** Renders a seated player's real `<Portrait>` (or an AI bot in the same 3D seal frame). */
export function TableSeatAvatar({
  accountId,
  isBot,
  aiTier = null,
  diameter = 34,
  interactive3D = false,
}: {
  accountId: string | null;
  isBot: boolean;
  aiTier?: string | null;
  diameter?: number;
  interactive3D?: boolean | "preview";
}): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(isBot ? null : accountId);

  if (isBot) {
    return (
      <span className={s.portraitWrap} aria-hidden="true">
        <Portrait
          portrait={botPortraitForTier(aiTier)}
          sealId={DEFAULT_UNBADGED_SEAL_ID}
          diameter={diameter}
          interactive3D={interactive3D}
        />
      </span>
    );
  }

  return (
    <span className={s.portraitWrap} aria-hidden="true">
      <Portrait
        portrait={portrait}
        sealId={sealId}
        diameter={diameter}
        interactive3D={interactive3D}
      />
    </span>
  );
}
