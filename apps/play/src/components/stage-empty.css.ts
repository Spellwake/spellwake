import { style } from "@vanilla-extract/css";

/**
 * Canonical browse-stage empty-state container. Anchors empty states at a
 * consistent optical height below the toolbar regardless of whether a screen
 * also renders bottom chrome (like Daily Quests on Collection Decks).
 */
export const stageEmpty = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-start",
  paddingTop: "clamp(96px, 20vh, 196px)",
  paddingBottom: "24px",
});
