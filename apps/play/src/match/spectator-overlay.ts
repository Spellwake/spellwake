/**
 * Live Spectator anti-snipe delay buffer (180s..=300s, or 0s only in authorized
 * organizer broadcast mode) and Broadcast / Caster Overlay view-model helpers.
 */

export const MIN_SPECTATOR_DELAY_SECONDS = 180;
export const MAX_SPECTATOR_DELAY_SECONDS = 300;

export interface SpectatorWindowPolicy {
  readonly allowSpectators: boolean;
  readonly delaySeconds: number;
  readonly organizerZeroDelay: boolean;
  readonly revealHandsAfterDelay: boolean;
  readonly broadcastOverlayEnabled: boolean;
  readonly isOrganizer: boolean;
}

export interface TimestampedMatchEvent<T = unknown> {
  readonly sequence: number;
  readonly emittedAtMs: number;
  readonly payload: T;
}

function safeNonNegInt(n: number): number {
  return Number.isFinite(n) ? Math.max(0, Math.floor(n)) : 0;
}

function safeFiniteInt(n: number): number {
  return Number.isFinite(n) ? Math.trunc(n) : 0;
}

/**
 * Computes the effective anti-snipe delay in seconds.
 * Non-organizers can NEVER bypass the 180-second minimum delay floor.
 */
export function resolveEffectiveSpectatorDelaySeconds(
  policy: SpectatorWindowPolicy,
): number {
  if (policy.organizerZeroDelay && policy.isOrganizer) {
    return 0;
  }
  const safe = Number.isFinite(policy.delaySeconds)
    ? Math.floor(policy.delaySeconds)
    : MIN_SPECTATOR_DELAY_SECONDS;
  return Math.max(
    MIN_SPECTATOR_DELAY_SECONDS,
    Math.min(MAX_SPECTATOR_DELAY_SECONDS, safe),
  );
}

/**
 * Filters a stream of match events down to only those older than the effective
 * spectator anti-snipe delay window. Fails closed if spectating is disabled.
 */
export function filterDelayedSpectatorEvents<T>(
  events: readonly TimestampedMatchEvent<T>[],
  nowMs: number,
  policy: SpectatorWindowPolicy,
): readonly TimestampedMatchEvent<T>[] {
  if (!policy.allowSpectators && !policy.isOrganizer) {
    return [];
  }
  if (!Number.isFinite(nowMs)) return [];
  const delayMs = resolveEffectiveSpectatorDelaySeconds(policy) * 1000;
  const cutoffMs = nowMs - delayMs;
  return events.filter(
    (event) => Number.isFinite(event.emittedAtMs) && event.emittedAtMs <= cutoffMs,
  );
}

export interface BroadcastSeatSummary {
  readonly seatId: string;
  readonly playerName: string;
  readonly deckLabel?: string;
  readonly life: number;
  readonly poison?: number;
  readonly handCount: number;
  readonly libraryCount: number;
  readonly revealedHandNames?: readonly string[];
  readonly isActiveTurn: boolean;
  readonly matchWins?: number;
}

export interface BroadcastOverlayModel {
  readonly enabled: boolean;
  readonly eventTitle: string;
  readonly roundLabel: string;
  readonly formatLabel: string;
  readonly turnNumber: number;
  readonly phaseLabel: string;
  readonly stackCount: number;
  readonly delayBadge: string;
  readonly showHands: boolean;
  readonly seats: readonly BroadcastSeatSummary[];
}

export function formatSpectatorDelayBadge(policy: SpectatorWindowPolicy): string {
  if (!policy.allowSpectators && !policy.isOrganizer) {
    return "SPECTATING OFF";
  }
  const secs = resolveEffectiveSpectatorDelaySeconds(policy);
  if (secs === 0) {
    return "ORGANIZER LIVE";
  }
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `DELAY ${mins}:${String(rem).padStart(2, "0")}`;
}

/**
 * Builds the Broadcast / Caster Overlay model. Fails closed when spectating or
 * broadcast overlay is disabled, and strips revealed hand card names whenever
 * `revealHandsAfterDelay` or the caster toggle is false.
 */
export function buildBroadcastOverlayModel(input: {
  readonly eventTitle: string;
  readonly roundLabel: string;
  readonly formatLabel: string;
  readonly turnNumber: number;
  readonly phaseLabel: string;
  readonly stackCount: number;
  readonly policy: SpectatorWindowPolicy;
  readonly seats: readonly BroadcastSeatSummary[];
  readonly casterShowHandsToggle?: boolean;
}): BroadcastOverlayModel {
  const spectatorAllowed =
    input.policy.allowSpectators || input.policy.isOrganizer;
  const overlayAllowed =
    spectatorAllowed && input.policy.broadcastOverlayEnabled;
  const showHands =
    overlayAllowed &&
    input.policy.revealHandsAfterDelay &&
    (input.casterShowHandsToggle ?? true);

  if (!overlayAllowed) {
    return {
      enabled: false,
      eventTitle: input.eventTitle,
      roundLabel: input.roundLabel,
      formatLabel: input.formatLabel,
      turnNumber: safeNonNegInt(input.turnNumber),
      phaseLabel: input.phaseLabel,
      stackCount: safeNonNegInt(input.stackCount),
      delayBadge: formatSpectatorDelayBadge(input.policy),
      showHands: false,
      seats: [],
    };
  }

  return {
    enabled: true,
    eventTitle: input.eventTitle,
    roundLabel: input.roundLabel,
    formatLabel: input.formatLabel,
    turnNumber: safeNonNegInt(input.turnNumber),
    phaseLabel: input.phaseLabel,
    stackCount: safeNonNegInt(input.stackCount),
    delayBadge: formatSpectatorDelayBadge(input.policy),
    showHands,
    seats: input.seats.map((seat) => ({
      ...seat,
      life: safeFiniteInt(seat.life),
      handCount: safeNonNegInt(seat.handCount),
      libraryCount: safeNonNegInt(seat.libraryCount),
      ...(seat.poison !== undefined ? { poison: safeNonNegInt(seat.poison) } : {}),
      ...(seat.matchWins !== undefined
        ? { matchWins: safeNonNegInt(seat.matchWins) }
        : {}),
      revealedHandNames: showHands ? [...(seat.revealedHandNames ?? [])] : [],
    })),
  };
}
