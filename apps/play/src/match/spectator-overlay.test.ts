import { describe, expect, it } from "bun:test";
import {
  buildBroadcastOverlayModel,
  filterDelayedSpectatorEvents,
  formatSpectatorDelayBadge,
  resolveEffectiveSpectatorDelaySeconds,
  type SpectatorWindowPolicy,
} from "./spectator-overlay";

describe("spectator-overlay", () => {
  const standardPolicy: SpectatorWindowPolicy = {
    allowSpectators: true,
    delaySeconds: 240,
    organizerZeroDelay: false,
    revealHandsAfterDelay: false,
    broadcastOverlayEnabled: true,
    isOrganizer: false,
  };

  it("enforces 180..300s anti-snipe delay for spectators and 0s only for authorized organizers", () => {
    expect(resolveEffectiveSpectatorDelaySeconds(standardPolicy)).toBe(240);
    // Non-organizers cannot bypass the 180s floor even if delaySeconds is 0.
    expect(
      resolveEffectiveSpectatorDelaySeconds({
        ...standardPolicy,
        delaySeconds: 0,
        organizerZeroDelay: true,
        isOrganizer: false,
      }),
    ).toBe(180);
    expect(
      resolveEffectiveSpectatorDelaySeconds({
        ...standardPolicy,
        delaySeconds: 0,
        organizerZeroDelay: true,
        isOrganizer: true,
      }),
    ).toBe(0);

    const events = [
      { sequence: 1, emittedAtMs: 1_000_000, payload: "t0" },
      { sequence: 2, emittedAtMs: Number.NaN, payload: "bad-ts" },
      { sequence: 3, emittedAtMs: 1_100_000, payload: "t100s" },
      { sequence: 4, emittedAtMs: 1_240_000, payload: "t240s" },
    ];
    const visible = filterDelayedSpectatorEvents(
      events,
      1_240_000,
      standardPolicy,
    );
    expect(visible.map((e) => e.sequence)).toEqual([1]);

    const disabled = filterDelayedSpectatorEvents(events, 9_000_000, {
      ...standardPolicy,
      allowSpectators: false,
    });
    expect(disabled).toEqual([]);
  });

  it("fails closed when spectating or broadcastOverlayEnabled is false and strips hands cleanly", () => {
    const sampleSeat = {
      seatId: "s1",
      playerName: "Ari",
      life: 20,
      handCount: 2,
      libraryCount: 49,
      revealedHandNames: ["Counterspell", "Island"],
      isActiveTurn: true,
    };

    // Spectating disabled fails closed even if revealHandsAfterDelay is true.
    const spectatingOff = buildBroadcastOverlayModel({
      eventTitle: "Private Match",
      roundLabel: "Round 1",
      formatLabel: "Modern",
      turnNumber: Number.NaN,
      phaseLabel: "Main 1",
      stackCount: Number.POSITIVE_INFINITY,
      policy: {
        ...standardPolicy,
        allowSpectators: false,
        revealHandsAfterDelay: true,
      },
      seats: [sampleSeat],
    });
    expect(spectatingOff.enabled).toBe(false);
    expect(spectatingOff.delayBadge).toBe("SPECTATING OFF");
    expect(spectatingOff.showHands).toBe(false);
    expect(spectatingOff.seats).toEqual([]);
    expect(spectatingOff.turnNumber).toBe(0);
    expect(spectatingOff.stackCount).toBe(0);

    // Broadcast overlay disabled fails closed.
    const overlayOff = buildBroadcastOverlayModel({
      eventTitle: "Weekly Modern Swiss",
      roundLabel: "Round 1",
      formatLabel: "Modern",
      turnNumber: 2,
      phaseLabel: "Main 1",
      stackCount: 0,
      policy: {
        ...standardPolicy,
        broadcastOverlayEnabled: false,
        revealHandsAfterDelay: true,
      },
      seats: [sampleSeat],
    });
    expect(overlayOff.enabled).toBe(false);
    expect(overlayOff.seats).toEqual([]);

    // Standard delayed overlay strips hands when revealHandsAfterDelay is false.
    const hiddenHands = buildBroadcastOverlayModel({
      eventTitle: "Weekly Modern Swiss",
      roundLabel: "Round 3",
      formatLabel: "Modern",
      turnNumber: 4,
      phaseLabel: "Main 1",
      stackCount: 1,
      policy: standardPolicy,
      seats: [sampleSeat],
    });
    expect(hiddenHands.enabled).toBe(true);
    expect(hiddenHands.delayBadge).toBe("DELAY 4:00");
    expect(hiddenHands.showHands).toBe(false);
    expect(hiddenHands.seats[0]?.revealedHandNames).toEqual([]);

    // Organizer mode with revealHandsAfterDelay + caster toggle honors reveal & hide cleanly.
    const orgPolicy: SpectatorWindowPolicy = {
      ...standardPolicy,
      delaySeconds: 0,
      organizerZeroDelay: true,
      revealHandsAfterDelay: true,
      isOrganizer: true,
    };
    expect(formatSpectatorDelayBadge(orgPolicy)).toBe("ORGANIZER LIVE");
    const revealed = buildBroadcastOverlayModel({
      eventTitle: "Weekly Modern Swiss",
      roundLabel: "Round 3",
      formatLabel: "Modern",
      turnNumber: 4,
      phaseLabel: "Main 1",
      stackCount: 0,
      policy: orgPolicy,
      seats: [sampleSeat],
    });
    expect(revealed.showHands).toBe(true);
    expect(revealed.seats[0]?.revealedHandNames).toEqual([
      "Counterspell",
      "Island",
    ]);

    const casterHidden = buildBroadcastOverlayModel({
      eventTitle: "Weekly Modern Swiss",
      roundLabel: "Round 3",
      formatLabel: "Modern",
      turnNumber: 4,
      phaseLabel: "Main 1",
      stackCount: 0,
      policy: orgPolicy,
      seats: [sampleSeat],
      casterShowHandsToggle: false,
    });
    expect(casterHidden.showHands).toBe(false);
    expect(casterHidden.seats[0]?.revealedHandNames).toEqual([]);
  });
});
