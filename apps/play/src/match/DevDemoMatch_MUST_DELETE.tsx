/**
 * ============================================================================
 * DEMO_DATA_MUST_DELETE — TEMPORARY 3D TABLETOP ENGINE DEV HARNESS ONLY
 * ============================================================================
 * This file exists solely for local DEV iteration on the 3D tabletop game
 * engine (`MatchPage` / `MatchTable`). It is lazy-loaded only when
 * `import.meta.env.DEV` is true and is tree-shaken out of production builds.
 *
 * DELETE this file and `demo-match.ts` once live match engine wiring replaces
 * local 3D tabletop testing.
 * ============================================================================
 */
import { useCallback, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { MatchPage } from "../routes/match/MatchPage";
import { useDemoMatch } from "./demo-match";

export function DevDemoMatch(): ReactElement {
  if (!import.meta.env.DEV) {
    throw new Error(
      "DEMO_DATA_MUST_DELETE: DevDemoMatch cannot run in production.",
    );
  }
  const navigate = useNavigate();
  const leave = useCallback(
    () => void navigate("/collection/decks"),
    [navigate],
  );
  return <MatchPage source={useDemoMatch(leave)} />;
}
