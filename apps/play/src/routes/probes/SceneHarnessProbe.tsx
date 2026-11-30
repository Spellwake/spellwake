import { useCallback, useState, type ReactElement } from "react";
import {
  readWindowSceneHarness,
  type SceneHarnessObservation,
} from "@spellwake/game-scene";
import { ActionButton, Dialog } from "@spellwake/ui";
import { useDemoMatch } from "../../match/demo-match";
import { previewSnapshot } from "../../match/preview-table";
import { MatchPage } from "../match/MatchPage";
import * as s from "../match/match.css";

const noop = (): void => undefined;

/**
 * Development-only reusable 3D scene & bot harness route (`/probe/scene`).
 *
 * Mounts the real `MatchPage` + `@spellwake/game-scene` renderer and exercises
 * the exact same `SceneHarnessBridge` contract that AI bots and QA drivers use:
 * reading seat-scoped `PlayerSnapshot` observations, dispatching legal actions,
 * triggering 3D spell/combat VFX, and capturing on-demand seat screenshots.
 */
export function SceneHarnessProbe(): ReactElement {
  const source = useDemoMatch(noop, () => previewSnapshot());
  const [capturePreview, setCapturePreview] = useState<{
    dataUrl: string;
    width: number;
    height: number;
    observation: SceneHarnessObservation;
  } | null>(null);
  const [statusLine, setStatusLine] = useState<string>(
    "Harness ready · open Settings for Graphics & Developer options",
  );

  const runBotStep = useCallback(async () => {
    const harness = readWindowSceneHarness();
    if (!harness) {
      setStatusLine("Harness bridge not mounted yet.");
      return;
    }
    const obs = harness.getObservation();
    const firstPlayable = obs.playableHandHandles[0];
    if (obs.hasPriority && firstPlayable) {
      const obj = obs.snapshot.visibleObjects.find(
        (entry) => entry.handle === firstPlayable,
      );
      const isLand = obj?.publicProperties?.cardTypes.includes("land") ?? false;
      const result = await harness.dispatchAction(
        isLand
          ? { kind: "play-land", source: firstPlayable }
          : { kind: "cast-untargeted", source: firstPlayable, payment: null },
      );
      setStatusLine(
        result.status === "success"
          ? `Bot acted (${isLand ? "play-land" : "cast"}) on ${firstPlayable}`
          : `Bot action rejected: ${result.reason}`,
      );
      return;
    }
    if (obs.hasPriority) {
      const result = await harness.dispatchAction({ kind: "pass" });
      setStatusLine(
        result.status === "success"
          ? "Bot passed priority via PlayerCommand."
          : `Bot pass rejected: ${result.reason}`,
      );
      return;
    }
    setStatusLine("Waiting for priority or active decision.");
  }, []);

  const snapBotScreenshot = useCallback(() => {
    const harness = readWindowSceneHarness();
    if (!harness) {
      setStatusLine("Harness bridge not mounted yet.");
      return;
    }
    const obs = harness.getObservation();
    const shot = harness.captureScreenshot({
      format: "image/png",
      maxWidth: 960,
      viewMode: "current",
    });
    if (shot.status === "fail") {
      setStatusLine(`Screenshot failed: ${shot.reason}`);
      return;
    }
    setCapturePreview({
      dataUrl: shot.data.dataUrl,
      width: shot.data.width,
      height: shot.data.height,
      observation: obs,
    });
    setStatusLine(
      `Captured ${shot.data.width}x${shot.data.height} seat frame (${obs.activeRoomId})`,
    );
  }, []);

  const testSpellVfx = useCallback(() => {
    const harness = readWindowSceneHarness();
    if (!harness) return;
    const ok = harness.triggerEffect({
      kind: "spell-cast",
      from: { x: -6, z: 7 },
      to: { x: 4, z: -5 },
    });
    setStatusLine(
      ok
        ? "Triggered 3D spell-cast VFX arc."
        : "VFX suppressed (Potato quality or reduced motion).",
    );
  }, []);

  return (
    <div style={{ position: "relative", width: "100%", height: "100%" }}>
      <MatchPage source={source} />
      <div
        style={{
          position: "fixed",
          right: "16px",
          bottom: "16px",
          zIndex: 40,
          display: "flex",
          flexDirection: "column",
          alignItems: "flex-end",
          gap: "8px",
          pointerEvents: "none",
        }}
      >
        <div
          className={s.devPill}
          style={{ pointerEvents: "auto" }}
          role="status"
        >
          {statusLine}
        </div>
        <div
          style={{
            display: "flex",
            gap: "6px",
            flexWrap: "wrap",
            pointerEvents: "auto",
          }}
        >
          <button
            type="button"
            className={s.devPillButton}
            onClick={() => void runBotStep()}
          >
            Bot Step
          </button>
          <button
            type="button"
            className={s.devPillButton}
            onClick={snapBotScreenshot}
          >
            Bot Screenshot
          </button>
          <button
            type="button"
            className={s.devPillButton}
            onClick={testSpellVfx}
          >
            Test Spell VFX
          </button>
        </div>
      </div>

      <Dialog
        open={capturePreview !== null}
        title="Bot Seat Capture & Observation"
        onClose={() => setCapturePreview(null)}
      >
        {capturePreview && (
          <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
            <img
              src={capturePreview.dataUrl}
              alt="Captured 3D tabletop view from active seat"
              style={{
                width: "100%",
                borderRadius: "8px",
                border: "1px solid rgba(205,196,176,0.3)",
              }}
            />
            <div className={s.devPill}>
              Seat: {capturePreview.observation.viewerSeatId} · Room:{" "}
              {capturePreview.observation.activeRoomId} · Quality:{" "}
              {capturePreview.observation.graphicsQuality} · Priority:{" "}
              {capturePreview.observation.hasPriority ? "Yes" : "No"} · Visible
              Objects: {capturePreview.observation.snapshot.visibleObjects.length}
            </div>
            <ActionButton onClick={() => setCapturePreview(null)}>
              Close
            </ActionButton>
          </div>
        )}
      </Dialog>
    </div>
  );
}
