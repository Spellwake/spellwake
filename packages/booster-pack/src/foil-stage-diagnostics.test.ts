import { afterEach, describe, expect, it } from "bun:test";
import {
  getFoilStageDiagnostics,
  isCardDiagnosticsEnabled,
  recordFoilStageCreated,
  recordFoilStageDisposed,
  resetFoilStageDiagnostics,
  setCardDiagnosticsEnabled,
} from "./foil-stage-diagnostics";

afterEach(() => {
  setCardDiagnosticsEnabled(null);
  resetFoilStageDiagnostics();
});

describe("foil-stage-diagnostics", () => {
  it("is disabled by default and ignores recordings when disabled", () => {
    expect(isCardDiagnosticsEnabled()).toBe(false);
    recordFoilStageCreated();
    recordFoilStageCreated();
    recordFoilStageDisposed();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 0,
      foilStageDisposed: 0,
      foilStageActive: 0,
      foilStagePeakActive: 0,
    });
  });

  it("tracks created, disposed, active, and peak counts when enabled", () => {
    setCardDiagnosticsEnabled(true);
    expect(isCardDiagnosticsEnabled()).toBe(true);

    recordFoilStageCreated();
    recordFoilStageCreated();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 2,
      foilStageDisposed: 0,
      foilStageActive: 2,
      foilStagePeakActive: 2,
    });

    recordFoilStageDisposed();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 2,
      foilStageDisposed: 1,
      foilStageActive: 1,
      foilStagePeakActive: 2,
    });

    recordFoilStageDisposed();
    recordFoilStageDisposed();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 2,
      foilStageDisposed: 3,
      foilStageActive: 0,
      foilStagePeakActive: 2,
    });

    resetFoilStageDiagnostics();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 0,
      foilStageDisposed: 0,
      foilStageActive: 0,
      foilStagePeakActive: 0,
    });
  });
});
