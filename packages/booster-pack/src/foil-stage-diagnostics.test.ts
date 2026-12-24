import { afterEach, describe, expect, it } from "bun:test";
import {
  getFoilStageDiagnostics,
  isCardDiagnosticsEnabled,
  recordFoilStageCreated,
  recordFoilStageDisposed,
  recordFoilStagePoolReuse,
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
    recordFoilStagePoolReuse();
    recordFoilStageDisposed();
    const diag = getFoilStageDiagnostics();
    expect(diag).toEqual({
      foilStageCreated: 0,
      foilStageDisposed: 0,
      foilStageActive: 0,
      foilStagePeakActive: 0,
    });
    expect(diag.foilStagePoolReuses).toBe(0);
  });

  it("tracks created, reused, disposed, active, and peak counts when enabled", () => {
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

    recordFoilStagePoolReuse();
    recordFoilStagePoolReuse();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 2,
      foilStageDisposed: 1,
      foilStageActive: 3,
      foilStagePeakActive: 3,
      foilStagePoolReuses: 2,
    });

    recordFoilStageDisposed();
    recordFoilStageDisposed();
    recordFoilStageDisposed();
    expect(getFoilStageDiagnostics()).toEqual({
      foilStageCreated: 2,
      foilStageDisposed: 4,
      foilStageActive: 0,
      foilStagePeakActive: 3,
      foilStagePoolReuses: 2,
    });

    resetFoilStageDiagnostics();
    const resetDiag = getFoilStageDiagnostics();
    expect(resetDiag).toEqual({
      foilStageCreated: 0,
      foilStageDisposed: 0,
      foilStageActive: 0,
      foilStagePeakActive: 0,
    });
    expect(resetDiag.foilStagePoolReuses).toBe(0);
  });
});
