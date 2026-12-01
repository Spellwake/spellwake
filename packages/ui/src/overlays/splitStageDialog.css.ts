import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const compact = ':root[data-shell="compact"] &';

/**
 * Shared Two-Tone Split Stage dialog shell for @spellwake/ui:
 * - Left showcase chamber: deep charcoal-gray (#10131a) with warm ambient glow
 * - Right controls pane: lighter smoked-obsidian (#191d27) separated by 1px hairline
 * - Locked desktop shell (min(760px, 90vw) × 548px) so multi-step flows never shift size.
 */
export const dialog = style({
  width: "min(760px, 90vw)",
  minWidth: "680px",
  backgroundColor: "#191d27",
  background: "#191d27",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  borderRadius: "16px",
  boxShadow: "0 28px 72px rgba(0, 0, 0, 0.72)",
  padding: 0,
  selectors: {
    [compact]: { width: "min(460px, calc(100% - 24px))", minWidth: 0 },
  },
});

globalStyle(`${dialog} [data-dialog-body]`, {
  padding: 0,
  overflow: "hidden",
});

export const noClose = style({});
globalStyle(`${noClose} > header > button`, {
  display: "none",
});

export const grid = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 44%) minmax(0, 56%)",
  height: "548px",
  minHeight: "548px",
  selectors: {
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: "auto",
    },
  },
});

export const showcase = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "28px 22px",
  backgroundColor: "#10131a",
  borderRight: "1px solid rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    [compact]: {
      borderRight: 0,
      borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
      padding: "20px",
      minHeight: "220px",
    },
  },
});

export const glow = style({
  position: "absolute",
  width: "210px",
  height: "270px",
  borderRadius: "28px",
  background:
    "radial-gradient(circle, rgba(215, 183, 124, 0.22) 0%, rgba(168, 86, 62, 0.10) 48%, transparent 74%)",
  filter: "blur(24px)",
  pointerEvents: "none",
});

export const badge = style({
  position: "absolute",
  top: "14px",
  right: "14px",
  zIndex: 4,
});

export const stageContent = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "332px",
  selectors: {
    [compact]: { height: "216px" },
  },
});

export const controls = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "26px 26px 20px",
  backgroundColor: "#191d27",
  minWidth: 0,
  minHeight: 0,
  fontFamily: t.font.face,
});

globalStyle(`${dialog} button`, {
  userSelect: "none",
  WebkitUserSelect: "none",
});
